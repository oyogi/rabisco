---
name: release
description: Cut a Rabisco release with release-please, RPMs and assets. Use when publishing a version.
---

# Release

1. Add a `<release>` entry to `data/io.github.oyogi.Rabisco.metainfo.xml.in`
   in the release-please pull request, then merge it: versions (Cargo, Meson,
   spec) and `CHANGELOG.md` come from the Conventional Commits.
2. The `release` workflow builds the RPMs in Fedora and attaches them to the
   GitHub release. Check that both `rabisco` and `rabisco-model` are there.

The model ships from its own `model-<id>` release; see `model-bundle`.
