#!/usr/bin/env -S uv run --script
# /// script
# requires-python = ">=3.11"
# dependencies = []
# ///
"""draws the charts in docs/benchmarks.md from the tables in the same file.

run it after the tables change: build-aux/benchmark-charts.py
every chart comes in a light and a dark version, one for each github theme.
"""

from __future__ import annotations

import html
import math
import re
from dataclasses import dataclass
from pathlib import Path

DOCS = Path(__file__).resolve().parent.parent / "docs"
FONT = "system-ui, -apple-system, Segoe UI, Cantarell, Noto Sans, sans-serif"
WIDTH = 720
LABELS_END = 176  # right edge of the row labels
PLOT_START = 188
PLOT_WIDTH = 440  # 100 %
BAR = 20
RADIUS = 4  # rounded at the value end, square at the baseline
NUMBERS = ("no", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten")


@dataclass(frozen=True)
class Theme:
    suffix: str
    ink: str
    secondary: str
    grid: str
    baseline: str
    accent: str
    context: str


# the dataviz reference palette: slot 1 blue, and a gray for context
THEMES = (
    Theme("", "#191919", "#666666", "#e7e7e7", "#c2c2c2", "#257de0", "#949494"),
    Theme("-dark", "#efefef", "#9c9c9c", "#303030", "#474747", "#338ced", "#6e6e6e"),
)


def table(text: str, heading: str) -> list[list[str]]:
    """the rows of the first table under a heading, without header or bold."""
    section = text[text.index(f"\n## {heading}") :]
    rows = []
    for line in section.split("\n"):
        if line.startswith("|"):
            rows.append([c.strip().strip("*") for c in line.strip("|").split("|")])
        elif rows:
            break
    return rows[2:]


def percent(cell: str) -> float:
    return float(cell.rstrip(" %"))


def rounded(value: float) -> str:
    return f"{math.floor(value + 0.5)} %"


def text(x: float, y: float, words: str, fill: str, size: int = 13, **extra: str) -> str:
    attributes = "".join(f' {k.replace("_", "-")}="{v}"' for k, v in extra.items())
    return (
        f'<text x="{x:g}" y="{y:g}" fill="{fill}" font-size="{size}"{attributes}>'
        f"{html.escape(words)}</text>"
    )


def bar(y: float, value: float, fill: str) -> str:
    width = PLOT_WIDTH * value / 100
    r = min(RADIUS, width / 2)
    return (
        f'<path d="M{PLOT_START} {y:g}h{width - r:.1f}a{r:g} {r:g} 0 0 1 {r:g} {r:g}'
        f'v{BAR - 2 * r:g}a{r:g} {r:g} 0 0 1 {-r:g} {r:g}h{r - width:.1f}z" fill="{fill}"/>'
    )


def axis(top: float, bottom: float, theme: Theme) -> list[str]:
    """the baseline, and a scale underneath: no line crosses the value labels."""
    end = PLOT_START + PLOT_WIDTH
    line = f'stroke="{theme.baseline}" stroke-width="1" shape-rendering="crispEdges"'
    parts = [
        f'<path d="M{PLOT_START} {top:g}V{bottom:g}" {line}/>',
        f'<path d="M{PLOT_START} {bottom:g}H{end}" {line}/>',
    ]
    for share in (0, 50, 100):
        x = PLOT_START + PLOT_WIDTH * share / 100
        parts.append(f'<path d="M{x:g} {bottom:g}v5" {line}/>')
        parts.append(text(x, bottom + 20, f"{share} %", theme.secondary, 12, text_anchor="middle"))
    return parts


def svg(
    height: int, title: str, subtitle: str, description: str, body: list[str], theme: Theme
) -> str:
    return "\n".join(
        [
            f'<svg xmlns="http://www.w3.org/2000/svg" width="{WIDTH}" height="{height}" '
            f'viewBox="0 0 {WIDTH} {height}" font-family="{FONT}" role="img" '
            f'aria-labelledby="title desc">',
            f'<title id="title">{html.escape(title)}</title>',
            f'<desc id="desc">{html.escape(description)}</desc>',
            text(24, 34, title, theme.ink, 17, font_weight="600"),
            text(24, 56, subtitle, theme.secondary),
            *body,
            "</svg>",
            "",
        ]
    )


def sketches(doc: str, theme: Theme) -> str:
    rows = table(doc, "Sketches")
    alone = [percent(c) for c in rows[0][1:4]]
    rabisco = [percent(c) for c in next(r for r in rows if "default" in r[0])[1:4]]
    queries = re.search(r"## Sketches \(test split, ([\d,]+) queries\)", doc)[1]
    photos = re.search(r"\(([\d,]+) photos\)", doc)[1]
    groups = ("First result", "In the first 10", "In the first 50")
    legend = [
        f'<rect x="24" y="76" width="12" height="12" rx="3" fill="{theme.accent}"/>',
        text(42, 86, "Rabisco", theme.secondary),
        f'<rect x="124" y="76" width="12" height="12" rx="3" fill="{theme.context}"/>',
        text(142, 86, "The AI model alone", theme.secondary),
    ]
    body = [*legend, *axis(102, 290, theme)]
    for i, (group, ours, theirs) in enumerate(zip(groups, rabisco, alone, strict=True)):
        y = 110 + i * 64
        body.append(text(LABELS_END, y + 25.5, group, theme.ink, text_anchor="end"))
        for offset, value, fill, ink in (
            (0, ours, theme.accent, theme.ink),
            (BAR + 2, theirs, theme.context, theme.secondary),
        ):
            body.append(bar(y + offset, value, fill))
            end = PLOT_START + PLOT_WIDTH * value / 100
            body.append(text(end + 6, y + offset + 14.5, rounded(value), ink, 12))
    description = "Bar chart. " + " ".join(
        f"{g}: {rounded(o)} with Rabisco and {rounded(t)} with the AI model alone."
        for g, o, t in zip(groups, rabisco, alone, strict=True)
    )
    return svg(
        326,
        "How often the photo you drew is found",
        f"{queries} drawings from memory, each searched among {photos} photos",
        description,
        body,
        theme,
    )


def words(doc: str, theme: Theme) -> str:
    rows = table(doc, "Text")
    shares = [(r[0], percent(r[3])) for r in rows]
    categories = re.search(r"## Text \(test split, (\d+) categories\)", doc)[1]
    body = axis(78, 234, theme)
    for i, (language, share) in enumerate(shares):
        y = 84 + i * 30
        body.append(text(LABELS_END, y + 14.5, language, theme.ink, text_anchor="end"))
        body.append(bar(y, share, theme.accent))
        end = PLOT_START + PLOT_WIDTH * share / 100
        body.append(text(end + 6, y + 14.5, rounded(share), theme.ink, 12))
    description = (
        "Bar chart of the right results among the first 10: "
        + ", ".join(f"{language} {rounded(share)}" for language, share in shares)
        + "."
    )
    return svg(
        270,
        f"Words find the right pictures in {NUMBERS[len(shares)]} languages",
        f"Of the first 10 results, the share that matches the word typed, over {categories} words",
        description,
        body,
        theme,
    )


def main() -> None:
    doc = (DOCS / "benchmarks.md").read_text()
    (DOCS / "charts").mkdir(exist_ok=True)
    for theme in THEMES:
        for name, draw in (("sketches", sketches), ("words", words)):
            (DOCS / "charts" / f"{name}{theme.suffix}.svg").write_text(draw(doc, theme))


if __name__ == "__main__":
    main()
