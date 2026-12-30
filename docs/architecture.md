# How Rabisco works

[Search](#ranking) · [Components](#components) · [Live results](#searching-while-drawing) · [Index](#indexing) · [GNOME](#deployment) · [CLI](#command-line) · [MCP](#agents)

Rabisco does the expensive work when it indexes a folder. Each photo gets
a compact description of its subject, edges and colours. A new search reads
those descriptions from disk through a memory map. It only needs to encode
the query.

## Ranking

![Sketches and photos provide subject, shape and colour scores. Text adds a subject score. The engine standardises and combines scores over the selected pictures.](diagrams/pipeline.drawio.svg)

*Figure 1. From search input to ranked photos. Source: Yogi Nam and Codex (2026).*

| Cue | Stored per photo | Comparison |
|---|---:|---|
| [Subject](../crates/rabisco-core/src/semantic.rs) | 772 B | Cosine similarity of 768-dimensional SigLIP 2 vectors |
| [Shape](../crates/rabisco-core/src/shape.rs) | 768 B | Edge overlap above chance in six directions on a 32 × 32 grid |
| [Colour](../crates/rabisco-core/src/color.rs) | 432 B | Perceptual distance in a 12 × 12 Lab grid, allowing a one-cell shift |

*Table 1. Descriptors for one indexed photo. Source: Yogi Nam (2026).*

For the [laptop sketch](../README.md#use), the screen outline favours photos
with edges in the same places. Brown strokes favour wood tones in the painted
areas. Blank paper adds no colour constraint. Adding “laptop” supplies a
second subject score alongside the drawing.

[Query construction](../crates/rabisco-library/src/lib.rs) asks the
[encoders](../crates/rabisco-model/src/lib.rs) to centre sketch and text
vectors on their respective means. Photo vectors stay unchanged.
The [ranker](../crates/rabisco-core/src/search.rs) converts
each score to a z-score over the selected photos, skips constant scores and
sums the weighted values.

- Sketches use weights of 1 for subject and 0.3 for shape. Colour rises with
  painted coverage, reaching 1 at 25% coverage. Text has weight 1.
- Example photos use 2 for subject, 0.15 for shape and 0.5 for colour. With
  a photo alone, the example's own score sets the 100% reference. If the
  reference score is too close to zero, Rabisco omits the percentage except
  for the indexed example itself. That file still shows 100% when it is the
  only picture in a folder.

See the [benchmark protocol and results](benchmarks.md#protocol).

## Components

![The GTK app and command line share the library, which calls the model and core. The Files extension launches the app.](diagrams/components.drawio.svg)

*Figure 2. Components and their interfaces. Source: Yogi Nam (2026).*

| Code | Responsibility |
|---|---|
| [rabisco-gnome](../crates/rabisco-gnome/src) | GTK 4 and libadwaita window, drawing tools and GNOME Shell search provider |
| [nautilus](../nautilus/rabisco.py) | Optional Python menu items that open Rabisco from GNOME Files |
| [rabisco-cli](../crates/rabisco-cli/src) | Terminal commands, benchmarks and the MCP server |
| [rabisco-library](../crates/rabisco-library/src) | Folder scans, desktop thumbnails, snapshots and search scope |
| [rabisco-model](../crates/rabisco-model/src) | ONNX Runtime sessions and a memory-mapped Gemma tokenizer |
| [rabisco-core](../crates/rabisco-core/src) | Descriptors, index layout and ranking without I/O or a model runtime |

*Table 2. Source map. Source: Yogi Nam (2026).*

## Domain model

![Library holds an index snapshot. A Request becomes a Query with optional subject, shape and colour comparisons. Each Hit identifies a row in the index.](diagrams/classes.drawio.svg)

*Figure 3. Main types and relationships, with selected fields and methods. Source: Yogi Nam and Codex (2026).*

## Searching while drawing

![The window waits for a pause, runs one search in a worker, then displays its results only if the input is still current.](diagrams/sequence-search.drawio.svg)

*Figure 4. A stroke from the canvas to the results grid. Source: Yogi Nam and Codex (2026).*

The [window](../crates/rabisco-gnome/src/window.rs) waits for 120 ms of
quiet after a stroke or keystroke. A worker renders the sketch and ranks
the matches. If input changes during a search, the window discards the old
results and runs only the latest settled query.

Each interactive encoder remembers its last input. Editing the description
can reuse the picture vector and drawing can reuse the text vector. Pictures
larger than 1 MiB bypass this cache. After 90 seconds without a search, the app
and the MCP server unload the encoders and clear both entries.

## Indexing

![A scan reuses unchanged entries, processes new or modified files in batches and atomically replaces the index when needed.](diagrams/activity-indexing.drawio.svg)

*Figure 5. Incremental indexing and checkpoints. Source: Yogi Nam and Codex (2026).*

The app indexes at low priority using a separate model. It checks desktop
thumbnails against the original file's timestamps, size and URI where available.
For folders shared through the document portal, the window, CLI and MCP use
the host path to find thumbnails and the portal path to read the original.
A detected edit within the same second requires decoding the original because
the thumbnail records only whole seconds. Both paths store dimensions after
applying the EXIF orientation. Full-size decodes share a 192 MB budget. A
larger picture runs alone, and one that needs more than 600 MB is skipped.

During a long scan, checkpoints make partial results available. Each rewrites
the index, so the next one waits for 10% of new pictures. Closing the app saves
what it has described.

Writers lock the cache directory and reload the latest snapshot before scanning.
An unchanged private index stays in place. A pending scan uses the latest
folder selection and keeps track of every removal. Readers can keep using
their previous snapshot throughout the update. Refresh only infers deletions
inside successfully scanned folders. Other roots, inaccessible subtrees and
edits still waiting at a checkpoint keep their previous entries. Rabisco
checks a file again after decoding it. A concurrent edit or a failed read
leaves the previous entry available for retry on the next scan. The reported
total counts the published rows. Unreadable files and scan errors are reported
separately from removals.

Searches check the index file's device and inode to pick up replacements by
other processes. They check each picture's inode, size, modification time,
inode change time and readability before
normalising scores so missing or edited pictures cannot skew the visible
matches. If a finalist disappears during ranking, the engine recomputes
the scores once using the same query. Edited pictures reappear after a
refresh. Activities verifies the result paths and uses the same thumbnail
checks as the indexer.

Each index holds vectors from a single image encoder. When changing encoders,
refresh every indexed folder together or use a separate `--cache` directory.
The previous index stays in place if migration stops early or an indexed
picture cannot be read, even if the desktop has a thumbnail.

## Index file

| Section | Encoding | Per picture |
|---|---|---:|
| Header | Magic `RABISCO\0`, version, layout, model ID and offsets | Shared |
| Sorted paths | `u64` offsets and raw bytes | Path length + 8 B |
| Metadata | Modification and inode change times (seconds and nanoseconds), inode, size, width and height | 56 B |
| Subject | 768 signed bytes and a 32-bit scale | 772 B |
| Shape | 96 × `u64` | 768 B |
| Colour | 432 × `u8` | 432 B |

*Table 3. Columns in index.rbx. Source: Yogi Nam (2026).*

The [index reader](../crates/rabisco-core/src/index.rs) checks the header,
layout, disjoint section bounds and strictly increasing paths before exposing
the 64-byte-aligned columns. Writers sync
a private temporary file, then rename it over the previous file.

Version 3 detects replacements and edits that preserve file size and
modification time. A permissions change can also advance the inode change
time and trigger a refresh. Versions 1 and 2 remain searchable. The first
refresh describes each available picture again. Entries on disconnected
drives keep their old descriptors until the drives return. If the version
or descriptor layout is incompatible, Rabisco stops before writing.
Use a separate `--cache` directory when testing alongside Rabisco 0.9.1
or earlier. Those releases cannot read version 3 and can replace the index.

## Deployment

![GNOME Shell and Files communicate with the Flatpak over D-Bus. The document portal grants access to selected folders. MCP clients use standard input and output.](diagrams/deployment.drawio.svg)

*Figure 6. Rabisco on a GNOME desktop. Source: Yogi Nam (2026).*

The Flatpak bundles the model and ONNX Runtime. The [packing script](../build-aux/pack-model.py)
retains every token reachable after normalisation, including special tokens,
byte fallbacks and possible merges. It maps original IDs to 181,338 rows
instead of storing all 256,000. The installed table takes 114.2 MB. The
retained weights, graphs and image index ID stay unchanged, so existing
photo indexes remain usable.

The window and Activities restrict candidates to selected folders before
ranking. Overlapping folders count once. A one-off folder search overrides
the window's default selection. See [storage and permissions](guide.md#privacy).

## Command line

```sh
flatpak run io.github.oyogi.Rabisco index
flatpak run io.github.oyogi.Rabisco info
flatpak run io.github.oyogi.Rabisco search --text "a dog on the beach"
flatpak run io.github.oyogi.Rabisco search --like ~/Pictures/photo.jpg
```

The first command refreshes Pictures. With explicit folders, a previously
indexed drive that is unavailable counts as unreadable. The other folders
still refresh. An unknown missing path stops the command.
`info` reports the index size, picture count and model availability.
Searches cover the entire index by
default. Use `--in` to limit the folder, `-n` for the number of matches and
`--json` for one JSON object per result, with a `uri` if the file name is not
valid UTF-8. Both the CLI and MCP report an error if the selected model
lacks a requested text encoder. Text that normalises to an empty string is
ignored. A CLI search needs at least one active cue. Giving a cue zero weight
disables it. With all three image weights at zero, the CLI skips opening
the sketch and example files. Run
`flatpak run io.github.oyogi.Rabisco search --help` for all options.

## Agents

| Method | Behaviour |
|---|---|
| `server/discover`, `initialize` | Stateless revision 2026-07-28 or negotiated revisions back to 2024-11-05 |
| `tools/list` | Read-only `search_pictures` tool with `text`, `example`, `folder` and `n` (1 to 100) |
| `tools/call` | Returns paths, scores and, for a photo alone, similarity when available |

*Table 4. Model Context Protocol methods. Source: Yogi Nam (2026).*

An [MCP](https://modelcontextprotocol.io) client can launch the
[server](../crates/rabisco-cli/src/mcp.rs) over standard input and output.
Discovery works without a model. If a search fails because the model is
missing, install it and retry in the same session.
Supply a nonblank description, an example path or both. The server searches
the full index unless given a folder. Both `example` and `folder` accept
absolute paths and local `file:///` URIs. When a result provides a `uri`, use it
as the next `example` to preserve the exact file name. The client receives
file paths and scores, so check its privacy settings before connecting. To connect
[Claude Code](https://code.claude.com/docs/en/mcp), run

```sh
claude mcp add --transport stdio rabisco -- flatpak run io.github.oyogi.Rabisco mcp
```

## Decisions

| Decision | Reason |
|---|---|
| A shared Rust engine | The core builds for WebAssembly and Android without GTK. Only the Linux app ships as a Flatpak. |
| [SigLIP 2](benchmarks.md#choosing-the-encoder) | It gave the best sketch recall of five encoders and supports multilingual text. |
| [8-bit towers and a 6-bit token table](benchmarks.md#making-the-model-smaller) | Reduces download size while retaining the measured search quality. |
| Immutable snapshots | Searches can continue while a writer publishes a new index. |
| One executable, no permanent service | The desktop starts Rabisco on demand. Terminal commands run without a display. |
| Optional Files extension | Users can install the menu items without system-wide changes. |

*Table 5. Architecture decisions. Source: Yogi Nam (2026).*

[User guide](guide.md) · [Requirements](requirements.md) · [Benchmarks](benchmarks.md) · [Contributing](../CONTRIBUTING.md)
