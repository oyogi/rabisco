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
(Flathub builds everything from source); later builds reuse the cache.

| Sandbox | Why |
|---------|-----|
| `xdg-pictures:ro` | the default indexed folder |
| `xdg-cache/thumbnails:ro` | reuses the desktop's thumbnails; indexing is several times faster |
| no network | the model ships inside the app |
| no GNOME Files extension inside | extensions load only from the system: the `rabisco-nautilus` RPM (or `meson setup -Dapp=false`) adds it, and lends other folders read-only through the document portal |

Submitting needs the owner's GitHub account and explicit consent:

1. Fork `flathub/flathub`, branch from `new-pr`.
2. Copy `io.github.oyogi.Rabisco.yml`, `onnxruntime.yml`, `onnxruntime-no-werror.patch`
   and `cargo-sources.json`; replace the `type: dir` source with `type: git`,
   `url: https://github.com/oyogi/rabisco.git`, `tag: vX.Y.Z`, `commit: <sha>`.
3. Open the pull request against `new-pr`. Later releases only bump tag and
   commit in the `flathub/io.github.oyogi.Rabisco` repository Flathub creates.

Flathub's quality checks: summary of at most 35 characters, English screenshots
of a window no larger than 1000 × 700 with its shadow, captions without a full
stop, a developer name, brand colours.
