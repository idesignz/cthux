#!/usr/bin/env bash
# Run by hand after changing a master. Makes every file in src-tauri/icons from the two masters in src-tauri/icon-src
# (icon-small.svg: 32 px and below, without the suckers). macOS only (iconutil).
set -euo pipefail
cd "$(dirname "$0")/.."
src=src-tauri/icon-src
out=src-tauri/icons
tauri=node_modules/.bin/tauri
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT

"$tauri" icon "$src/icon.svg" -o "$tmp/full" >/dev/null
"$tauri" icon "$src/icon-small.svg" -o "$tmp/small" >/dev/null
# Only the files the app has: the generator also makes iOS and Android ones.
for f in "$out"/*; do
  name=$(basename "$f")
  case "$name" in
    32x32.png | Square30x30Logo.png | icon.ico) from=small ;; # one master per file, so all of the .ico
    icon.icns) continue ;;
    *) from=full ;;
  esac
  cp "$tmp/$from/$name" "$f"
done

# The .icns has both: tauri takes one master, so it is put together here.
"$tauri" icon "$src/icon-small.svg" -o "$tmp/s" -p 16 -p 32 >/dev/null
"$tauri" icon "$src/icon.svg" -o "$tmp/l" -p 64 -p 128 -p 256 -p 512 -p 1024 >/dev/null
set=$tmp/icon.iconset
mkdir "$set"
png() { cp "$tmp/$1/$2x$2.png" "$set/icon_$3.png"; }
png s 16 16x16
png s 32 16x16@2x
png s 32 32x32
png l 64 32x32@2x
png l 128 128x128
png l 256 128x128@2x
png l 256 256x256
png l 512 256x256@2x
png l 512 512x512
png l 1024 512x512@2x
iconutil -c icns "$set" -o "$out/icon.icns"
