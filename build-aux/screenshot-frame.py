#!/usr/bin/env -S uv run --script
# /// script
# requires-python = ">=3.11"
# dependencies = ["pillow>=11"]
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

RADIUS = 24  # libadwaita's 12 px window corners, at twice the size
MARGIN = 56
OFFSET = 6  # the shadow falls a little below the window
BLUR = 18
OPACITY = 0.3


def rounded(size: tuple[int, int]) -> Image.Image:
    mask = Image.new("L", size, 0)
    ImageDraw.Draw(mask).rounded_rectangle((0, 0, size[0] - 1, size[1] - 1), RADIUS, fill=255)
    return mask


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
    frame(Image.open(source)).save(target, optimize=True)


if __name__ == "__main__":
    main()
