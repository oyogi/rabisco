"""The Sketchy database (Sangkloy et al., SIGGRAPH 2016) for memory recall.

File names pair drawings with photos. For example, ``cat/n0212_42-3.png`` is
the third sketch of ``cat/n0212_42.jpg``.
"""

from __future__ import annotations

import os
import stat
from dataclasses import dataclass
from pathlib import Path

DEFAULT_ROOT = Path(
    os.environ.get("SKETCHY_ROOT", "~/.cache/rabisco-dev/datasets/sketchy/sketchy")
).expanduser()


@dataclass(frozen=True)
class Sketchy:
    photos: list[Path]
    photo_category: list[int]
    categories: list[str]
    sketches: list[Path]
    sketch_photo: list[int]  # index into photos
    gallery: list[int]  # small gallery, including photos without a drawing

    @property
    def sketch_category(self) -> list[int]:
        return [self.photo_category[i] for i in self.sketch_photo]


def entries(folder: Path, suffix: str | None = None) -> list[Path]:
    """Match the Rust benchmark's filters before assigning split positions."""
    paths = []
    for path in folder.iterdir():
        if path.name.startswith("."):
            continue
        mode = path.lstat().st_mode
        if suffix is None:
            if stat.S_ISDIR(mode):
                paths.append(path)
        elif stat.S_ISREG(mode) and path.suffix == suffix:
            paths.append(path)
    return sorted(paths)


def load(root: Path = DEFAULT_ROOT, split: str = "test", per_photo: int = 99) -> Sketchy:
    """Use disjoint photos for test, validation and estimating the query mean."""
    if per_photo < 1:
        raise ValueError("per_photo must be positive")
    remainder = {"test": 0, "val": 1, "calibration": 2}[split]
    photo_root = root / "photo" / "tx_000000000000"
    sketch_root = root / "sketch" / "tx_000000000000"
    categories = [p.name for p in entries(photo_root)]
    photos: list[Path] = []
    photo_category: list[int] = []
    gallery: list[int] = []
    sketches: list[Path] = []
    sketch_photo: list[int] = []
    for c, name in enumerate(categories):
        files = entries(photo_root / name, ".jpg")
        drawings = entries(sketch_root / name, ".png") if files else []
        by_photo: dict[str, list[Path]] = {}
        for drawing in drawings:
            stem, separator, number = drawing.stem.rpartition("-")
            if separator and number.isascii() and number.isdigit():
                by_photo.setdefault(stem, []).append(drawing)
        for i, path in enumerate(files):
            p = len(photos)
            photos.append(path)
            photo_category.append(c)
            if i % 10 <= 1:
                gallery.append(p)
            if i % 10 == remainder:
                for sketch in by_photo.get(path.stem, [])[:per_photo]:
                    sketches.append(sketch)
                    sketch_photo.append(p)
    if not gallery or not sketches:
        raise ValueError(f"empty gallery or no matching sketches for {split}")
    return Sketchy(photos, photo_category, categories, sketches, sketch_photo, gallery)
