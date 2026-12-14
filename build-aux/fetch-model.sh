#!/bin/sh
# Downloads Rabisco's encoder bundle into DEST/siglip2-b32-256-w8 and verifies
# every file against pinned SHA-256 sums. Re-running only fetches what is
# missing or damaged.
#   build-aux/fetch-model.sh DEST
set -eu
id=siglip2-b32-256-w8
base=https://github.com/oyogi/rabisco/releases/download/model-$id
spec_sha256=0b6eb45351f90a658505067d1cec188c2f3817192c0ba0214529bddbd57122ef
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
