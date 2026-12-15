# Contributing

## Set up

Fedora has everything packaged; elsewhere, use the container. The app ships
only as a Flatpak (`build-aux/flatpak`).

```sh
docker build -t rabisco-dev -f build-aux/Containerfile build-aux
build-aux/fetch-model.sh ~/.local/share/rabisco/models
```

## Build and test

```sh
cargo test --workspace --exclude rabisco-gnome   # engine, anywhere
cargo clippy --workspace --all-targets           # zero warnings
meson setup build -Dprofile=debug && meson test -C build
```

Changing descriptors, weights or the model? Run the [benchmarks](docs/benchmarks.md)
on the validation split and include the table in the pull request.

## Commits and releases

[Conventional Commits](https://www.conventionalcommits.org): `feat(core): …`,
`fix(gnome): …`, `docs: …`. Scopes: `core`, `model`, `library`, `cli`, `gnome`,
`nautilus`, `ml`, `ci`, `build`. Pushing a `v*` tag publishes the release:
notes come from the commits (git-cliff) and a Flatpak bundle is attached.

## Translations

Each language is one file in `po/`. Only Brazilian Portuguese was written by a
native speaker; the others await one, so corrections are welcome:

1. Edit `po/<language>.po` in Poedit or any text editor. Use the names GNOME's
   own translation uses for Files, Activities and Preferences.
2. Check it: `msgfmt --check -o /dev/null po/<language>.po`.
3. Add your name to `translator-credits` and open a pull request.

A new language goes in `po/LINGUAS`; then run `meson compile -C build rabisco-update-po`.

## Diagrams

`docs/diagrams` follows the code: a change that alters the structure updates
its diagram in the same commit.
