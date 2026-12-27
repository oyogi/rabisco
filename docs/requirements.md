# Requirements

Rabisco helps people find a picture when they remember what it looked like
but have forgotten its file name. See the [user guide](guide.md) for examples.

| Stakeholder | Needs |
|-------------|-------|
| Desktop user | Find a picture from a vague visual memory, quickly and privately |
| GNOME | Native look and behaviour, low resource use |
| Developers | An engine reusable on other platforms |

*Table 1. Stakeholders. Source: Yogi Nam (2026).*

## Use cases

![Users search by sketch, photo or description. GNOME Shell and Files can start searches.](diagrams/use-cases.drawio.svg)

*Figure 1. Use cases. Source: Yogi Nam (2026).*

## Functional requirements

| ID | Requirement | Priority | Verified by |
|----|-------------|:--------:|-------------|
| FR-1 | Search by a free-hand sketch | Must | `rabisco bench`, `search` tests |
| FR-2 | Paint colours where they were | Must | `color` tests, painting benchmark |
| FR-3 | Refine with a description in multiple languages | Should | parity tests, text benchmark |
| FR-4 | Find pictures similar to a given one (open, drop, paste or right-click it), with a similarity percentage | Should | `search` tests, CLI `--like` |
| FR-5 | Update results while drawing | Must | NFR-1 |
| FR-6 | Index the [supported picture formats](guide.md#picture-formats) incrementally and reuse desktop thumbnails | Must | `library`, `scan`, `thumbnails` tests |
| FR-7 | Restrict a search to one folder | Should | `scope_range` |
| FR-8 | GNOME Files: *Find Similar Pictures*, *Search by Sketch…* | Must | `ruff`, manual |
| FR-9 | Search from the Activities overview | Could | [D-Bus integration test](../build-aux/check-search.sh) |
| FR-10 | Open, show in folder, copy and drag results | Should | manual |
| FR-11 | Command-line interface | Should | CLI |
| FR-12 | First-run tour of drawing, GNOME Files and Activities | Could | manual |
| FR-13 | Paper that follows the style, or always light or dark | Could | manual |

*Table 2. Functional requirements (MoSCoW priority). Source: Yogi Nam (2026).*

## Quality requirements

| ID | Attribute | Target | Measured |
|----|-----------|--------|---------:|
| NFR-1 | Query latency, 2,501 pictures, 15 W laptop CPU | median < 250 ms | [Remeasure](benchmarks.md#cost) |
| NFR-2 | Index size | < 4 KB per picture | 2.1 KB |
| NFR-3 | Memory when not in use | no resident process | 0 |
| NFR-4 | Peak app memory, sketch / sketch with text | < 400 MB | 330 MB / 434 MB |
| NFR-5 | Accuracy, Sketchy memory recall | Top-10 ≥ 50 % | 59.0 % |
| NFR-6 | Privacy | no network access at run time | by design |
| NFR-7 | Portability | core builds for `wasm32` and Android | CI |
| NFR-8 | Robustness | corrupt or truncated index never trusted | `index` tests |
| NFR-9 | Accessibility | every control named for screen readers, menus from keyboard and touch | `build-aux/a11y-check.py` |
| NFR-10 | Translations | every string translatable, only native translations ship | Brazilian Portuguese UI |
| NFR-11 | Memory while indexing, 12 to 24 MP pictures | < 1 GB peak, other apps stay responsive | 562 MB, indexing at nice 10 |

*Table 3. Quality requirements, with the values measured on a 15 W laptop. Source: Yogi Nam (2026).*

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="charts/limits-dark.svg">
  <img src="charts/limits.svg" alt="Searching with a sketch and text used 434 MB against a 400 MB target. Sketch alone used 330 MB. Index size and indexing memory met their targets.">
</picture>

*Figure 2. Resource use against the targets in Table 3. Source: Yogi Nam and Codex (2026).*

Loading both encoders for a sketch with text exceeded the memory target by
34 MB in the [laptop measurements](benchmarks.md#cost).

## Priorities

![Requirements placed by value and effort](diagrams/priorities.drawio.svg)

*Figure 3. Value and effort of each functional requirement. Source: Yogi Nam (2026).*

Video, cloud storage, face recognition and picture editing are outside the scope of Rabisco.
