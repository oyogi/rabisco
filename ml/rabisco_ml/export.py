"""build rabisco's model bundle from the upstream SigLIP 2 weights.

    uv run python -m rabisco_ml.export ../models/siglip2-b32

writes, into the output directory:

    model.json      spec read by `rabisco-model`
    image.onnx      pixels [b,3,256,256] -> unit embedding [b,768]
    text.onnx       token embeddings [b,64,768] -> unit embedding [b,768]
    tokens.bin      token embedding table, int8 rows (memory-mapped at run time)
    tokenizer.bin   compact gemma bpe tables
    reference.json  probes and expected outputs for the rust parity tests

both graphs keep 8-bit weights and float activations: SigLIP has activation
outliers that ruin activation quantisation (cos 0.77 vs 0.9997 here).
"""

from __future__ import annotations

import argparse
import hashlib
import json
import logging
import struct
from pathlib import Path

import numpy as np
import open_clip
import torch
from onnxruntime.quantization import matmul_nbits_quantizer as mnq
from onnxruntime.quantization import quant_utils
from PIL import Image

from . import quickdraw

log = logging.getLogger(__name__)

ARCH, TAG = "ViT-B-32-SigLIP2-256", "webli"
ID = "siglip2-b32-256-w8"
SIZE, CONTEXT, DIM = 256, 64, 768
BLOCK = 128
PROMPTS = ["a photo of a {}.", "a picture of a {}.", "{}"]
NOTICE = """Rabisco encoder bundle: siglip2-b32-256-w8

Weights: SigLIP 2 ViT-B/32, 256 px (timm/ViT-B-32-SigLIP2-256), Copyright Google,
licensed under the Apache License 2.0 (https://www.apache.org/licenses/LICENSE-2.0).
Modifications: exported to ONNX; matrix weights quantised to 8 bits (MatMulNBits,
block 128); token embedding table stored as int8 rows (tokens.bin); tokenizer
tables re-encoded (tokenizer.bin).

model.json "means.sketch" is the mean embedding of Quick, Draw! doodles
(Google, CC BY 4.0, https://quickdraw.withgoogle.com/data).

Built by ml/rabisco_ml/export.py in https://github.com/oyogi/rabisco.
"""


class _Image(torch.nn.Module):
    def __init__(self, visual: torch.nn.Module) -> None:
        super().__init__()
        self.visual = visual

    def forward(self, pixels: torch.Tensor) -> torch.Tensor:
        return torch.nn.functional.normalize(self.visual(pixels), dim=-1)


class _Text(torch.nn.Module):
    """the text tower minus its embedding lookup, which rust does from a mmap."""

    def __init__(self, text: torch.nn.Module) -> None:
        super().__init__()
        self.text = text

    def forward(self, embeddings: torch.Tensor) -> torch.Tensor:
        t = self.text
        x = embeddings + t.positional_embedding[: embeddings.shape[1]]
        x = t.transformer(x, attn_mask=None)
        x = t.ln_final(x)
        pooled = t.text_projection(x[:, -1])
        return torch.nn.functional.normalize(pooled, dim=-1)


def _onnx(module: torch.nn.Module, example: torch.Tensor, name: str, out: Path) -> None:
    raw = out / f"{name}.f32.onnx"
    source = "pixels" if name == "image" else "embeddings"
    torch.onnx.export(
        module,
        (example,),
        str(raw),
        input_names=[source],
        output_names=["embedding"],
        dynamic_axes={source: {0: "batch"}, "embedding": {0: "batch"}},
        opset_version=17,
        dynamo=False,
    )
    model = quant_utils.load_model_with_shape_infer(raw)
    config = mnq.DefaultWeightOnlyQuantConfig(block_size=BLOCK, is_symmetric=True, bits=8)
    quantizer = mnq.MatMulNBitsQuantizer(model, algo_config=config)
    quantizer.process()
    quantizer.model.save_model_to_file(str(out / f"{name}.onnx"), False)
    raw.unlink()


def _int8_rows(table: np.ndarray, path: Path) -> None:
    """``RBTOKENS`` | rows u32 | dim u32 | pad to 64 | f32 scales | i8 rows."""
    scale = np.abs(table).max(axis=1) / 127.0
    scale[scale == 0] = 1.0
    q = np.round(table / scale[:, None]).clip(-127, 127).astype(np.int8)
    with path.open("wb") as f:
        f.write(b"RBTOKENS" + struct.pack("<II", *table.shape))
        f.write(b"\0" * (64 - 16))
        f.write(scale.astype("<f4").tobytes())
        f.write(b"\0" * (-f.tell() % 64))
        f.write(q.tobytes())


