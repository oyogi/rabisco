"""quick, draw! doodles (google, cc by 4.0), used to estimate the sketch mean.

only a slice of each category is fetched, with http range requests.
"""

from __future__ import annotations

import json
import subprocess
import urllib.parse
from pathlib import Path

from PIL import Image, ImageDraw

from .sketchy import DEFAULT_ROOT

ROOT = DEFAULT_ROOT.parents[1] / "quickdraw"
BASE = "https://storage.googleapis.com/quickdraw_dataset/full/simplified/"


def fetch(categories: list[str], per_category: int = 60, root: Path = ROOT) -> list[Path]:
    root.mkdir(parents=True, exist_ok=True)
    files = []
    for c in categories:
        f = root / f"{c.replace(' ', '_')}.ndjson"
        if not f.exists():
            url = BASE + urllib.parse.quote(c) + ".ndjson"
            data = subprocess.run(
                ["curl", "-sf", "-r", "0-200000", url], capture_output=True, check=True
            ).stdout
            f.write_bytes(b"\n".join(data.split(b"\n")[:-1][:per_category]) + b"\n")
        files.append(f)
    return files


def render(strokes: list[list[list[int]]], size: int = 256, width: int = 3) -> Image.Image:
    """black strokes on white paper, the 0..255 box mapped to the central 80%."""
    im = Image.new("RGB", (size, size), "white")
    draw = ImageDraw.Draw(im)
    s = size * 0.8 / 255
    o = size * 0.1
    for xs, ys in strokes:
        pts = [(o + x * s, o + y * s) for x, y in zip(xs, ys, strict=True)]
        if len(pts) == 1:
            pts = pts * 2
        draw.line(pts, fill="black", width=width, joint="curve")
        for p in (pts[0], pts[-1]):
            draw.ellipse(
                [p[0] - width / 2, p[1] - width / 2, p[0] + width / 2, p[1] + width / 2],
                fill="black",
            )
    return im


def drawings(root: Path = ROOT, per_category: int | None = None) -> list[list[list[list[int]]]]:
    out = []
    for f in sorted(root.glob("*.ndjson")):
        lines = [line for line in f.read_text().splitlines() if line.strip()]
        out.extend(json.loads(line)["drawing"] for line in lines[:per_category])
    return out
