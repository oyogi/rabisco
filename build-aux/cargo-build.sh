#!/bin/sh
# called by meson: cargo-build.sh <source> <target-dir> <output-dir> <profile>
set -eu
source=$1 target=$2 output=$3 profile=$4
export CARGO_TARGET_DIR="$target"
if [ "$profile" = release ]; then
  cargo build --locked --release --manifest-path "$source/Cargo.toml" -p rabisco-gnome -p rabisco-cli
  dir=release
else
  cargo build --locked --manifest-path "$source/Cargo.toml" -p rabisco-gnome -p rabisco-cli
  dir=debug
fi
cp "$target/$dir/rabisco" "$target/$dir/rabisco-cli" "$output/"
