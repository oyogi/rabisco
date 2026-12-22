# Contributing

## Set up

To build the GNOME app locally, use the dependencies listed in the
[Fedora Containerfile](build-aux/Containerfile). Run these commands from
the repository root.

```sh
export RABISCO_MODEL_DIR="$(build-aux/fetch-model.sh ~/.local/share/rabisco/models)"
meson setup build -Dprofile=debug
meson compile -C build
build/rabisco --version
```

The model download is needed for search and inference tests. The build
and unit tests work without it. For a container build, use

```sh
docker build -t rabisco-dev -f build-aux/Containerfile build-aux
docker run --rm -v "$PWD:/src" -w /src rabisco-dev \
  sh -ec 'meson setup /tmp/build -Dprofile=debug && meson compile -C /tmp/build && meson test -C /tmp/build'
```

## Build and test

| Tests | What they check | Run |
|-------|-----------------|-----|
| Engine | descriptors, index format, ranking, tokenizer, SIMD kernels, decoding, the command line and MCP | `cargo test --workspace --exclude rabisco-gnome` |
| Python | ruff lint and format, type annotations included | `uvx ruff check ml build-aux nautilus && uvx ruff format --check ml build-aux nautilus` |
| GNOME | queue, portals, desktop entry, AppStream, GSettings, D-Bus and version agreement | `cargo test -p rabisco-gnome && meson test -C build` |
| Model | Rust encoders match PyTorch, and ONNX Runtime loads | `cargo test --release -p rabisco-model -- --ignored` (set `RABISCO_MODEL_DIR` as above) |
| Accuracy | memory recall on Sketchy, colour and text in five languages | [Benchmark commands](docs/benchmarks.md#reproduce) |
| Accessibility | every visible control has a screen-reader name | `build-aux/a11y-check.py` (app running) |

*Table 1. Tests. Source: Yogi Nam (2026).*

CI runs the first four groups on pushes to `main` and pull requests. It
checks both full and packed token tables, runs Clippy and checks the core
for `wasm32` and Android. When the manifest or a dependency changes, it also
builds the Flatpak for ARM and searches with it. Tune descriptors, weights
and models on the validation split. Publish only test results.

## Commits and releases

Use [Conventional Commits](https://www.conventionalcommits.org) such as
`feat(core): …`, `fix(gnome): …` or `docs: …`. The scopes are `core`, `model`,
`library`, `cli`, `gnome`, `nautilus`, `ml`, `ci` and `build`.

Pushing a `v*` tag builds the Flatpak first.
The release includes notes from git-cliff, the bundle and its SHA-256 checksum.
With a finished flatpak-builder directory, run the following checks locally.

```sh
build-aux/check-search.sh BUILD_DIRECTORY
build-aux/bundle.sh BUILD_DIRECTORY target/release-bundle
```

The first command checks the CLI and Activities against a temporary gallery
on a private D-Bus session. The second builds a standalone download including
the translations that a repository normally distributes in a Locale extension.

## Translations

Rabisco is in English and Brazilian Portuguese. Translations come from native
speakers only, because Flathub does not accept machine-translated ones.

1. Add the language to `po/LINGUAS` and run `meson compile -C build rabisco-update-po`.
2. Translate `po/<language>.po` in Poedit or a text editor, with the names
   GNOME's own translation uses for Files, Activities and Preferences.
3. Check it with `msgfmt --check -o /dev/null po/<language>.po`, add your name
   to `translator-credits` and open a pull request.

## Diagrams and charts

Open the editable SVGs in [docs/diagrams](docs/diagrams) with draw.io.
Keep the embedded diagram and use plain text labels so readers that lack
HTML support still display them. Update diagrams in the same commit as
any structural change. Run `python3 build-aux/charts.py` after editing a
table used by the [charts](docs/charts).