def _tokenizer(hf_json: dict, path: Path) -> None:
    """``RBTOKENZ`` | counts | byte ids | chars (char, id) | merges (l, r, rank, id).

    chars and merges are sorted so rust can binary-search them in place.
    """
    model = hf_json["model"]
    vocab: dict[str, int] = model["vocab"]
    chars = sorted((ord(t), i) for t, i in vocab.items() if len(t) == 1)
    merges = []
    for rank, pair in enumerate(model["merges"]):
        left, right = pair if isinstance(pair, list) else pair.split(" ", 1)
        merged = vocab.get(left + right)
        if left in vocab and right in vocab and merged is not None:
            merges.append((vocab[left], vocab[right], rank, merged))
    merges.sort()
    # byte tokens for every byte but tab, which canonicalisation removes anyway.
    byte_ids = [vocab.get(f"<0x{b:02X}>", vocab["<unk>"]) for b in range(256)]
    special = [vocab["<pad>"], vocab["<eos>"], vocab["<unk>"]]
    with path.open("wb") as f:
        f.write(b"RBTOKENZ" + struct.pack("<II", len(chars), len(merges)))
        f.write(struct.pack("<3I", *special))
        f.write(struct.pack("<256I", *byte_ids))
        f.write(np.asarray(chars, dtype="<u4").tobytes())
        f.write(np.asarray(merges, dtype="<u4").tobytes())


def _sha256(path: Path) -> str:
    h = hashlib.sha256()
    with path.open("rb") as f:
        for chunk in iter(lambda: f.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()


@torch.inference_mode()
def build(out: Path) -> None:
    out.mkdir(parents=True, exist_ok=True)
    model, _, preprocess = open_clip.create_model_and_transforms(ARCH, pretrained=TAG)
    model.eval()
    tokenizer = open_clip.get_tokenizer(ARCH)

    log.info("exporting the image tower")
    _onnx(_Image(model.visual), torch.randn(1, 3, SIZE, SIZE), "image", out)
    log.info("exporting the text tower")
    _onnx(_Text(model.text), torch.randn(1, CONTEXT, DIM), "text", out)
    _int8_rows(model.text.token_embedding.weight.numpy(), out / "tokens.bin")
    _tokenizer(json.loads(tokenizer.tokenizer.backend_tokenizer.to_str()), out / "tokenizer.bin")

    def embed_images(images: list[Image.Image]) -> np.ndarray:
        rows = []
        for i in range(0, len(images), 64):
            x = torch.stack([preprocess(im) for im in images[i : i + 64]])
            rows.append(torch.nn.functional.normalize(model.encode_image(x), dim=-1).numpy())
        return np.concatenate(rows)

    def embed_texts(texts: list[str]) -> np.ndarray:
        return torch.nn.functional.normalize(model.encode_text(tokenizer(texts)), dim=-1).numpy()

    log.info("estimating modality means")
    categories = [
        c.strip() for c in (quickdraw.ROOT / "categories.txt").read_text().splitlines() if c.strip()
    ]
    doodles = [quickdraw.render(d) for d in quickdraw.drawings(per_category=30)]
    sketch_mean = embed_images(doodles).mean(0)
    text_mean = np.concatenate(
        [
            embed_texts([p.format(c) for c in categories[i : i + 64]])
            for p in PROMPTS
            for i in range(0, len(categories), 64)
        ]
    ).mean(0)

    # parity probes: a gradient image, a doodle, and texts in two languages.
    gradient = Image.fromarray(
        np.stack(
            [*np.meshgrid(np.arange(SIZE), np.arange(SIZE)), np.full((SIZE, SIZE), 128)], -1
        ).astype(np.uint8)
    )
    texts = ["a photo of a cat", "praia ao pôr do sol", "Dog, running!  ON the BEACH"]
    reference = {
        "gradient": embed_images([gradient])[0].tolist(),
        "doodle": embed_images([doodles[0]])[0].tolist(),
        "texts": [
            {"text": t, "tokens": [int(i) for i in tokenizer([t])[0]], "embedding": e.tolist()}
            for t, e in zip(texts, embed_texts(texts))
        ],
    }
    doodles[0].save(out / "reference-doodle.png")
    (out / "reference.json").write_text(json.dumps(reference))

    (out / "NOTICE").write_text(NOTICE)
    files = ["image.onnx", "text.onnx", "tokens.bin", "tokenizer.bin", "NOTICE"]
    spec = {
        "id": ID,
        "dim": DIM,
        "license": "Apache-2.0",
        "source": f"https://huggingface.co/timm/{ARCH}",
        "image": {
            "file": "image.onnx",
            "size": SIZE,
            "mean": [0.5, 0.5, 0.5],
            "std": [0.5, 0.5, 0.5],
            "interpolation": "bicubic",
            "resize": "squash",
        },
        "text": {
            "file": "text.onnx",
            "tokens": "tokens.bin",
            "tokenizer": "tokenizer.bin",
            "context": CONTEXT,
        },
        "means": {"sketch": sketch_mean.round(6).tolist(), "text": text_mean.round(6).tolist()},
        "sha256": {f: _sha256(out / f) for f in files},
    }
    (out / "model.json").write_text(json.dumps(spec, indent=1))
    for f in files:
        log.info("%-14s %6.1f MB", f, (out / f).stat().st_size / 1e6)


def main() -> None:
    ap = argparse.ArgumentParser(
        description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter
    )
    ap.add_argument("out", type=Path)
    args = ap.parse_args()
    logging.basicConfig(level=logging.INFO, format="%(message)s")
    logging.getLogger("onnxruntime").setLevel(logging.WARNING)
    build(args.out)


if __name__ == "__main__":
    main()
