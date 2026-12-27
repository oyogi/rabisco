"""Compare candidate encoders on Sketchy validation sketches (semantic cue only).

    uv run python -m rabisco_ml.sweep siglip2-b32 openai-b32 ...

Use the same small gallery as the Rust benchmark. Estimate the mean on
separate photos, leaving the test sketches for the final engine evaluation.
"""

from __future__ import annotations

import sys

import numpy as np

from . import sketchy


def unit(x: np.ndarray) -> np.ndarray:
    return x / np.linalg.norm(x, axis=-1, keepdims=True)


def report(queries: np.ndarray, gallery: np.ndarray, target: np.ndarray) -> str:
    if (
        not len(target)
        or len(queries) != len(target)
        or np.any((target < 0) | (target >= len(gallery)))
    ):
        raise ValueError("expected one gallery target per query")
    sim = queries @ gallery.T
    if not np.isfinite(sim).all():
        raise ValueError("non-finite similarity")
    # Like the engine, break ties in gallery order.
    own = sim[np.arange(len(queries)), target][:, None]
    earlier = np.arange(len(gallery)) < target[:, None]
    rank = ((sim > own) | ((sim == own) & earlier)).sum(1)
    top1, top10 = (rank < 1).mean(), (rank < 10).mean()
    return f"top-1 {top1:6.1%}  top-10 {top10:6.1%}  median rank {np.median(rank) + 1:5.0f}"


def main(names: list[str]) -> None:
    from . import zoo

    val = sketchy.load(split="val", per_photo=1)
    calibration = sketchy.load(split="calibration", per_photo=1)
    position = {p: i for i, p in enumerate(val.gallery)}
    gallery_paths = [val.photos[i] for i in val.gallery]
    target = np.array([position[p] for p in val.sketch_photo])
    print(f"validation: {len(target)} queries, {len(gallery_paths)} photos")
    for name in names or sorted(zoo.CANDIDATES):
        gallery = zoo.cached_embeddings(name, gallery_paths)
        queries = zoo.cached_embeddings(name, val.sketches)
        mean = zoo.cached_embeddings(name, calibration.sketches).mean(0)
        print(f"{name:18s} raw      {report(queries, gallery, target)}")
        print(f"{name:18s} centred  {report(unit(queries - mean), gallery, target)}")


if __name__ == "__main__":
    main(sys.argv[1:])
