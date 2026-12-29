"""candidate image encoders, behind one tiny interface."""

from __future__ import annotations

import hashlib
import os
import tempfile
from collections.abc import Callable, Sequence
from dataclasses import dataclass
from pathlib import Path

import numpy as np
import torch
from PIL import Image, ImageOps

CACHE = Path(os.environ.get("RABISCO_DEV_CACHE", "~/.cache/rabisco-dev")).expanduser()

# name -> (loader, args). licenses are all permissive (mit / apache-2.0).
CANDIDATES: dict[str, tuple[str, tuple[str, str]]] = {
    "openai-b32": ("open_clip", ("ViT-B-32-quickgelu", "openai")),
    "laion-b32": ("open_clip", ("ViT-B-32", "laion2b_s34b_b79k")),
    "datacomp-b32": ("open_clip", ("ViT-B-32", "datacomp_xl_s13b_b90k")),
    "datacomp-b32-256": ("open_clip", ("ViT-B-32-256", "datacomp_s34b_b86k")),
    "metaclip-b32": ("open_clip", ("ViT-B-32-quickgelu", "metaclip_fullcc")),
    "datacomp-b16": ("open_clip", ("ViT-B-16", "datacomp_xl_s13b_b90k")),
    "dfn-b16": ("open_clip", ("ViT-B-16", "dfn2b")),
    "siglip2-b32": ("open_clip", ("ViT-B-32-SigLIP2-256", "webli")),
    "siglip2-b16": ("open_clip", ("ViT-B-16-SigLIP2", "webli")),
    "tinyclip-40m32": ("hf", ("wkcn/TinyCLIP-ViT-40M-32-Text-19M-LAION400M", "")),
    "tinyclip-8m16": ("hf", ("wkcn/TinyCLIP-ViT-8M-16-Text-3M-YFCC15M", "")),
}


def _picture(path: Path) -> Image.Image:
    """Use the same orientation and white background as the Rust decoder."""
    with Image.open(path) as source:
        ImageOps.exif_transpose(source, in_place=True)
        if not source.has_transparency_data:
            return source.convert("RGB")
        rgba = source.convert("RGBA")
        paper = Image.new("RGB", rgba.size, "white")
        paper.paste(rgba, mask=rgba.getchannel("A"))
        return paper


@dataclass
class Encoder:
    name: str
    preprocess: Callable[[Image.Image], torch.Tensor]
    forward: Callable[[torch.Tensor], torch.Tensor]
    params: int
    module: torch.nn.Module  # normalised pixels -> unnormalised embedding

    @torch.inference_mode()
    def embed(
        self,
        paths: Sequence[Path],
        transform: Callable[[Image.Image], Image.Image] | None = None,
        batch: int = 64,
    ) -> np.ndarray:
        def prepare(path: Path) -> torch.Tensor:
            image = _picture(path)
            return self.preprocess(transform(image) if transform else image)

        out = []
        for i in range(0, len(paths), batch):
            # Keep only the resized tensors for a batch of large originals.
            x = torch.stack([prepare(p) for p in paths[i : i + batch]])
            out.append(torch.nn.functional.normalize(self.forward(x), dim=-1).float().numpy())
        return np.concatenate(out)


def load(name: str) -> Encoder:
    kind, (arch, tag) = CANDIDATES[name]
    torch.set_num_threads(os.cpu_count() or 4)
    if kind == "open_clip":
        import open_clip

        model, _, preprocess = open_clip.create_model_and_transforms(arch, pretrained=tag)
        model.eval()
        params = sum(p.numel() for p in model.visual.parameters())
        return Encoder(name, preprocess, model.encode_image, params, model.visual)

    from transformers import CLIPModel, CLIPProcessor

    model = CLIPModel.from_pretrained(arch).eval()
    processor = CLIPProcessor.from_pretrained(arch)

    def preprocess(im: Image.Image) -> torch.Tensor:
        return processor(images=im, return_tensors="pt")["pixel_values"][0]

    def forward(x: torch.Tensor) -> torch.Tensor:
        out = model.get_image_features(pixel_values=x)
        return out if isinstance(out, torch.Tensor) else out.pooler_output

    class Visual(torch.nn.Module):
        def __init__(self) -> None:
            super().__init__()
            self.model = model

        def forward(self, x: torch.Tensor) -> torch.Tensor:
            return forward(x)

    params = sum(p.numel() for p in model.vision_model.parameters())
    return Encoder(name, preprocess, forward, params, Visual())


def _versions(paths: Sequence[Path]) -> str:
    digest = hashlib.sha256()
    for path in paths:
        info = path.stat()
        digest.update(os.fsencode(path.absolute()))
        digest.update(f"\0{info.st_dev}:{info.st_ino}:{info.st_ctime_ns}:".encode())
        digest.update(f"{info.st_size}:{info.st_mtime_ns}\0".encode())
    return digest.hexdigest()[:24]


def cached_embeddings(
    encoder_name: str,
    paths: Sequence[Path],
    transform: Callable[[Image.Image], Image.Image] | None = None,
    tag: str = "raw",
) -> np.ndarray:
    """Reuse embeddings only for the same ordered versions of the input files."""
    key = _versions(paths)
    file = CACHE / "emb" / encoder_name / f"{tag}-{key}.npy"

    def valid(array: np.ndarray) -> bool:
        return (
            isinstance(array, np.ndarray)
            and array.ndim == 2
            and array.shape[0] == len(paths)
            and array.shape[1] > 0
            and np.issubdtype(array.dtype, np.floating)
            and bool(np.isfinite(array).all())
        )

    try:
        cached = np.load(file, allow_pickle=False)
    except (FileNotFoundError, EOFError, ValueError):
        pass  # absent or interrupted write
    else:
        if valid(cached):
            return cached
    emb = load(encoder_name).embed(paths, transform)
    if not valid(emb):
        raise ValueError("expected one finite embedding per picture")
    if _versions(paths) != key:
        raise RuntimeError("pictures changed during encoding, run the comparison again")
    file.parent.mkdir(parents=True, exist_ok=True)
    # Publish only complete arrays, even if two sweeps run at once.
    with tempfile.TemporaryDirectory(dir=file.parent) as temp:
        pending = Path(temp) / file.name
        np.save(pending, emb, allow_pickle=False)
        pending.replace(file)
    return emb
