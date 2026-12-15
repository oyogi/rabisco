# Requirements

**Problem.** People remember what a picture looked like long after they forget
its name. File managers search names. Rabisco searches the pictures.

| Stakeholder | Needs |
|-------------|-------|
| Desktop user | Find a picture from a vague visual memory, quickly and privately |
| GNOME | Native look and behaviour, low resource use |
| Developers | An engine reusable on other platforms |

*Table 1. Stakeholders. Source: Yogi Nam (2026).*

## Use cases

![Use case diagram](diagrams/use-cases.drawio.svg)

*Figure 1. Use cases. Source: Yogi Nam (2026).*

## Functional requirements

| ID | Requirement | Priority | Verified by |
|----|-------------|:--------:|-------------|
| FR-1 | Search by a free-hand sketch | Must | `rabisco bench`, `search` tests |
| FR-2 | Paint colours where they were | Must | `color` tests, painting benchmark |
| FR-3 | Refine with a description in any language | Should | parity tests, text benchmark |
| FR-4 | Find pictures similar to a given one (open, drop, paste or right-click it), with a similarity percentage | Should | `search` tests, CLI `--like` |
| FR-5 | Update results while drawing | Must | NFR-1 |
| FR-6 | Index folders incrementally, reusing desktop thumbnails: JPEG, PNG, WebP, HEIC, AVIF, JPEG XL, GIF, BMP and TIFF | Must | `library`, `scan`, `thumbnails` tests |
| FR-7 | Restrict a search to one folder | Should | `scope_range` |
| FR-8 | GNOME Files: *Find Similar Pictures*, *Search by Sketch…* | Must | `ruff`, manual |
| FR-9 | Search from the Activities overview | Could | D-Bus, manual |
| FR-10 | Open, show in folder, copy and drag results | Should | manual |
| FR-11 | Command-line interface | Should | CLI |
| FR-12 | First-run tour of drawing, GNOME Files and Activities | Could | manual |
| FR-13 | Paper that follows the style, or always light or dark | Could | manual |

*Table 2. Functional requirements (MoSCoW priority). Source: Yogi Nam (2026).*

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
| NFR-9 | Accessibility | every control named for screen readers, menus from keyboard and touch | `build-aux/a11y-check.py` |
| NFR-10 | Translations | every string translatable, only native translations ship | pt-BR 100 % |
| NFR-11 | Memory while indexing, 12 to 24 MP pictures | < 1 GB peak, other apps stay responsive | 674 MB, indexing at nice 10 |

*Table 3. Quality requirements, with the values measured on a 15 W laptop. Source: Yogi Nam (2026).*

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="charts/limits-dark.svg">
  <img src="charts/limits.svg" alt="Bar chart: search time, index size, and memory while searching and while indexing, each as the part of its limit that Rabisco uses. All four stay under their limits.">
</picture>

*Figure 2. How much of each limit in Table 3 Rabisco uses. Source: Yogi Nam (2026).*

## Priorities

![Requirements placed by value and effort](diagrams/priorities.drawio.svg)

*Figure 3. Value and effort of each functional requirement. Source: Yogi Nam (2026).*

**Out of scope for 0.1:** video, cloud storage, faces, editing pictures.
