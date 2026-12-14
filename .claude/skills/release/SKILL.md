---
name: release
description: Cut a Rabisco release: version bump, changelog from Conventional Commits, tag, RPMs. Use when publishing a version.
---

# Release

1. Bump the version in `Cargo.toml` (`workspace.package`), `meson.build` and
   `build-aux/rabisco.spec` (`Version`, plus a `%changelog` entry); run
   `cargo update --workspace`.
2. Add a `<release>` entry to `data/io.github.oyogi.Rabisco.metainfo.xml.in`
   (AppStream validation requires it).
3. `git cliff --unreleased --tag vX.Y.Z --prepend CHANGELOG.md`, review, and
   commit as `chore(release): X.Y.Z`.
4. `git tag vX.Y.Z && git push origin main vX.Y.Z`. The `Release` workflow
   creates the GitHub release from the same notes and attaches the Fedora
   RPMs (`rabisco`, `rabisco-model`).

The model ships from its own `model-<id>` release; see `model-bundle`.
