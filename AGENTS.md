# AGENTS.md

Rabisco finds pictures from a sketch: a Rust engine, a GTK 4 app shipped as a
Flatpak, a Python extension for GNOME Files, and Python tooling that builds the
model bundle.

## Map

| Path | Contents |
|------|----------|
| `crates/rabisco-core` | Descriptors (`shape.rs`, `color.rs`, `semantic.rs`), index format (`index.rs`), ranking (`search.rs`). No I/O. |
| `crates/rabisco-model` | ONNX Runtime encoders, Gemma BPE over memory-mapped tables |
| `crates/rabisco-library` | Folder scans, desktop thumbnails, decoding, incremental refresh, `search` |
| `crates/rabisco-cli` | The command line (`index`, `search`, `mcp`, `bench`), which the app binary runs as `rabisco <command>` |
| `crates/rabisco-gnome` | GTK 4 / libadwaita app, UI in `ui/*.blp` (Blueprint) |
| `nautilus/` | GNOME Files extension (nautilus-python), written to the user's data folder by the app. It only launches the app. |
| `data/`, `po/` | Desktop integration files and translations |
| `ml/` | Model export and sweeps (`uv`) |
| `build-aux/flatpak` | Flatpak manifest for local builds and release bundles, ONNX Runtime from source, offline crate sources |
| `docs/` | Requirements, architecture and decisions, benchmarks. Diagrams in `docs/diagrams` (draw.io), charts in `docs/charts` |

## Commands

```sh
cargo test --workspace --exclude rabisco-gnome
cargo clippy --workspace --exclude rabisco-gnome --all-targets -- -D warnings
build-aux/fetch-model.sh ~/.local/share/rabisco/models
RABISCO_MODEL_DIR=~/.local/share/rabisco/models/siglip2-b32-256-w8-t6 cargo test -p rabisco-model -- --ignored
cargo run --release -p rabisco-cli -- bench --split val --sweep
```

The GNOME crate needs GTK headers: see `.claude/skills/gnome-build`.

## Skills

`.claude/skills` holds the procedures: `benchmark`, `model-bundle`, `gnome-build`,
`release` and `flathub`. Use them rather than rediscovering the steps.
`.agents/skills` is a link to the same folder, for Codex.

## Invariants

- `rabisco-core` does no I/O, spawns no threads (except rayon behind `parallel`) and knows no model runtime. It builds for `wasm32-unknown-unknown` with `--no-default-features`.
- Changing `shape::WORDS`, `color::BYTES` or the file layout bumps `index::VERSION`. Readers reject, never misread.
- Index files are immutable: write a new one and rename it over the old.
- Weights and thresholds are tuned on the validation split. Only test numbers are published.
- The model bundle is pinned by SHA-256 in `build-aux/fetch-model.sh`.
- UI strings use gettext. Strings inside `glib::clone!` are not extracted, so hoist them.
- No network access at run time.
- Indexing runs at low priority, and full-size decodes share a memory budget (`decode::Share`).
- Only translations written or reviewed by native speakers ship.
- Flathub forbids AI in its manifests and submission pull requests: never open, write or automate them (see the `flathub` skill).

## Conventions

- Conventional Commits with scopes `core`, `model`, `library`, `cli`, `gnome`, `nautilus`, `ml`, `build`, `ci`.
- Zero clippy warnings (pedantic), `rustfmt` with `max_width = 120`.
- Documentation is short, with tables before prose. Every table and figure has a numbered caption ending in "Source: <author> (<year>).", naming whoever made it (e.g. "Source: Yogi Nam (2026)."). No Mermaid or text diagrams: draw an image in draw.io.
- Diagrams follow the code: a change that alters structure updates its `docs/diagrams/*.drawio.svg` in the same commit.
- Charts follow the tables: `build-aux/charts.py` redraws `docs/charts` from the tables in `docs/`.

## Done means

Tests and clippy pass, `meson test` passes, and if ranking changed the benchmark
tables in `docs/benchmarks.md`, its charts and the README's headline number are
rerun.
