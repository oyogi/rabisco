---
name: gnome-build
description: Build, run and screenshot the GNOME app, the GNOME Files extension and the Shell search provider. Use for any change under crates/rabisco-gnome, nautilus/, data/ or po/.
---

# GNOME build

The host may lack GTK headers; the container has the full stack.

```sh
docker build -t rabisco-dev -f build-aux/Containerfile build-aux
docker run --rm -v "$PWD":/src -w /src -e CARGO_TARGET_DIR=/src/target/container rabisco-dev \
  sh -c 'cargo clippy -p rabisco-gnome -- -D warnings && meson setup /tmp/b && meson compile -C /tmp/b && meson test -C /tmp/b'
```

On a Fedora host (same libraries) run `target/container/release/rabisco`.
Without a system ONNX Runtime, set `ORT_DYLIB_PATH` to a `libonnxruntime.so`.

**Screenshots** (README, AppStream): build with `--features screenshots`, run
with `RABISCO_DEMO_SKETCH=sketch.json RABISCO_DEMO_SCHEME=light|dark
RABISCO_SCREENSHOT=out.png`, and point `XDG_CACHE_HOME` and `XDG_CONFIG_HOME`
at a demo gallery. Never publish personal pictures.

**Integration** needs a system install (`sudo meson install -C build`): GNOME
Files loads extensions from its system directory and GNOME Shell reads search
providers from system data dirs. Restart GNOME Files with `nautilus -q`.

Strings inside `glib::clone!` are invisible to xgettext: hoist them, then run
`meson compile -C build rabisco-update-po`.
