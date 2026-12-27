#!/usr/bin/env -S uv run --script
# /// script
# requires-python = ">=3.11"
# dependencies = []
# ///
"""draws the charts in docs/ from the tables they show, so the two never disagree.

run it after a table changes: build-aux/charts.py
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
LABELS_END = 200  # right edge of the row labels
PLOT_START = 212
PLOT_WIDTH = 420  # 100 %
BAR = 20
RADIUS = 4  # rounded at the value end, square at the baseline
NUMBERS = ("no", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten")
# quality requirements with a numeric limit, in plain words
LIMITS = {
    "NFR-1": ("Search time",),
    "NFR-2": ("Index size per picture",),
    "NFR-4": ("Memory, sketch", "Memory, sketch + text"),
    "NFR-11": ("Memory while indexing",),
}


@dataclass(frozen=True)
class Theme:
    suffix: str
    ink: str
    secondary: str
    baseline: str
    accent: str
    context: str
    track: str
    over: str


# the dataviz reference palette: blue for what matters, gray for context, and a
# lighter blue (darker on dark) for the unused part of a limit
THEMES = (
    Theme("", "#191919", "#666666", "#c2c2c2", "#257de0", "#949494", "#cce3fd", "#bf4c00"),
    Theme("-dark", "#efefef", "#9c9c9c", "#474747", "#338ced", "#6e6e6e", "#0e3d7e", "#ffa348"),
)


@dataclass(frozen=True)
class Row:
    cells: list[str]
    bold: bool


def table(text: str, heading: str) -> list[Row]:
    """the rows of the first table under a heading, without its header."""
    section = text[text.index(f"\n## {heading}") :]
    rows = []
    for line in section.split("\n"):
        if line.startswith("|"):
            cells = [c.strip() for c in line.strip("|").split("|")]
            rows.append(Row([c.strip("*") for c in cells], cells[0].startswith("**")))
        elif rows:
            break
    return rows[2:]


def percent(cell: str) -> float:
    return float(cell.rstrip(" %"))


def rounded(value: float) -> str:
    return f"{math.floor(value + 0.5)} %"


def number(value: float) -> str:
    return f"{value:,.0f}" if value.is_integer() else f"{value:g}"


def text(x: float, y: float, words: str, fill: str, size: int = 13, **extra: str) -> str:
    attributes = "".join(f' {k.replace("_", "-")}="{v}"' for k, v in extra.items())
    return (
        f'<text x="{x:g}" y="{y:g}" fill="{fill}" font-size="{size}"{attributes}>'
        f"{html.escape(words)}</text>"
    )


def bar(y: float, share: float, fill: str, full: float = PLOT_WIDTH) -> str:
    """a bar from the baseline, `share` of `full` pixels long."""
    width = full * share / 100
    r = min(RADIUS, width / 2)
    return (
        f'<path d="M{PLOT_START} {y:g}h{width - r:.1f}a{r:g} {r:g} 0 0 1 {r:g} {r:g}'
        f'v{BAR - 2 * r:g}a{r:g} {r:g} 0 0 1 {-r:g} {r:g}h{r - width:.1f}z" fill="{fill}"/>'
    )


def value_at(share: float) -> float:
    """where the label of a bar `share` long starts."""
    return PLOT_START + PLOT_WIDTH * share / 100 + 6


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
    alone = [percent(c) for c in rows[0].cells[1:4]]
    rabisco = [percent(c) for c in next(r for r in rows if r.bold).cells[1:4]]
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
        for offset, share, fill, ink in (
            (0, ours, theme.accent, theme.ink),
            (BAR + 2, theirs, theme.context, theme.secondary),
        ):
            body.append(bar(y + offset, share, fill))
            body.append(text(value_at(share), y + offset + 14.5, rounded(share), ink, 12))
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


def bar_rows(rows: list[tuple[str, float, bool]], theme: Theme) -> list[str]:
    """one bar per row, the highlighted ones in the accent colour."""
    body = axis(78, 84 + len(rows) * 30, theme)
    for i, (label, share, highlight) in enumerate(rows):
        y = 84 + i * 30
        fill, ink = (theme.accent, theme.ink) if highlight else (theme.context, theme.secondary)
        body.append(text(LABELS_END, y + 14.5, label, theme.ink, text_anchor="end"))
        body.append(bar(y, share, fill))
        body.append(text(value_at(share), y + 14.5, rounded(share), ink, 12))
    return body


def words(doc: str, theme: Theme) -> str:
    shares = [(r.cells[0], percent(r.cells[3])) for r in table(doc, "Text")]
    categories = re.search(r"## Text \(test split, (\d+) categories\)", doc)[1]
    body = bar_rows([(language, share, True) for language, share in shares], theme)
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


def encoders(doc: str, theme: Theme) -> str:
    rows = [
        (r.cells[0].removesuffix(", 256 px"), percent(r.cells[3]), r.bold)
        for r in table(doc, "Choosing the encoder")
    ]
    chosen = next(name for name, _, bold in rows if bold)
    family = chosen.split(" ViT")[0]
    description = (
        "Bar chart of how often each model alone puts the drawn photo in the first 10 results: "
        + ", ".join(f"{name} {rounded(share)}" for name, share, _ in rows)
        + f". Rabisco uses {chosen}."
    )
    return svg(
        270,
        f"Why Rabisco uses {family}",
        "How often each AI model, on its own, puts the drawn photo in the first 10 results",
        description,
        bar_rows(rows, theme),
        theme,
    )


def limits(doc: str, theme: Theme) -> str:
    """each limit as a full track, and the part of it that rabisco uses."""
    meters = []
    for row in table(doc, "Quality requirements"):
        if row.cells[0] not in LIMITS:
            continue
        limit, unit = re.search(r"<\s*([\d.,]+)\s*(ms|KB|MB|GB)", row.cells[2]).groups()
        values = re.findall(r"([\d.,]+)\s*(ms|KB|MB|GB)", row.cells[3])
        if not values and "[Remeasure]" in row.cells[3]:
            continue
        for name, (used, used_unit) in zip(LIMITS[row.cells[0]], values, strict=True):
            top = float(limit.replace(",", "")) * (1000 if (unit, used_unit) == ("GB", "MB") else 1)
            meters.append((name, float(used.replace(",", "")), top, used_unit))
    # Keep every target aligned, leaving room for values above the target.
    full = 340 / max(1, max(used / top for _, used, top, _ in meters))
    body = []
    for i, (name, used, top, unit) in enumerate(meters):
        y = 84 + i * 30
        body.append(text(LABELS_END, y + 14.5, name, theme.ink, text_anchor="end"))
        body.append(bar(y, 100, theme.track, full))
        fill = theme.over if used > top else theme.accent
        body.append(bar(y, 100 * used / top, fill, full))
        body.append(
            f'<path d="M{PLOT_START + full:.1f} {y - 2}v{BAR + 4}" '
            f'stroke="{theme.ink}" stroke-width="1.5"/>'
        )
        label = f"{number(used)} / {number(top)} {unit}"
        body.append(text(PLOT_START + 350, y + 14.5, label, theme.ink, 12))
    description = "Bar chart of what Rabisco uses against each limit. " + " ".join(
        f"{name}: {number(used)} of {number(top)} {unit}." for name, used, top, unit in meters
    )
    return svg(
        84 + len(meters) * 30 + 14,
        "Resource use against project targets",
        "The vertical mark shows the target for each row. Orange bars exceed it.",
        description,
        body,
        theme,
    )


def main() -> None:
    benchmarks = (DOCS / "benchmarks.md").read_text()
    requirements = (DOCS / "requirements.md").read_text()
    charts = {
        "sketches": (sketches, benchmarks),
        "words": (words, benchmarks),
        "encoders": (encoders, benchmarks),
        "limits": (limits, requirements),
    }
    (DOCS / "charts").mkdir(exist_ok=True)
    for theme in THEMES:
        for name, (draw, doc) in charts.items():
            (DOCS / "charts" / f"{name}{theme.suffix}.svg").write_text(draw(doc, theme))


if __name__ == "__main__":
    main()
