# Architecture

Rabisco is a Rust engine with thin platform frontends. The engine turns a
drawing, a picture or a phrase into three cues (*what*, *where the outlines
are*, *where the colours are*), ranks a memory-mapped index with them, and
never touches the network. Diagrams are UML 2.5 and editable: open any
`.drawio.svg` in [diagrams.net](https://app.diagrams.net).

## Components

![Component diagram](diagrams/components.drawio.svg)

| Crate | Responsibility | Depends on | Runs on |
|-------|----------------|------------|---------|
| `rabisco-core` | Descriptors, index format, ranking | — | anywhere, incl. `wasm32`, Android |
| `rabisco-model` | SigLIP 2 encoders, Gemma tokenizer | core, ONNX Runtime | anywhere ONNX Runtime runs |
| `rabisco-library` | Folders, desktop thumbnails, incremental index | core, model | Linux / Unix |
| `rabisco-cli` | `index`, `search`, `bench` | library | Linux / Unix |
| `rabisco-gnome` | GTK 4 + libadwaita app, Shell search provider | library | GNOME |
| `nautilus/` | GNOME Files menu items (C) | — (D-Bus only) | GNOME Files |

## Domain model

![Class diagram](diagrams/classes.drawio.svg)

## Searching while drawing

Every stroke schedules a search after 120 ms of quiet. Searches run off the
main loop; a generation counter drops results that a newer search has
superseded, so the UI never shows stale matches.

![Sequence diagram](diagrams/sequence-search.drawio.svg)

## Ranking

Each cue scores every candidate, scores are standardised (z-scores) over the
candidates, and the weighted sum ranks them. Standardising makes cues with
unrelated units comparable and lets any subset of cues be present.

| Cue | Descriptor | Size | Score |
|-----|-----------|-----:|-------|
| Semantic | SigLIP 2 embedding, `i8` + scale | 772 B | cosine; queries centred on their modality's mean ([ADR 4](adr/0004-close-the-modality-gap-at-query-time.md)) |
| Shape | 6 orientations × 32 × 32 edge bits, dilated | 768 B | matches minus chance, binomial z-score |
| Colour | 12 × 12 CIE L\*a\*b\* grid | 432 B | painted cells only, best of 3 × 3 neighbours, Gaussian in ΔE |

Default weights (semantic 1, shape 0.3, colour 1, text 1) were picked on the
validation split; see [benchmarks](benchmarks.md).

## Indexing

![Activity diagram](diagrams/activity-indexing.drawio.svg)

## Deployment

![Deployment diagram](diagrams/deployment.drawio.svg)

## Index file

One file, columns aligned to 64 bytes, read through a memory map and replaced
atomically ([ADR 5](adr/0005-one-memory-mapped-index-file.md)).

| Section | Type | Per picture |
|---------|------|-------------|
| header | magic `RABISCO\0`, version, layout, model id, offsets | — |
| id offsets / ids | `u64` / bytes (sorted paths) | path length + 8 |
| metadata | `mtime`, `size`, `width`, `height` | 24 |
| semantic | `i8` × 768 + `f32` scale | 772 |
| shape | `u64` × 96 | 768 |
| colour | `u8` × 432 | 432 |

Readers validate every bound before use; a truncated or foreign file is
rejected, never trusted.

## Decisions

See [ADRs](adr/README.md).
