---
name: release
description: Cut a Rabisco release: version bump, changelog from Conventional Commits, tag, Flatpak bundle. Use when publishing a version.
---

# Release

1. Bump the version in `Cargo.toml` (`workspace.package` and the internal
   crates) and `meson.build`, then run `cargo update --workspace`.
2. Add a `<release>` entry to `data/io.github.oyogi.Rabisco.metainfo.xml.in`
   (AppStream validation requires it), run `meson compile -C build rabisco-update-po`
   and translate the new note in every `po/*.po`.
3. `uvx git-cliff --unreleased --tag vX.Y.Z --prepend CHANGELOG.md`, review, and
   commit as `chore(release): X.Y.Z`.
4. Push `main`, wait for CI, then `git tag -a vX.Y.Z && git push origin vX.Y.Z`.
   The `Release` workflow creates the GitHub release from the same notes and
   attaches `rabisco.flatpak`, built from `build-aux/flatpak` (the first run
   compiles ONNX Runtime, later runs reuse the cache).
5. Flathub: the owner bumps `tag` and `commit` in `flathub/io.github.oyogi.Rabisco`
   by hand, because Flathub accepts no AI-assisted manifest changes (see `flathub`).

The model ships from its own `model-<id>` release (see `model-bundle`).
