#!/bin/sh
# Exercise the packaged search provider without touching the desktop session.
set -eu
build=${1:?usage: check-search.sh BUILD_DIRECTORY}
root=$(CDPATH='' cd "$(dirname "$0")/.." && pwd)
flatpak build --runtime --readonly --unshare=network --build-dir=/tmp \
  --nofilesystem=home --nofilesystem=xdg-pictures --nofilesystem=xdg-cache/thumbnails \
  --nofilesystem=xdg-data/nautilus-python/extensions \
  --filesystem="$root/crates/rabisco-model/tests/data:ro" \
  "$build" dbus-run-session -- sh -eu -s "$root/crates/rabisco-model/tests/data/reference-doodle.png" <<'EOF'
export XDG_DATA_DIRS=/app/share:/usr/share XDG_CONFIG_HOME=/tmp/config XDG_CACHE_HOME=/tmp/cache
export HOST_XDG_CACHE_HOME="$XDG_CACHE_HOME"
export HOST_XDG_DATA_HOME=/tmp/host XDG_DATA_HOME=/tmp/data GSETTINGS_BACKEND=memory
export GDK_BACKEND=broadway BROADWAY_DISPLAY=:9 GSK_RENDERER=cairo GTK_A11Y=none
export XDG_RUNTIME_DIR=/tmp/runtime
mkdir -m 700 "$XDG_RUNTIME_DIR"
app=io.github.oyogi.Rabisco
mkdir -p "$XDG_CONFIG_HOME" Pictures Pictures-extra Other
printf 'XDG_PICTURES_DIR="/tmp/Pictures"\n' > "$XDG_CONFIG_HOME/user-dirs.dirs"
cp "$1" Pictures/visible.png
# An icon for the previous photo at this URI must not be shown by Shell.
visible=file:///tmp/Pictures/visible.png
thumbdir="$XDG_CACHE_HOME/thumbnails/large"
mkdir -p "$thumbdir"
thumb="$thumbdir/$(printf %s "$visible" | md5sum | cut -d ' ' -f 1).png"
cp "$1" "$thumb"
touch -t 200001010000 "$thumb"
cp "$1" Pictures-extra/sibling.png
cp "$1" Other/private.png
/app/bin/rabisco index Pictures Pictures-extra Other
/app/bin/rabisco index Pictures
all=$(/app/bin/rabisco search --text test --json)
echo "$all" | grep -Fq sibling.png
echo "$all" | grep -Fq private.png

gtk4-broadwayd -a 127.0.0.1 :9 &
display=$!
trap 'kill "$display" 2>/dev/null || true' EXIT
for attempt in 1 2 3 4 5 6 7 8 9 10; do
  test -S "$XDG_RUNTIME_DIR/broadway10.socket" && break
  sleep 0.1
done
/app/bin/rabisco --gapplication-service &
gdbus wait --session --timeout 10 "$app"
query() {
  gdbus call --session --dest "$app" --object-path /io/github/oyogi/Rabisco/SearchProvider \
    --method "org.gnome.Shell.SearchProvider2.$1" "$2"
}
punctuation=$(query GetInitialResultSet "['!!!']")
if echo "$punctuation" | grep -Fq 'file://'; then
  echo "Punctuation returned photos: $punctuation" >&2
  exit 1
fi
ids=$(query GetInitialResultSet "['test']")
test "$ids" = "(['$visible'],)" || { echo "Unexpected results: $ids" >&2; exit 1; }
metas=$(query GetResultMetas "['$visible','file:///tmp/Other/private.png','file:///tmp/Pictures/unknown.png']")
echo "$metas" | grep -Fq visible.png
if echo "$metas" | grep -Fq -e private.png -e unknown.png -e "$thumb"; then
  echo "Unexpected metadata: $metas" >&2
  exit 1
fi
mv Pictures/visible.png Pictures/new.png
metas=$(query GetResultMetas "['$visible']")
ids=$(query GetInitialResultSet "['test']")
if echo "$metas $ids" | grep -Fq visible.png; then exit 1; fi
/app/bin/rabisco index Pictures
new=file:///tmp/Pictures/new.png
metas=$(query GetResultMetas "['$visible','$new']")
echo "$metas" | grep -Fq new.png
if echo "$metas" | grep -Fq visible.png; then exit 1; fi
ids=$(query GetInitialResultSet "['test']")
test "$ids" = "(['$new'],)" || { echo "Stale results: $ids" >&2; exit 1; }
# A different file at the same URI must not inherit a match or its metadata.
printf 'replaced' > Pictures/new.png
metas=$(query GetResultMetas "['$new']")
ids=$(query GetInitialResultSet "['test']")
if echo "$metas $ids" | grep -Fq new.png; then exit 1; fi
gapplication action "$app" quit
EOF
