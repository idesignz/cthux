#!/usr/bin/env bash
# Builds rlyehd, cthux-holder and cthux-hook (and compiles the Swift helper
# cthux-brief, which needs Xcode 26) and copies them to
# src-tauri/binaries/<name>-<target triple>, where Tauri's externalBin wants
# them for the bundle (src-tauri/tauri.bundle.conf.json). The bundled app
# then finds them next to its own executable. Also writes the licences of what
# the bundle contains (licenses.mjs).
#   scripts/copy-sidecars.sh            # release build (for `npm run bundle`)
#   scripts/copy-sidecars.sh --debug    # debug build
set -euo pipefail
[ -f "$HOME/.cargo/env" ] && . "$HOME/.cargo/env"
cd "$(dirname "$0")/.."

profile=release
flag=--release
if [ "${1:-}" = "--debug" ]; then
  profile=debug
  flag=
fi

bins=(rlyehd cthux-holder cthux-hook)
triple=$(rustc -vV | sed -n 's/^host: //p')
args=()
for b in "${bins[@]}"; do args+=(-p "$b"); done
# shellcheck disable=SC2086
cargo build $flag "${args[@]}" --manifest-path ../Cargo.toml

target_dir=$(cargo metadata --format-version 1 --no-deps --manifest-path ../Cargo.toml |
  python3 -c 'import json,sys; print(json.load(sys.stdin)["target_directory"])')
mkdir -p src-tauri/binaries
for b in "${bins[@]}"; do
  cp "$target_dir/$profile/$b" "src-tauri/binaries/$b-$triple"
  echo "src-tauri/binaries/$b-$triple"
done
# cthux-brief talks to Apple's on-device model (macOS 26, Xcode 26 to build).
sdk=$(xcrun --sdk macosx --show-sdk-version 2>/dev/null || true)
if ! xcrun --find swiftc >/dev/null 2>&1 || ! [ "${sdk%%.*}" -ge 26 ] 2>/dev/null; then
  echo "Xcode 26 is needed to build cthux-brief" >&2
  exit 1
fi
# A compile error of its own shows swiftc's message.
xcrun swiftc -O -parse-as-library -target arm64-apple-macosx26.0 \
  ../helpers/cthux-brief/main.swift -o "src-tauri/binaries/cthux-brief-$triple"
echo "src-tauri/binaries/cthux-brief-$triple"
node scripts/licenses.mjs src-tauri/binaries/licenses.txt
