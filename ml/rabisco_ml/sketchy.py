"""the sketchy database (sangkloy et al., siggraph 2016) as a memory-recall benchmark.

every sketch was drawn *from memory* right after its photo was hidden, which is
exactly rabisco's use case. file names pair them: ``cat/n0212_42-3.png`` is the
third sketch of ``cat/n0212_42.jpg``.
"""

from __future__ import annotations

import os
from dataclasses import dataclass
from pathlib import Path

DEFAULT_ROOT = Path(
    os.environ.get("SKETCHY_ROOT", "~/.cache/rabisco-dev/datasets/sketchy/sketchy")
).expanduser()


@dataclass(frozen=True)
class Sketchy:
    photos: list[Path]  # gallery, sorted
    photo_category: list[int]
    categories: list[str]
    sketches: list[Path]  # queries (sketches of the selected split)
    sketch_photo: list[int]  # index into ``photos``

    @property
    def sketch_category(self) -> list[int]:
        return [self.photo_category[i] for i in self.sketch_photo]


def load(root: Path = DEFAULT_ROOT, split: str = "test", per_photo: int = 99) -> Sketchy:
    """load the whole gallery plus the sketches of one deterministic split.

    photos are sorted per category. index ``i % 10 == 0`` is *test* and
    ``i % 10 == 1`` is *val*, so the two never overlap.
    """
    remainder = {"test": 0, "val": 1}[split]
    photo_root = root / "photo" / "tx_000000000000"
    sketch_root = root / "sketch" / "tx_000000000000"
    categories = sorted(p.name for p in photo_root.iterdir() if p.is_dir())

    photos: list[Path] = []
    photo_category: list[int] = []
    selected: list[int] = []
    for c, name in enumerate(categories):
        for i, path in enumerate(sorted((photo_root / name).glob("*.jpg"))):
            if i % 10 == remainder:
                selected.append(len(photos))
            photos.append(path)
            photo_category.append(c)

    sketches: list[Path] = []
    sketch_photo: list[int] = []
    for p in selected:
        photo = photos[p]
        drawn = sorted((sketch_root / photo.parent.name).glob(f"{photo.stem}-*.png"))
        for s in drawn[:per_photo]:
            sketches.append(s)
            sketch_photo.append(p)
    return Sketchy(photos, photo_category, categories, sketches, sketch_photo)
