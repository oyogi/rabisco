---
name: flathub
description: Build, lint and run Rabisco as a Flatpak, and submit or update it on Flathub (what GNOME Software installs from). Use for changes to build-aux/flatpak, sandbox permissions, AppStream metadata, or after a release.
---

# Flathub

Tools, in the user installation:
`flatpak install --user flathub org.flatpak.Builder org.gnome.Sdk//51 org.freedesktop.Sdk.Extension.rust-stable//26.08`.

```sh
build-aux/flatpak/cargo-sources.py Cargo.lock > build-aux/flatpak/cargo-sources.json  # after any Cargo.lock change
flatpak run --command=flatpak-builder-lint org.flatpak.Builder manifest build-aux/flatpak/io.github.oyogi.Rabisco.yml
flatpak run org.flatpak.Builder --user --install --force-clean \
  --state-dir ~/.cache/rabisco-dev/flatpak/state ~/.cache/rabisco-dev/flatpak/build \
  build-aux/flatpak/io.github.oyogi.Rabisco.yml
flatpak run io.github.oyogi.Rabisco
```

The first build compiles ONNX Runtime and its twelve dependencies from source
(Flathub builds everything from source). Later builds reuse the cache.

| Sandbox | Why |
|---------|-----|
| `xdg-pictures:ro` | the default indexed folder |
| `xdg-cache/thumbnails:ro` | reuses the desktop's thumbnails, so PNG and AVIF photos take a third to half less time to index |
| no network | the model ships inside the app |
| `xdg-data/nautilus-python/extensions:create` | the app writes its GNOME Files extension there when the user turns it on (Preferences or the tour), and nothing else in the data folder |

## Submitting

Flathub's rules decide what an agent may do here
([requirements](https://docs.flathub.org/docs/for-app-authors/requirements),
[submission](https://docs.flathub.org/docs/for-app-authors/submission)):

| Rule | Consequence |
|------|-------------|
| AI tools must not open, automate or write the submission pull request, its commit messages, description or replies | Never do it, even when asked. Explain the rule. The owner submits by hand. |
| Manifests must not contain AI-generated or AI-assisted content | The owner writes the Flathub manifest. `build-aux/flatpak` is for local builds and release bundles. |
| AI-generated code and documentation must be disclosed, with the parts and extent | Tell the owner what was generated. The disclosure is theirs to write. |
| No machine translations | Only languages written or reviewed by native speakers ship (`po/LINGUAS`). |
| A meaningful development history and tagged releases | A days-old repository is usually refused, so keep releasing first. |
| Static permissions at a minimum, portals where they exist | Justify each `finish-args` entry in the pull request (table above). |

Before a submission, check: `flatpak run --command=flathub-build org.flatpak.Builder --install <manifest>`,
then `flatpak run --command=flatpak-builder-lint org.flatpak.Builder manifest <manifest>` and `… repo repo`.
A plain `flatpak-builder` build fails the `builddir` and `repo` lints on screenshot
mirroring: `flathub-build` adds `--mirror-screenshots-url=https://dl.flathub.org/media`
and `--compose-url-policy=full`, as Flathub does.
Later releases only bump `tag` and `commit` in `flathub/io.github.oyogi.Rabisco`.

Flathub's quality checks: summary of at most 35 characters, English screenshots
of a window no larger than 1000 × 700 with its shadow, captions without a full
stop, a developer name, brand colours.
