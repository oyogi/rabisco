# Architecture

Rabisco is a Rust engine with thin platform frontends. The engine turns a
drawing, a picture or a phrase into three cues (*what*, *where the outlines
are*, *where the colours are*), ranks a memory-mapped index with them, and
never touches the network.

## Components

![Component diagram](diagrams/components.drawio.svg)

*Figure 1. Components (UML 2.5). Source: Yogi Nam (2026).*

| Crate | Responsibility | Depends on | Runs on |
|-------|----------------|------------|---------|
| `rabisco-core` | Descriptors, index format, ranking | none | anywhere, incl. `wasm32`, Android |
| `rabisco-model` | SigLIP 2 encoders, Gemma tokenizer | core, ONNX Runtime | anywhere ONNX Runtime runs |
| `rabisco-library` | Folders, desktop thumbnails, incremental index | core, model | Linux / Unix |
| `rabisco-cli` | The command line: `index`, `search`, `bench`, and `mcp`, a server for AI agents. The app binary runs it as `rabisco <command>` | library | Linux / Unix |
| `rabisco-gnome` | GTK 4 + libadwaita app, Shell search provider | library | GNOME |
| `nautilus/` | GNOME Files menu items (Python, written by the app) | none (D-Bus only) | GNOME Files |

*Table 1. Crates and their boundaries. Source: Yogi Nam (2026).*

## Domain model

![Class diagram](diagrams/classes.drawio.svg)

*Figure 2. Domain model (UML 2.5 class diagram). Source: Yogi Nam (2026).*

## Searching while drawing

Strokes and keystrokes share one 120 ms delay. The window runs one search
at a time, rendering the sketch and ranking matches off the main loop. If
the input changes, the window discards the old results and searches only
the latest settled input. Each encoder remembers one input in RAM. Typing can reuse the
picture and drawing can reuse the text. The image cache is capped at 1 MiB.
Unloading the encoders clears both entries.

![Sequence diagram](diagrams/sequence-search.drawio.svg)

*Figure 3. A search while drawing (UML 2.5 sequence diagram). Source: Yogi Nam (2026).*

## Ranking

Each cue scores every candidate, scores are standardised (z-scores) over the
candidates, and the weighted sum ranks them. Standardising makes cues with
unrelated units comparable and lets any subset of cues be present.

| Cue | Descriptor | Size | Score |
|-----|-----------|-----:|-------|
| Semantic | SigLIP 2 embedding, `i8` + scale | 772 B | cosine, queries centred on their modality's mean |
| Shape | 6 orientations × 32 × 32 edge bits, dilated | 768 B | matches minus chance, binomial z-score |
| Colour | 12 × 12 CIE L\*a\*b\* grid | 432 B | painted cells only, best of 3 × 3 neighbours, Gaussian in ΔE |

*Table 2. The three cues. Source: Yogi Nam (2026).*

Default weights (semantic 1, shape 0.3, colour 1, text 1) were picked on the
validation split (see [benchmarks](benchmarks.md)). A search that starts from a
picture also scores that picture as if it were in the index: its fused score is
100 %, so every result gets a similarity that follows the ranking.

## Indexing

![Activity diagram](diagrams/activity-indexing.drawio.svg)

*Figure 4. Indexing (UML 2.5 activity diagram). Source: Yogi Nam (2026).*

Writers lock the cache directory and reload the latest snapshot before
scanning. An unchanged private index stays in place, without copying the
descriptors. Readers continue to use their existing mapping during updates.

If folders change during a scan, the next scan uses the latest selection and
processes all removals. The window and Activities restrict candidates to the
selected folders before ranking. Overlapping folders count once. An explicit
folder search in the window applies only to that search. The CLI and MCP can
search the full index.

## Deployment

![Deployment diagram](diagrams/deployment.drawio.svg)

*Figure 5. Deployment on a GNOME desktop (UML 2.5). Source: Yogi Nam (2026).*

