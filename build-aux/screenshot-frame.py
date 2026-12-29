#!/usr/bin/env -S uv run --script
# Keep the Pillow pin in sync with ml/pyproject.toml.
# /// script
# requires-python = ">=3.11"
# dependencies = ["pillow @ https://github.com/python-pillow/Pillow/archive/f1d7ae17507a9131ee5f7599dd045a6ef4d40e08.tar.gz#sha256=df52016021bf423b62e56a09d5feb303d3ff429c320df4b2dbe7dff6bff25e05"]
# ///
"""gives a window capture the rounded corners and soft shadow of a gnome window.

the app's screenshot mode writes the window at twice its size, without the
compositor's frame. flathub wants the shadow and corners kept, so this adds
them: build-aux/screenshot-frame.py capture.png data/screenshots/main.png
"""

from __future__ import annotations

import sys
from pathlib import Path

from PIL import Image, ImageChops, ImageDraw, ImageFilter

RADIUS = 31  # just inside libadwaita's 15 px window corners, at twice the size
MARGIN = 56
OFFSET = 6  # the shadow falls a little below the window
BLUR = 18
OPACITY = 0.3


def rounded(size: tuple[int, int]) -> Image.Image:
    # drawn four times larger, because pillow does not smooth the edge
    mask = Image.new("L", (size[0] * 4, size[1] * 4), 0)
    box = (0, 0, mask.width - 1, mask.height - 1)
    ImageDraw.Draw(mask).rounded_rectangle(box, RADIUS * 4, fill=255)
    return mask.resize(size, Image.Resampling.BOX)


def frame(capture: Image.Image) -> Image.Image:
    window = capture.convert("RGBA")
    corners = rounded(window.size)
    window.putalpha(ImageChops.multiply(window.getchannel("A"), corners))
    size = (window.width + 2 * MARGIN, window.height + 2 * MARGIN)
    shadow = Image.new("L", size, 0)
    shadow.paste(corners, (MARGIN, MARGIN + OFFSET))
    shadow = shadow.filter(ImageFilter.GaussianBlur(BLUR)).point(lambda a: round(a * OPACITY))
    out = Image.new("RGBA", size, (0, 0, 0, 0))
    out.putalpha(shadow)
    out.alpha_composite(window, (MARGIN, MARGIN))
    return out


def main() -> None:
    source, target = (Path(a) for a in sys.argv[1:3])
    with Image.open(source) as capture:
        frame(capture).save(target, optimize=True)


if __name__ == "__main__":
    main()
