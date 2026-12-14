# Requirements

**Problem.** People remember what a picture looked like long after they forget
its name. File managers search names; Rabisco searches the pictures.

| Stakeholder | Needs |
|-------------|-------|
| Desktop user | Find a picture from a vague visual memory, quickly and privately |
| GNOME | Native look and behaviour, low resource use |
| Developers | An engine reusable on other platforms |

## Use cases

![Use case diagram](diagrams/use-cases.drawio.svg)

## Functional requirements

| ID | Requirement | Priority | Verified by |
|----|-------------|:--------:|-------------|
| FR-1 | Search by a free-hand sketch | Must | `rabisco-cli bench`, `search` tests |
| FR-2 | Paint colours where they were | Must | `color` tests, painting benchmark |
| FR-3 | Refine with a description in any language | Should | parity tests |
| FR-4 | Find pictures similar to a given one (open, drop, paste or right-click it), with a similarity percentage | Should | `search` tests, CLI `--like` |
| FR-5 | Update results while drawing | Must | NFR-1 |
| FR-6 | Index folders incrementally, reusing desktop thumbnails | Must | `library`, `thumbnails` tests |
| FR-7 | Restrict a search to one folder | Should | `scope_range` |
| FR-8 | GNOME Files: *Find Similar Pictures*, *Search by Sketch…* | Must | Meson build, manual |
| FR-9 | Search from the Activities overview | Could | D-Bus, manual |
| FR-10 | Open, show in folder, copy and drag results | Should | manual |
| FR-11 | Command-line interface | Should | CLI |
| FR-12 | First-run tour of drawing, GNOME Files and Activities | Could | manual |

## Quality requirements

| ID | Attribute | Target | Measured |
|----|-----------|--------|---------:|
| NFR-1 | Query latency, 2,500 pictures, 15 W laptop CPU | median < 250 ms | 130 ms |
| NFR-2 | Index size | < 4 KB per picture | 2.1 KB |
| NFR-3 | Memory when not in use | no resident process | 0 |
| NFR-4 | Memory while searching, whole app | < 400 MB peak | 330 MB |
| NFR-5 | Accuracy, Sketchy memory recall | Top-10 ≥ 50 % | 59.0 % |
| NFR-6 | Privacy | no network access at run time | by design |
| NFR-7 | Portability | core builds for `wasm32` and Android | CI |
| NFR-8 | Robustness | corrupt or truncated index never trusted | `index` tests |
| NFR-9 | Accessibility | every control named for screen readers; menus from keyboard and touch | `build-aux/a11y-check.py` |
| NFR-10 | Translations | every string translatable | pt-BR 100 % |

## Priorities

```mermaid
quadrantChart
    title Value and effort
    x-axis Low effort --> High effort
    y-axis Low value --> High value
    quadrant-1 Core bets
    quadrant-2 Quick wins
    quadrant-3 Nice to have
    quadrant-4 Reconsider
    FR-1 sketch: [0.85, 0.95]
    FR-2 colour: [0.45, 0.80]
    FR-3 text: [0.70, 0.65]
    FR-4 similar: [0.30, 0.75]
    FR-12 tour: [0.25, 0.35]
    FR-5 live: [0.35, 0.90]
    FR-6 incremental: [0.55, 0.85]
    FR-7 scope: [0.15, 0.55]
    FR-8 Files: [0.30, 0.88]
    FR-9 Activities: [0.40, 0.45]
    FR-10 results: [0.25, 0.60]
    FR-11 CLI: [0.20, 0.35]
```

**Out of scope for 0.1:** video, cloud storage, faces, editing pictures.