At build time, `build-aux/pack-model.py` keeps every token reachable from
normalised characters, special tokens and byte fallbacks through any sequence
of tokenizer merges. The installed `tokens.bin` maps original IDs to these rows.
The graphs, scales, weights of retained rows and image index ID stay unchanged.
The engine also reads the full table from the pinned model download.

## Agents

`rabisco mcp` serves the [Model Context Protocol](https://modelcontextprotocol.io)
to an agent that starts it, one JSON-RPC message per line on stdin and stdout.
It answers each request independently, remembers the revision the client
chose with `initialize` and loads the model at the first search.

| Method | Answer |
|--------|--------|
| `server/discover`, `initialize` | Revisions 2026-07-28 to 2024-11-05, tools only |
| `tools/list` | `search_pictures`: `text`, `example`, `folder`, `n` (1 to 100). Read-only, closed world |
| `tools/call` | `results`: `path`, `score` and, with an example, `similarity`. A bad argument or an empty index returns `isError` and a hint |

*Table 3. The MCP server. Source: Yogi Nam (2026).*

## Index file

One file, columns aligned to 64 bytes, read through a memory map and replaced
atomically.

| Section | Type | Per picture |
|---------|------|-------------|
| header | magic `RABISCO\0`, version, layout, model id, offsets | none |
| id offsets / ids | `u64` / bytes (sorted paths) | path length + 8 |
| metadata | `mtime`, `size`, `width`, `height` | 24 |
| semantic | `i8` × 768 + `f32` scale | 772 |
| shape | `u64` × 96 | 768 |
| colour | `u8` × 432 | 432 |

*Table 4. Index file layout. Source: Yogi Nam (2026).*

Readers validate every bound before use. A truncated or foreign file is
rejected, never trusted.

## Decisions

| Decision | Why | Consequence |
|----------|-----|-------------|
| Rust engine, thin frontends | One tested engine for desktop, web and mobile, with no I/O in the core | The core builds for `wasm32` and Android unchanged |
| SigLIP 2 ViT-B/32, 256 px | Most accurate of five encoders on memory recall ([Table 4](benchmarks.md#choosing-the-encoder)), with multilingual text | Text search in Portuguese and other languages |
| 8-bit weights, float activations | Dynamic int8 fell to cosine 0.77 (activation outliers) | Cosine 0.9997 to the float model, and the 256k-token table is memory-mapped |
| A 6-bit token table, 8-bit towers | 4-bit weights lose too much of the image tower, while the token table keeps its accuracy at 6 bits ([Table 5](benchmarks.md#making-the-model-smaller)) | 38 MB smaller, text search unchanged |
| Centre queries on their modality's mean | Sketches embed far from photos (mean norm 0.88) | Top-1 doubles, and photo embeddings never change |
| One memory-mapped, immutable index file | Append-mostly data that fits in memory, so no database is needed | Instant opening, lock-free reads, atomic updates |
| No daemon | A resident model costs memory all day for an occasional tool | Zero memory when unused, D-Bus activation for the Shell |
| One binary for the window and the command line | `rabisco search` reads like any other command, and scripts and agents need no display | GTK starts only without a subcommand |
| Indexing at low priority, decodes on a memory budget | A first run over thousands of photos must not slow the desktop or exhaust memory | Nice 10 for every indexing thread, at most ~24 MP decoded at full size at once |
| Agents reach the engine over MCP on stdio, from the CLI | Agents start local tools as child processes, with no port and no daemon | Read-only and offline. The Flatpak serves it with `flatpak run io.github.oyogi.Rabisco mcp` |
| Ship only as a Flatpak | One build for every distribution, sandboxed, updated by the store | ONNX Runtime is built from source with the app, and each release also attaches a `.flatpak` bundle |
| GNOME Files extension in Python, written by the app | A Flatpak cannot install system files, and nautilus-python loads extensions from the user's data folder | One click to add, no root. It needs nautilus-python, and folders outside Pictures are lent through the document portal |

*Table 5. Architecture decisions. Source: Yogi Nam (2026).*
