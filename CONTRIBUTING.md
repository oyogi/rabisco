# Contributing

## Set up

Fedora has everything packaged. Elsewhere, use the container. The app ships
only as a Flatpak (`build-aux/flatpak`).

```sh
docker build -t rabisco-dev -f build-aux/Containerfile build-aux
build-aux/fetch-model.sh ~/.local/share/rabisco/models
```

## Build and test

| Tests | What they check | Run |
|-------|-----------------|-----|
| Engine | descriptors, index format, ranking, tokenizer, SIMD kernels, decoding, the command line and MCP | `cargo test --workspace --exclude rabisco-gnome` |
| Python | ruff lint and format, type annotations included | `uvx ruff check ml build-aux nautilus && uvx ruff format --check ml build-aux nautilus` |
| Desktop data | `.desktop`, AppStream and GSettings files | `meson setup build -Dprofile=debug && meson test -C build` |
| Model | Rust encoders match PyTorch, and ONNX Runtime loads | `cargo test -p rabisco-model -- --ignored` (needs the model) |
| Accuracy | memory recall on Sketchy, text in five languages | `cargo run --release -p rabisco-cli -- bench --split val` |
| Accessibility | every visible control has a screen-reader name | `build-aux/a11y-check.py` (app running) |

*Table 1. Tests. Source: Yogi Nam (2026).*

CI runs the first four on every push, with `cargo clippy --workspace --all-targets`
(zero warnings) and builds of the core for `wasm32` and Android. Changing descriptors, weights or the model? Run the
[benchmarks](docs/benchmarks.md) on the validation split and include the table
in the pull request.

## Commits and releases

[Conventional Commits](https://www.conventionalcommits.org): `feat(core): …`,
`fix(gnome): …`, `docs: …`. Scopes: `core`, `model`, `library`, `cli`, `gnome`,
`nautilus`, `ml`, `ci`, `build`. Pushing a `v*` tag publishes the release:
notes come from the commits (git-cliff) and a Flatpak bundle is attached.

## Translations

Rabisco is in English and Brazilian Portuguese. Translations come from native
speakers only, because Flathub does not accept machine-translated ones.

1. Add the language to `po/LINGUAS` and run `meson compile -C build rabisco-update-po`.
2. Translate `po/<language>.po` in Poedit or a text editor, with the names
   GNOME's own translation uses for Files, Activities and Preferences.
3. Check it with `msgfmt --check -o /dev/null po/<language>.po`, add your name
   to `translator-credits` and open a pull request.

## Diagrams and charts

`docs/diagrams` follows the code: a change that alters the structure updates
its diagram in the same commit. The charts in `docs/charts` follow the tables:
run `build-aux/charts.py` after changing one.
