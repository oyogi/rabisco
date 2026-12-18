#!/bin/sh
# Export a standalone download from the completed flatpak-builder directory.
# The regular repo splits out .Locale, which a single-file install cannot fetch.
set -eu
build=${1:?usage: bundle.sh BUILD_DIRECTORY [OUTPUT_DIRECTORY]}
out=${2:-.}
app_id=io.github.oyogi.Rabisco
mkdir -p "$out"
for lang in $(cat "$(dirname "$0")/../po/LINGUAS"); do
  test -s "$build/files/share/locale/$lang/LC_MESSAGES/rabisco.mo" || {
    echo "Missing translation for $lang" >&2
    exit 1
  }
done
flatpak build-export --exclude='/lib/debug/*' --exclude='/share/app-info/media/*' \
  "$out/bundle-repo" "$build" master
flatpak build-bundle --runtime-repo=https://flathub.org/repo/flathub.flatpakrepo \
  "$out/bundle-repo" "$out/rabisco.flatpak" "$app_id" master
