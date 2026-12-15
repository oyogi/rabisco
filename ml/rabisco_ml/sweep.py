"""compare candidate encoders on sketchy memory recall (semantic cue only).

    uv run python -m rabisco_ml.sweep siglip2-b32 openai-b32 ...

gallery: test and validation photos (2,501). queries: the first sketch of each
test photo. embeddings are cached under ~/.cache/rabisco-dev/emb.
"""

from __future__ import annotations

import sys

import numpy as np

from . import sketchy, zoo


def unit(x: np.ndarray) -> np.ndarray:
    return x / np.linalg.norm(x, axis=-1, keepdims=True)


def report(queries: np.ndarray, gallery: np.ndarray, target: np.ndarray) -> str:
    sim = queries @ gallery.T
    rank = (sim > sim[np.arange(len(queries)), target][:, None]).sum(1)
    top1, top10 = (rank < 1).mean(), (rank < 10).mean()
    return f"top-1 {top1:6.1%}  top-10 {top10:6.1%}  median rank {np.median(rank) + 1:5.0f}"


def main(names: list[str]) -> None:
    test = sketchy.load(split="test", per_photo=1)
    val = sketchy.load(split="val", per_photo=1)
    photos = sorted(set(test.sketch_photo) | set(val.sketch_photo))
    position = {p: i for i, p in enumerate(photos)}
    gallery_paths = [test.photos[i] for i in photos]
    target = np.array([position[p] for p in test.sketch_photo])
    for name in names:
        gallery = zoo.cached_embeddings(name, gallery_paths)
        queries = zoo.cached_embeddings(name, test.sketches)
        mean = zoo.cached_embeddings(name, val.sketches).mean(0)
        print(f"{name:18s} raw      {report(queries, gallery, target)}")
        print(f"{name:18s} centred  {report(unit(queries - mean), gallery, target)}")


if __name__ == "__main__":
    main(sys.argv[1:] or sorted(zoo.CANDIDATES))
