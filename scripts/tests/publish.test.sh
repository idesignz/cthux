#!/usr/bin/env bash
# publish-handbook.sh and the container's receive.sh, with the real pages, in a
# temporary repository. ssh and curl are stand-ins: no network, no server.
set -Eeuo pipefail
trap 'echo "FAIL line $LINENO: $BASH_COMMAND" >&2' ERR
repo=$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd -P)
tmp=$(mktemp -d /private/tmp/cxp.XXXXXX)
trap 'rm -rf "$tmp"' EXIT

while read -r v; do unset "$v"; done < <(env | sed -n 's/^\(GIT_[A-Z_]*\)=.*/\1/p')
export HOME=$tmp/home GIT_CONFIG_GLOBAL=$tmp/gitconfig GIT_CONFIG_NOSYSTEM=1 PATH="$tmp/bin:$PATH"
export REPO=$repo TMP=$tmp ROOT=$tmp/srv CTHUX_PUBLISH_ENV=$tmp/publish.env
mkdir -p "$HOME" "$tmp/bin" "$ROOT"
git config --file "$GIT_CONFIG_GLOBAL" user.name Test
git config --file "$GIT_CONFIG_GLOBAL" user.email test@example.com
git config --file "$GIT_CONFIG_GLOBAL" init.defaultBranch main

pass() { echo "ok   $1"; }
fail() {
  echo "FAIL $1" >&2
  sed 's/^/     /' "$tmp/out" >&2
  exit 1
}
ok() {
  "${@:2}" >"$tmp/out" 2>&1 || fail "$1"
  pass "$1"
}
# refused <what> <text in the message> <command…>
refused() {
  if "${@:3}" >"$tmp/out" 2>&1; then fail "$1: it went through"; fi
  grep -qF -- "$2" "$tmp/out" || fail "$1: no '$2' in the message"
  pass "$1"
}
stand_in() {
  { echo '#!/usr/bin/env bash'; cat; } >"$tmp/bin/$1"
  chmod +x "$tmp/bin/$1"
}
# What the container does, here. `$TMP/cut` breaks the connection on the way.
stand_in ssh <<'END'
echo "$*" >>"$TMP/ssh.log"
version=${*: -1}; version=${version##* }
if [ -e "$TMP/cut" ]; then head -c 5000; else cat; fi | "$REPO/scripts/handbook-server/receive.sh" "$version"
END
stand_in curl <<'END'
case " $* " in *" -fsSI "*) cat "$TMP/headers"; exit ;; esac
if [ -e "$TMP/stale" ]; then echo old; else cat "$ROOT/current/handbook/version.txt"; fi
END
# The packages that are installed already. The real one fails below a symlink,
# as macOS's folder for temporary files is.
stand_in npm <<'END'
[ "$1 $3" = "--prefix ci" ] && [ "$(cd "$2" && pwd -P)" = "$2" ] || { echo "npm: $2 is behind a symlink" >&2; exit 1; }
ln -s "$REPO/e2e/node_modules" "$2/node_modules"
END
stand_in sleep <<<'exit 0'
# macOS calls Linux's `mv -T` `mv -h`.
stand_in mv <<'END'
[ "$1" != -T ] || { shift; set -- -h "$@"; }
exec /bin/mv "$@"
END
# Every call a second later.
stand_in date <<'END'
n=$(($(cat "$TMP/clock" 2>/dev/null || echo 0) + 1)); echo "$n" >"$TMP/clock"
printf '20260101T%06d\n' "$n"
END

# As the server sends it, with the Caddyfile's policy.
policy=$(sed -n 's/.*Content-Security-Policy "\(.*\)"/\1/p' "$repo/scripts/handbook-server/Caddyfile")
headers() { printf 'HTTP/2 200 \r\ncontent-type: text/html\r\ncontent-security-policy: %s\r\nserver: Caddy\r\n\r\n' "$1" >"$tmp/headers"; }
headers "$policy"

git init -q --bare "$tmp/origin.git"
git init -q "$tmp/work"
cd "$tmp/work"
git remote add origin "$tmp/origin.git"
mkdir -p docs e2e app/src-tauri scripts
cp -R "$repo/docs/handbook" docs/
cp -R "$repo/e2e/site" "$repo/e2e/package.json" "$repo/e2e/package-lock.json" e2e/
rm -rf e2e/site/out
cp -R "$repo/app/src-tauri/icon-src" app/src-tauri/
cp "$repo/scripts/publish-handbook.sh" scripts/
commit() { git add -A && git commit -q -m "$1"; }
commit first
git push -q origin main
first=$(git rev-parse HEAD)
releases() { find "$ROOT/releases" -mindepth 1 -maxdepth 1 | wc -l | tr -d ' '; }
is_live() { [ "$(cat "$ROOT/current/handbook/version.txt")" = "$1" ]; }
publish() { scripts/publish-handbook.sh; }

