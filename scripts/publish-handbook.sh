#!/usr/bin/env bash
# Publishes the start page and the handbook as they are on origin/main, whatever is checked out here.
# Where to is in ~/.config/cthux/publish.env, as this repository names no server.
set -euo pipefail
die() {
  echo "publish-handbook.sh: $*" >&2
  exit 1
}
cd "$(dirname "$0")/.."

settings=${CTHUX_PUBLISH_ENV:-$HOME/.config/cthux/publish.env}
HANDBOOK_SSH='' HANDBOOK_CONTAINER='' HANDBOOK_URL='' HANDBOOK_CONTACT=''
# shellcheck source=/dev/null
[ ! -f "$settings" ] || . "$settings"
if [ -z "$HANDBOOK_SSH" ] || [ -z "$HANDBOOK_URL" ] || [ -z "$HANDBOOK_CONTACT" ] || ! [[ $HANDBOOK_CONTAINER =~ ^[0-9]+$ ]]; then
  die "$settings has to say:
  HANDBOOK_SSH=        the Proxmox host, as ssh knows it
  HANDBOOK_CONTAINER=  the number of the handbook's container
  HANDBOOK_URL=        the handbook's address, https://…/handbook/
  HANDBOOK_CONTACT=    who the privacy page names, in quotes: \"Name <address>\""
fi

# The pages count their visits, and the server has to allow it first.
headers=$(curl -fsSI --max-time 10 "$HANDBOOK_URL") || die "can't read the headers of $HANDBOOK_URL"
policy=$(tr -d '\r' <<<"$headers" | awk 'tolower($1) == "content-security-policy:" { sub(/^[^:]*: */, ""); print }')
missing=
# needs <directive> <source>
needs() {
  awk -v RS=';' -v directive="$1" -v source="$2" '
    $1 == directive { for (i = 2; i <= NF; i++) if ($i == source) found = 1; exit }
    END { exit !found }' <<<"$policy" || missing+="
  $1 $2"
}
needs script-src "'self'"
needs script-src https://stats.cthux.app
needs connect-src https://stats.cthux.app
needs img-src https://stats.cthux.app
[ -z "$missing" ] || die "nothing is published, as the Content-Security-Policy of $HANDBOOK_URL doesn't allow:$missing
Put scripts/handbook-server/Caddyfile into the container first."

# The web server has to be able to read the pages.
umask 022
# npm fails below a symlink, as macOS's temporary folder is.
work=$(cd "$(mktemp -d)" && pwd -P)
trap 'rm -rf "$work"' EXIT
git fetch -q origin
version=$(git rev-parse 'refs/remotes/origin/main^{commit}')
echo "Building ${version:0:7} of origin/main …"
mkdir "$work/repo"
git archive "$version" docs/handbook e2e app/src-tauri/icon-src | tar -xf - -C "$work/repo"
npm --prefix "$work/repo/e2e" ci --omit=dev --ignore-scripts --no-audit --no-fund --loglevel=error
node "$work/repo/e2e/site/main.ts" "$work/repo" "$work/site" "$version" "$HANDBOOK_CONTACT" >/dev/null
COPYFILE_DISABLE=1 tar --no-xattrs -C "$work/site" -czf "$work/site.tgz" index.html home.css handbook

echo "Uploading …"
ssh -o BatchMode=yes "$HANDBOOK_SSH" "pct exec $HANDBOOK_CONTAINER -- /usr/local/bin/receive-handbook $version" <"$work/site.tgz" ||
  die "the upload failed"

for _ in 1 2 3; do
  live=$(curl -fsS --max-time 10 "${HANDBOOK_URL%/}/version.txt") || live=
  if [ "$live" = "$version" ]; then
    echo "$HANDBOOK_URL shows ${version:0:7}."
    exit
  fi
  sleep 2
done
die "the new pages are in place, but $HANDBOOK_URL doesn't show them (it says '${live:0:60}')"
