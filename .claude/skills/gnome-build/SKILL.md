---
name: gnome-build
description: Build, run and screenshot the GNOME app, the GNOME Files extension and the Shell search provider. Use for any change under crates/rabisco-gnome, nautilus/, data/ or po/.
---

# GNOME build

The host may lack GTK headers. The container has the full stack.

```sh
docker build -t rabisco-dev -f build-aux/Containerfile build-aux
docker run --rm -v "$PWD":/src -w /src -e CARGO_TARGET_DIR=/src/target/container rabisco-dev \
  sh -c 'cargo clippy -p rabisco-gnome -- -D warnings && meson setup /tmp/b && meson compile -C /tmp/b && meson test -C /tmp/b'
```

On a Fedora host (same libraries) run `target/container/release/rabisco`.
Without a system ONNX Runtime, set `ORT_DYLIB_PATH` to a `libonnxruntime.so`.
Build with `RABISCO_APP_ID=io.github.oyogi.Rabisco.Devel` to run beside an
installed copy without touching its settings. Unset `GTK_THEME`: it replaces
libadwaita's stylesheet and status pages, dialogs and icons render wrong.

**Screenshots** (README, AppStream): build with `--features screenshots`, run
with `RABISCO_DEMO_SKETCH=sketch.json` or `RABISCO_DEMO_EXAMPLE=picture.jpg`,
`RABISCO_DEMO_SCHEME=light|dark` and `RABISCO_SCREENSHOT=out.png`
(`RABISCO_DEMO_WELCOME=1` opens the tour), with `XDG_CACHE_HOME` and
`XDG_CONFIG_HOME` pointing at a demo gallery. Index that gallery with an
explicit folder argument: never publish personal pictures. Flathub wants GNOME's
defaults: Adwaita Sans 11, text at 100%, the blue accent and only a close button.
Capture at scale 2, then `build-aux/screenshot-frame.py in.png out.png` adds the
rounded corners and shadow of the published screenshots.

**Accessibility**: with the app running on a real display,
`build-aux/a11y-check.py` lists controls without a screen-reader name.

**Integration**: GNOME Shell reads search providers from the installed app
(the Flatpak, see `flathub`). The GNOME Files extension is `nautilus/rabisco.py`.
The app writes it to `~/.local/share/nautilus-python/extensions` (the switch in
Preferences → GNOME Files) with the labels in the UI language. Restart GNOME Files with
`nautilus -q`. The extension touches `<module>.loaded` when it loads, which the
app reads as "working". Test a folder outside `~/Pictures` against the Flatpak.

Strings inside `glib::clone!` are invisible to xgettext: hoist them, then run
`meson compile -C build rabisco-update-po`.
