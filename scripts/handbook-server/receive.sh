#!/usr/bin/env bash
# In the handbook's container: /usr/local/bin/receive-handbook <version>.
# Unpacks a tar.gz from stdin next to the pages that are online, then switches.
set -euo pipefail
umask 022
version=${1:-}
[[ $version =~ ^[0-9a-z]+$ ]] || { echo "receive-handbook: no version: '$version'" >&2; exit 1; }
cd "${ROOT:-/srv/handbook}"
mkdir -p releases
# Also what an earlier run left that was killed.
rm -rf releases/.new.*
new=releases/.new.$$
trap 'rm -rf "$new" current.new' EXIT
mkdir "$new"
tar -xzf - -C "$new" --no-same-owner --no-same-permissions
if [ ! -f "$new/handbook/index.html" ] || [ "$(cat "$new/handbook/version.txt")" != "$version" ]; then
  echo "receive-handbook: this isn't the handbook in version $version" >&2
  exit 1
fi
release=releases/$(date -u +%Y%m%dT%H%M%S)-$version
mv -T "$new" "$release"
ln -sfn "$release" current.new
mv -T current.new current
# The newest three stay.
find releases -mindepth 1 -maxdepth 1 | sort -r | tail -n +4 | while read -r old; do rm -rf "$old"; done
