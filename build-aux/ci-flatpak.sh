#!/bin/sh
# The runner image already contains the GNOME SDK. Updating it in place
# across container layers can fail with EXDEV. Install only missing refs.
set -eu
for ref in org.gnome.Sdk//51 org.gnome.Platform//51 org.freedesktop.Sdk.Extension.rust-stable//26.08; do
  flatpak info "$ref" >/dev/null 2>&1 || flatpak install --noninteractive -y flathub "$ref"
done
mkdir -p target
exec flatpak-builder --disable-rofiles-fuse --state-dir=target/flatpak-state \
  --default-branch=master "$@" target/flatpak-app build-aux/flatpak/io.github.oyogi.Rabisco.yml
