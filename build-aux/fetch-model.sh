#!/bin/sh
# downloads rabisco's encoder bundle into dest/siglip2-b32-256-w8-t6 and verifies
# every file against pinned sha-256 sums. re-running only fetches what is
# missing or damaged.
#   build-aux/fetch-model.sh dest
set -eu
id=siglip2-b32-256-w8-t6
base=https://github.com/oyogi/rabisco/releases/download/model-$id
spec_sha256=2894e4ca58573615e7210b3413fd4d382e56b800724cc37ace898029c4d3d1e4
dest=${1:?usage: fetch-model.sh DEST}/$id
mkdir -p "$dest"

fetch() { curl -fL --retry 3 --progress-bar -o "$dest/$1.part" "$base/$1" && mv "$dest/$1.part" "$dest/$1"; }
valid() { [ -f "$dest/$1" ] && echo "$2  $dest/$1" | sha256sum -c --quiet - >/dev/null 2>&1; }

valid model.json "$spec_sha256" || fetch model.json
valid model.json "$spec_sha256" || { echo "model.json: checksum mismatch" >&2; exit 1; }
for file in image.onnx text.onnx tokens.bin tokenizer.bin NOTICE; do
  sum=$(sed -n "s/.*\"$file\": \"\([0-9a-f]*\)\".*/\1/p" "$dest/model.json")
  valid "$file" "$sum" || fetch "$file"
  valid "$file" "$sum" || { echo "$file: checksum mismatch" >&2; exit 1; }
done
echo "$dest"
