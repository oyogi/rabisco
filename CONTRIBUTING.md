# Contributing

## Set up

Fedora has everything packaged; elsewhere, use the container.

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
notes come from the commits (git-cliff) and the RPMs are built in Fedora.

## Translations

Add the language to `po/LINGUAS`, then `meson compile -C build rabisco-update-po`.

## Diagrams

Open any `docs/diagrams/*.drawio.svg` in [diagrams.net](https://app.diagrams.net)
and save as `.drawio.svg`: the file stays both editable and viewable.