refused "without settings it names the file" "$CTHUX_PUBLISH_ENV" publish
for name in HANDBOOK_SSH HANDBOOK_CONTAINER HANDBOOK_URL HANDBOOK_CONTACT; do grep -q "$name" "$tmp/out" || fail "it doesn't name $name"; done
printf 'HANDBOOK_SSH=server\nHANDBOOK_CONTAINER=7\n' >"$CTHUX_PUBLISH_ENV"
refused "a missing setting" HANDBOOK_URL publish
printf 'HANDBOOK_SSH=server\nHANDBOOK_CONTAINER="7; reboot"\nHANDBOOK_URL=https://example.com/handbook/\n' >"$CTHUX_PUBLISH_ENV"
refused "a container that is no number" HANDBOOK_CONTAINER publish
printf 'HANDBOOK_SSH=server\nHANDBOOK_CONTAINER=7\nHANDBOOK_URL=https://example.com/handbook/\n' >"$CTHUX_PUBLISH_ENV"
refused "nobody to contact" HANDBOOK_CONTACT publish
echo 'HANDBOOK_CONTACT="Ada Example <ada@example.com>"' >>"$CTHUX_PUBLISH_ENV"

stats=https://stats.cthux.app
headers "default-src 'none'; img-src 'self'; style-src 'self'"
refused "a server that doesn't allow counting yet" "script-src $stats" publish
grep -q "script-src 'self'" "$tmp/out" && grep -q "connect-src $stats" "$tmp/out" && grep -q "img-src $stats" "$tmp/out" && grep -q Caddyfile "$tmp/out" || fail "it doesn't say what is missing"
headers "${policy/connect-src $stats/connect-src $stats.example.com}"
refused "one directive names another host" "connect-src $stats" publish
if grep -q "script-src\|img-src" "$tmp/out"; then fail "it names what is allowed"; fi
headers "default-src $stats 'self'"
refused "the host stands in another directive" "script-src $stats" publish
rm "$tmp/headers"
refused "the server doesn't answer" "can't read" publish
headers "$policy"
[ ! -e "$tmp/ssh.log" ] || fail "it called the server too early"

echo "Only local." >>docs/handbook/01-first-session.md
commit local
echo "Not even committed." >>docs/handbook/01-first-session.md
ok "it publishes" publish
ok "what is on origin/main" is_live "$first"
if grep -rqE "Only local|Not even" "$ROOT/current/"; then fail "local changes are online"; fi
grep -q "pct exec 7 -- " "$tmp/ssh.log" || fail "not into container 7"
[ -f "$ROOT/current/handbook/first-session/index.html" ] || fail "no chapter"
grep -q "releases/latest/download/cthux.dmg" "$ROOT/current/index.html" && [ -f "$ROOT/current/home.css" ] || fail "no start page"
grep -q "Ada Example" "$ROOT/current/handbook/privacy/index.html" || fail "no contact on the privacy page"
grep -q 'src="count.js"' "$ROOT/current/handbook/index.html" || fail "the pages don't count"
[ -z "$(find "$ROOT/current/" -name '._*')" ] || fail "files that only macOS knows"
[ -z "$(find "$ROOT/current/" ! -perm -o+r)" ] || fail "the web server can't read all files"
git checkout -q -- . && git reset -q --hard "$first"

echo "[gone](99-gone.md)" >>docs/handbook/01-first-session.md
commit broken
git push -q origin main
: >"$tmp/ssh.log"
refused "a broken link stops it" 99-gone.md publish
[ ! -s "$tmp/ssh.log" ] || fail "it called the server although the build failed"
git revert --no-edit HEAD >/dev/null
git push -q origin main

touch "$tmp/cut"
refused "half an upload" "upload" publish
ok "the old pages stay" is_live "$first"
[ "$(releases)" = 1 ] && [ -z "$(find "$ROOT/releases" -name '.*' -mindepth 1)" ] || fail "something is left of it"
rm "$tmp/cut"
second=$(git rev-parse HEAD)
ok "the next one works" publish
ok "and is live" is_live "$second"

# Merged on GitHub: this clone hasn't heard of it.
git clone -q "$tmp/origin.git" "$tmp/other"
git -C "$tmp/other" commit -q --allow-empty -m merged
git -C "$tmp/other" push -q origin main
third=$(git -C "$tmp/other" rev-parse HEAD)
# Whatever the publisher's umask is, the web server can read the pages.
ok "what was merged elsewhere" bash -c 'umask 077; scripts/publish-handbook.sh'
ok "goes live" is_live "$third"
[ -z "$(find "$ROOT/current/" ! -perm -o+r)" ] || fail "with umask 077 the web server can't read all files"

touch "$tmp/stale"
refused "the site shows something else" "doesn't show" publish
rm "$tmp/stale"
ok "publishing the same again" publish
[ "$(releases)" = 3 ] || fail "$(releases) releases are kept, not 3"
ok "the last one is live" is_live "$third"
[ "$(readlink "$ROOT/current")" = "releases/$(ls "$ROOT/releases" | tail -1)" ] || fail "current isn't the newest"

refused "an archive of another version" "version" sh -c 'tar -C "$ROOT/current" -czf - handbook | "$REPO/scripts/handbook-server/receive.sh" 0000000'
refused "a version that is a path" "version" "$repo/scripts/handbook-server/receive.sh" ../../x
echo "All publishing tests passed."
