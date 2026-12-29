#!/usr/bin/env bash
# release.sh in a temporary repository. Everything that would reach GitHub,
# Apple or the keychain is a stand-in, and so are the check and the build.
set -Eeuo pipefail
trap 'echo "FAIL line $LINENO: $BASH_COMMAND" >&2' ERR
repo=$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd -P)
tmp=$(mktemp -d /private/tmp/cxr.XXXXXX)
server=''
stop_server() {
  [ -z "$server" ] || { kill "$server" 2>/dev/null; wait "$server" 2>/dev/null || true; }
  server=''
}
trap 'stop_server; rm -rf "$tmp"' EXIT

while read -r v; do unset "$v"; done < <(env | sed -n 's/^\(GIT_[A-Z_]*\)=.*/\1/p')
unset CTHUX_SIGN_IDENTITY CTHUX_RELEASE_LOCKED TAURI_SIGNING_PRIVATE_KEY TAURI_SIGNING_PRIVATE_KEY_PATH TAURI_SIGNING_PRIVATE_KEY_PASSWORD
export HOME=$tmp/home GIT_CONFIG_GLOBAL=$tmp/gitconfig GIT_CONFIG_NOSYSTEM=1 PATH="$tmp/bin:$PATH"
export TMP=$tmp TMPDIR=$tmp/tmpdir CTHUX_RELEASE_DIR=$tmp/out.d CTHUX_RELEASE_ENV=$tmp/release.env
mkdir -p "$HOME" "$tmp/bin" "$tmp/releases" "$TMPDIR"
git config --file "$GIT_CONFIG_GLOBAL" user.name Test
git config --file "$GIT_CONFIG_GLOBAL" user.email test@example.com
git config --file "$GIT_CONFIG_GLOBAL" init.defaultBranch main
git config --file "$GIT_CONFIG_GLOBAL" advice.detachedHead false

pass() { echo "ok   $1"; }
fail() {
  echo "FAIL $1" >&2
  sed 's/^/     /' "$tmp/out" >&2
  exit 1
}
# Both forget the calls of the command before.
ok() {
  : >"$tmp/calls"
  "${@:2}" >"$tmp/out" 2>&1 || fail "$1"
  pass "$1"
}
# refused <what> <text in the message> <command…>
refused() {
  : >"$tmp/calls"
  if "${@:3}" >"$tmp/out" 2>&1; then fail "$1: it went through"; fi
  grep -qF -- "$2" "$tmp/out" || fail "$1: no '$2' in the message"
  pass "$1"
}
# Notes its call, and fails if $TMP/break has the start of it.
stand_in() {
  mkdir -p "$(dirname "$1")"
  {
    cat <<'END'
#!/usr/bin/env bash
set -euo pipefail
call="$(basename "$0") $*"
echo "$call" >>"$TMP/calls"
[ -z "${TAURI_SIGNING_PRIVATE_KEY_PASSWORD+set}" ] || [[ $call == "tauri signer sign"* ]] || echo "$call" >>"$TMP/leaks"
if [ -s "$TMP/break" ] && [[ $call == "$(cat "$TMP/break")"* ]]; then echo "made to fail: $call" >&2; exit 1; fi
END
    cat
  } >"$1"
  chmod +x "$1"
}
called() { grep -qF -- "$1" "$tmp/calls"; }

# A release is a folder: draft (true or false), commit, notes, title, the three files.
stand_in "$tmp/bin/gh" <<'END'
all=("$@") json='' jq=.
for ((i = 0; i < $#; i++)); do
  case ${all[i]} in
    --json) json=${all[i + 1]} ;;
    --jq) jq=${all[i + 1]} ;;
  esac
done
value() { for ((i = 0; i < ${#all[@]}; i++)); do if [ "${all[i]}" = "$1" ]; then echo "${all[i + 1]}"; fi; done; }
tag=${3:-} r=$TMP/releases/${3:-none}
case "$1 $2" in
  "auth status" | "pr create") ;;
  "repo view") echo "{\"visibility\":\"$(cat "$TMP/visibility" 2>/dev/null || echo PRIVATE)\"}" | jq -r "$jq" ;;
  "release list")
    for d in "$TMP"/releases/*/; do
      [ -d "$d" ] || continue
      echo "{\"tagName\":\"$(basename "$d")\",\"isDraft\":$(cat "$d/draft")}"
    done | jq -s . | jq -r "$jq"
    ;;
  "release view")
    [ -d "$r" ] || { echo "release not found" >&2; exit 1; }
    echo "{\"isDraft\":$(cat "$r/draft"),\"targetCommitish\":\"$(cat "$r/commit")\"}" | jq -r "$jq"
    ;;
  "release create")
    [ ! -e "$r" ] || { echo "$tag exists" >&2; exit 1; }
    mkdir "$r"
    echo true >"$r/draft"
    value --target >"$r/commit"
    value --title >"$r/title"
    cp "$(value --notes-file)" "$r/notes"
    for a in "$@"; do
      case $a in
        *.dmg | *.tar.gz | *.json)
          cp "$a" "$r/"
          [ ! -e "$TMP/cut" ] || { echo "upload failed" >&2; exit 1; }
          ;;
      esac
    done
    ;;
  "release delete") rm -r "$r" ;;
  "release download")
    for pattern in $(value --pattern); do [ ! -f "$r/$pattern" ] || cp "$r/$pattern" "$(value --dir)/"; done
    ;;
  "release edit") [[ " $* " != *" --draft=false "* ]] || echo false >"$r/draft" ;;
  *) echo "gh: unexpected: $*" >&2; exit 1 ;;
esac
END
stand_in "$tmp/bin/cargo" <<<':'
stand_in "$tmp/bin/security" <<'END'
case $1 in
  find-generic-password) [[ " $* " == *" -s cthux-update-key "* ]] && cat "$TMP/password" 2>/dev/null || exit 44 ;;
  *) cat "$TMP/identities" 2>/dev/null || true ;;
esac
END
stand_in "$tmp/bin/spctl" <<<':'
# Never the lock that real builds take.
stand_in "$tmp/bin/lockf" <<'END'
[ "$2" != /private/tmp/cthux-check.lock ] || { shift 2; exec "$@"; }
exec /usr/bin/lockf "$@"
END
# `-d` says who signed a program.
stand_in "$tmp/bin/codesign" <<'END'
[ "$1" != -dv ] || echo "TeamIdentifier=$(cat "$TMP/team-$(basename "$2")" 2>/dev/null || echo TEAM)" >&2
END
stand_in "$tmp/bin/xcrun" <<'END'
case "$1 $2" in
  "notarytool submit")
    [ -f "$3" ] || { echo "no $3" >&2; exit 1; }
    echo "{\"id\":\"id-1\",\"status\":\"$(cat "$TMP/notary" 2>/dev/null || echo Accepted)\"}"
    ;;
  # Apple's ticket can take a moment.
  "stapler staple")
    [ "$(grep -cF "$call" "$TMP/calls")" -ge "$(cat "$TMP/ticket-from" 2>/dev/null || echo 1)" ] || { echo "no ticket" >&2; exit 65; }
    [ ! -d "$3" ] || echo ticket >"$3/Contents/ticket"
    ;;
  "notarytool log") echo "Apple says: not signed properly" ;;
esac
END
# An archive is a tar. One that is mounted can't be mounted again.
stand_in "$tmp/bin/ditto" <<'END'
if [ "$1" = -c ]; then tar -cf "${*: -1}" -C "$(dirname "${*: -2:1}")" "$(basename "${*: -2:1}")"; else cp -R "$1" "$2"; fi
END
stand_in "$tmp/bin/hdiutil" <<'END'
value() { while [ $# -gt 0 ]; do [ "$1" != "$name" ] || echo "$2"; shift; done; }
case $1 in
  create) name=-srcfolder; tar -cf "${*: -1}" -C "$(value "$@")" . ;;
  attach)
    [ ! -e "$TMP/mounted" ] || { echo "mounted already" >&2; exit 1; }
    name=-mountpoint; to=$(value "$@")
    for a in "$@"; do case $a in *.dmg) tar -xf "$a" -C "$to" ;; esac; done
    echo "$to" >"$TMP/mounted"
    ;;
  detach)
    [ "$(cat "$TMP/mounted" 2>/dev/null)" = "$2" ] || { echo "not mounted" >&2; exit 1; }
    rm -rf "${2:?}"/* "$TMP/mounted"
    ;;
esac
END

stand_in "$tmp/bin/sleep" <<<':'
stand_in "$tmp/bin/cc" <<<'exec /usr/bin/cc "$@"'
# GitHub's addresses: the published files, from the call in $TMP/served-from on.
# $TMP/stale names one that still gives something else.
stand_in "$tmp/bin/curl" <<'END'
n=$(grep -c '^curl ' "$TMP/calls")
[ "$n" -ge "$(cat "$TMP/served-from" 2>/dev/null || echo 1)" ] || { echo "404" >&2; exit 22; }
name=$(basename "${*: -1}")
for ((i = 1; i <= $#; i++)); do if [ "${!i}" = -o ]; then i=$((i + 1)); cp "$TMP/releases/v0.10.0/$name" "${!i}"; fi; done
if [ "$(cat "$TMP/stale" 2>/dev/null)" = "$name" ]; then for ((i = 1; i <= $#; i++)); do if [ "${!i}" = -o ]; then i=$((i + 1)); echo old >>"${!i}"; fi; done; fi
END

git init -q --bare "$tmp/origin.git"
git init -q "$tmp/work"
cd "$tmp/work"
git remote add origin "$tmp/origin.git"
mkdir -p scripts/lib docs/releases app/src-tauri
cp "$repo/scripts/release.sh" scripts/
cp "$repo/scripts/lib/worktrees.sh" "$repo/scripts/lib/update-files.sh" scripts/lib/
cp "$repo/app/src-tauri/entitlements.plist" app/src-tauri/
# The real one runs this test, whose release.sh needs its own lock.
stand_in scripts/check.sh <<<'[ -f Cargo.toml ] && [ -z "${CTHUX_RELEASE_LOCKED:-}" ]'
stand_in app/scripts/copy-sidecars.sh <<<'sed -n "s/^version = //p" ../Cargo.toml >>"$TMP/sidecars"'
cp "$repo/scripts/lib/update-server.c" scripts/lib/
# Installs the stand-in for tauri, which makes the app.
stand_in "$tmp/bin/npm" <<'END'
mkdir -p "$2/node_modules/.bin" && cp "$TMP/tauri" "$2/node_modules/.bin/tauri"
END
# A key is its ID and its password; a .pub and a .sig are as minisign writes them.
stand_in "$tmp/tauri" <<'END'
minisign() { printf 'untrusted comment: x\n%s\n' "$(printf '%s%srest' "$1" "$2" | base64)" | base64 | tr -d '\n'; }
value() { while [ $# -gt 0 ]; do [ "$1" != "$name" ] || echo "$2"; shift; done; }
case "$1 ${2:-}" in
  "signer generate")
    name=-w; to=$(value "$@")
    printf 'THROWAWY\n\n' >"$to"
    minisign Ed THROWAWY >"$to.pub"
    exit
    ;;
  "signer sign")
    key=${TAURI_SIGNING_PRIVATE_KEY_PATH:?}
    [ "${TAURI_SIGNING_PRIVATE_KEY_PASSWORD?}" = "$(sed -n 2p "$key")" ] || { echo "wrong password" >&2; exit 1; }
    name=--app-version; echo "$(value "$@")" >"$TMP/signed-version"
    id=$(sed -n 1p "$key")
    # The key file can change while a release is built.
    case ${*: -1} in "$TMP"/out.d/*) [ ! -e "$TMP/swapped" ] || id=$(cat "$TMP/swapped") ;; esac
    minisign ED "$id" >"${*: -1}.sig"
    exit
    ;;
esac
app=$CARGO_TARGET_DIR/release/bundle/macos/cthux.app/Contents
# As the bundler does.
rm -rf "${app%/Contents}"
mkdir -p "$app/MacOS"
for p in cthux-app cthux-brief cthux-holder cthux-hook rlyehd; do echo "$p" >"$app/MacOS/$p"; done
# As macOS marks what it has touched.
xattr -w com.example.mark 1 "$app/MacOS/rlyehd"
[ ! -e "$TMP/missing" ] || rm "$app/MacOS/$(cat "$TMP/missing")"
version=$(cat "$TMP/wrong-version" 2>/dev/null || sed -n 's/^version = "\(.*\)"/\1/p' ../Cargo.toml)
echo "{\"CFBundleShortVersionString\":\"$version\"}" >"$app/Info.plist"
plutil -convert xml1 "$app/Info.plist"
mkdir "$app/Resources" && [ -e "$TMP/no-licenses" ] || echo "MIT" >"$app/Resources/licenses.txt"
if [ -e ../local.txt ]; then echo local >"$app/MacOS/local"; fi
# The second configuration of each build, by its version.
config=''
for ((i = 1; i <= $#; i++)); do if [ "${!i}" = --config ]; then j=$((i + 1)); config=${!j}; fi; done
[ "$config" = src-tauri/tauri.bundle.conf.json ] || cp "$config" "$TMP/config-$version"
END
minisign() { printf 'untrusted comment: x\n%s\n' "$(printf '%s%srest' "$1" "$2" | base64)" | base64 | tr -d '\n'; }
pubkey=$(minisign Ed RELEASE1)
# configure <public key> [<jq filter for plugins.updater>]
configure() {
  jq -n --arg pubkey "$1" '{plugins: {updater: {endpoints: ["https://github.com/idesignz/cthux/releases/latest/download/latest.json"], pubkey: $pubkey, requireSignedVersion: true}}}' |
    jq ".plugins.updater |= (${2:-.})" >app/src-tauri/tauri.conf.json
}
configure "$pubkey"
key=$HOME/.config/cthux/update.key
password=correct-horse-battery
make_key() {
  mkdir -p "$(dirname "$key")"
  printf 'RELEASE1\n%s\n' "$password" >"$key"
  echo "$pubkey" >"$key.pub"
  echo "$password" >"$tmp/password"
}
make_key
printf '.claude/\nnode_modules/\ntarget/\n' >.gitignore
printf '[workspace]\nmembers = []\n\n[workspace.package]\nversion = "0.1.0"\n' >Cargo.toml
echo "How to." >docs/releases/README.md
commit() { git add -A && git commit -q -m "$1"; }
# As GitHub merges a pull request, with its title in the second paragraph.
merge_pr() {
  git switch -q -c topic
  git commit -q --allow-empty -m "work on $1"
  git switch -q main
  git merge -q --no-ff -m "Merge pull request #$1 from idesignz/topic" -m "$2" topic
  git branch -q -D topic
}
commit first
merge_pr 1 "The first thing"
git push -q origin main
state() { git status --porcelain && git branch -a --format='%(refname)' | grep -v 'release-\|origin/HEAD' && git worktree list && git rev-parse HEAD; }
at_branch() { git -C "$tmp/origin.git" show "workspace/release-$1:$2"; }
published() { mkdir -p "$tmp/releases/v$1" && echo false >"$tmp/releases/v$1/draft"; }

echo "--- prepare"
refused "no command" usage scripts/release.sh
refused "no version" usage scripts/release.sh prepare
refused "not X.Y.Z" "1.2" scripts/release.sh prepare 1.2
refused "no leading zero" "1.02.0" scripts/release.sh prepare 1.02.0

state >"$tmp/before"
ok "the first release, with the version that main has" scripts/release.sh prepare 0.1.0
[ "$(git -C "$tmp/origin.git" diff --name-only main workspace/release-0.1.0)" = docs/releases/0.1.0.md ] || fail "it changes more than the notes"
at_branch 0.1.0 docs/releases/0.1.0.md | grep -qx -- "- The first thing" || fail "the notes lack what was merged"
state | diff "$tmp/before" - >"$tmp/out" || fail "something is left behind"
refused "prepared already" "workspace/release-0.1.0" scripts/release.sh prepare 0.1.0
git merge -q origin/workspace/release-0.1.0
git push -q origin main
refused "the notes are on main" "release.sh build" scripts/release.sh prepare 0.1.0

published 0.1.0
published 0.2.0
git tag v0.2.0 && git push -q origin v0.2.0
merge_pr 2 'A second thing, with "quotes" & more'
git push -q origin main
refused "lower than the last release" "0.2.0" scripts/release.sh prepare 0.1.9
refused "the last release again" "0.2.0" scripts/release.sh prepare 0.2.0
echo local >local.txt && git add local.txt
state >"$tmp/before"
ok "0.10.0 is higher than 0.2.0" scripts/release.sh prepare 0.10.0
at_branch 0.10.0 Cargo.toml | grep -qx 'version = "0.10.0"' || fail "the version isn't raised"
[ "$(at_branch 0.10.0 docs/releases/0.10.0.md | grep '^- ')" = '- A second thing, with "quotes" & more' ] || fail "the notes don't have exactly what is new"
called "cargo update --workspace --offline" || fail "Cargo.lock isn't updated"
called "gh pr create" && called "--title Release 0.10.0" || fail "no pull request"
state | diff "$tmp/before" - >"$tmp/out" || fail "something is left behind"
git rm -q -f --cached local.txt && rm local.txt
echo "gh release list" >"$tmp/break"
refused "GitHub can't be asked" "can't read the releases" scripts/release.sh prepare 0.11.0
rm "$tmp/break"

echo "--- build"
build() { scripts/release.sh build "$@"; }
draft=$tmp/releases/v0.10.0
dmg=$tmp/out.d/0.10.0/cthux.dmg
certificate='  1) AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA "Developer ID Application: Ada Example (TEAM)"'
other='  2) BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB "Developer ID Application: Bob Example (OTHER)"'
nothing_left() { [ ! -e "$tmp/mounted" ] && [ ! -e .claude/worktrees/release ] && [ "$(git worktree list | wc -l)" -eq 1 ]; }
published 0.10.0
git merge -q origin/workspace/release-0.10.0
git push -q origin main
echo '  1) CCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCC "Apple Development: Ada Example (X)"' >"$tmp/identities"

refused "published already" "0.10.0 is published" build
rm -r "$draft"
git -C "$tmp/work" switch -q -c none && git rm -q docs/releases/0.10.0.md && git commit -q -m none && git push -q -f origin none:main && git switch -q main
refused "no notes" "release.sh prepare" build
git push -q -f origin main && git branch -q -D none
refused "no certificate" "docs/releases/README.md" build
grep -q "Developer ID Application" "$tmp/out" || fail "it doesn't name the certificate"
printf '%s\n%s\n' "$certificate" "$other" >"$tmp/identities"
refused "two certificates" CTHUX_SIGN_IDENTITY build
echo 'CTHUX_SIGN_IDENTITY=Nobody' >"$CTHUX_RELEASE_ENV"
refused "a certificate that isn't there" Nobody build
echo "xcrun notarytool history" >"$tmp/break"
echo "$certificate" >"$tmp/identities" && rm "$CTHUX_RELEASE_ENV"
refused "no login for notarizing" "store-credentials" build
echo "gh auth status" >"$tmp/break"
refused "gh isn't logged in" "gh auth login" build
if called check.sh; then fail "it started the check first"; fi
rm "$tmp/break"

# never_shown: the password is in no argument, output or file of the release.
never_shown() {
  if grep -rqF -- "$password" "$tmp/calls" "$tmp/out" "$tmp/out.d" "$tmp/releases"; then fail "the password is shown"; fi
  [ ! -e "$tmp/leaks" ] || fail "others get the password: $(cat "$tmp/leaks")"
}
# early <what> <text in the message>: refused before anything slow.
early() {
  refused "$1" "$2" build
  if called check.sh; then fail "$1: it started the check first"; fi
}
rm "$key"
early "no key for updates" "no key for updates in $key:"
if called "tauri signer"; then fail "it tries a key that isn't there"; fi
make_key && rm "$key.pub"
early "no public half of the key" "no key for updates in $key.pub:"
make_key && rm "$tmp/password"
early "no password for the key" "add-generic-password"
if called "tauri signer"; then fail "it tries a key without a password"; fi
make_key
# trial_gone: what the trial signature needed is removed.
trial_gone() { [ -z "$(ls "$TMPDIR")" ] || fail "left of the trial signature: $(ls "$TMPDIR")"; }
ci="npm --prefix $tmp/work/scripts/../app ci --no-audit --no-fund"
rm -rf app/node_modules
echo "$ci" >"$tmp/break"
early "the Tauri CLI can't be installed" "the Tauri CLI"
rm "$tmp/break"
printf 'RELEASE1\nanother\n' >"$key"
early "a password that doesn't open the key" "doesn't open"
called "$ci" || fail "the Tauri CLI isn't installed for the trial"
never_shown
trial_gone
printf 'OTHERKEY\n%s\n' "$password" >"$key"
early "signed with another key" "is another key than the one the app knows"
never_shown
trial_gone
make_key
git switch -q -c other && configure PLACEHOLDER && git commit -q -a -m placeholder && git push -q -f origin other:main && git switch -q main
early "the app has no public key yet" "PLACEHOLDER"
git push -q -f origin main && git branch -q -D other
# bad_config <what> <text in the message> <jq filter for plugins.updater>: what installed copies depend on for good.
bad_config() {
  git switch -q -c other && configure "$pubkey" "$3" && git commit -q -a -m config && git push -q -f origin other:main && git switch -q main
  early "$1" "$2"
  git push -q -f origin main && git branch -q -D other
}
address=https://github.com/idesignz/cthux/releases/latest/download/latest.json
bad_config "another feed" "plugins.updater.endpoints" '.endpoints = ["https://example.com/latest.json"]'
bad_config "a second feed" "plugins.updater.endpoints" '.endpoints += ["https://example.com/latest.json"]'
bad_config "no feed" "plugins.updater.endpoints" 'del(.endpoints)'
bad_config "a version that needn't be signed" "plugins.updater.requireSignedVersion" '.requireSignedVersion = false'
bad_config "a signed version that isn't asked for" "plugins.updater.requireSignedVersion" 'del(.requireSignedVersion)'
bad_config "a dangerous setting" "plugins.updater.dangerousInsecureTransportProtocol" '.dangerousInsecureTransportProtocol = true'
bad_config "a dangerous setting that is off" "plugins.updater.dangerousAcceptInvalidCerts" '.dangerousAcceptInvalidCerts = false'
minisign Ed SOMEBODY >"$key.pub"
early "another key than the app knows" "isn't the one in app/src-tauri/tauri.conf.json"
make_key

echo "only here" >local.txt && git add local.txt && git commit -q -m "local"
ok "a draft" build
[ "$(cat "$draft/draft")" = true ] || fail "it isn't a draft"
[ "$(cat "$draft/commit")" = "$(git rev-parse origin/main)" ] || fail "not origin/main's commit"
[ "$(cat "$draft/title")" = "cthux 0.10.0" ] || fail "the title"
git show origin/main:docs/releases/0.10.0.md | cmp - "$draft/notes" || fail "not the version's notes"
cmp "$dmg" "$draft/cthux.dmg" || fail "another file"
[ "$(cat "$tmp/out.d/0.10.0/built")" = "commit=$(git rev-parse origin/main)
$(cd "$tmp/out.d/0.10.0" && shasum -a 256 cthux.dmg cthux.app.tar.gz latest.json)" ] || fail "what is noted about the build"
[ "$(cd "$draft" && printf '%s\n' * | grep -vxE 'draft|commit|notes|title' | xargs)" = "cthux.app.tar.gz cthux.dmg latest.json" ] || fail "not exactly the three files"
for f in cthux.app.tar.gz latest.json; do cmp "$tmp/out.d/0.10.0/$f" "$draft/$f" || fail "another $f"; done
feed() { jq -r "$1" "$draft/latest.json"; }
[ "$(feed .version)" = 0.10.0 ] || fail "the feed's version"
jq -j .notes "$draft/latest.json" | diff - <(git show origin/main:docs/releases/0.10.0.md) || fail "the feed's notes"
[[ $(feed .pub_date) =~ ^[0-9]{4}-[0-9]{2}-[0-9]{2}T[0-9:]{8}Z$ ]] || fail "the feed's date"
[ "$(feed '.platforms["darwin-aarch64"].signature')" = "$(minisign ED RELEASE1)" ] || fail "the feed's signature"
[ "$(feed '.platforms["darwin-aarch64"].url')" = https://github.com/idesignz/cthux/releases/download/v0.10.0/cthux.app.tar.gz ] || fail "the feed's address"
[ "$(cat "$tmp/signed-version")" = 0.10.0 ] || fail "the signature isn't bound to the version"
# Not with tar, which hides the files that it adds for attributes.
in_archive=$(python3 -I -c 'import sys, tarfile; print("\n".join(tarfile.open(sys.argv[1]).getnames()))' "$draft/cthux.app.tar.gz")
if grep -q '\(^\|/\)\._' <<<"$in_archive"; then fail "the archive has ._ files"; fi
if grep -qv '^cthux\.app\(/\|$\)' <<<"$in_archive"; then fail "the archive has more than the app at its top"; fi
grep -qx cthux.app/Contents/ticket <<<"$in_archive" || fail "the archive was made before the app was stapled"
[ "$(grep -c '^spctl .* exec ' "$tmp/calls")" = 2 ] || fail "Apple's assessment of the unpacked app"
[ "$(grep -c '^codesign --verify' "$tmp/calls")" = 2 ] || fail "the unpacked app's signature isn't checked"
never_shown
trial_gone
if called "$ci"; then fail "it installs the Tauri CLI again"; fi
if tar -tf "$dmg" | grep -q MacOS/local; then fail "a local commit is in it"; fi
tar -tvf "$dmg" | grep -q "Applications -> /Applications" || fail "no link to Applications"
nothing_left || fail "something is left behind"
git reset -q --hard origin/main
# Inside out, or the app's signature is broken again.
signed=$(sed -n 's/^codesign --force .*\/\([^/]*\)$/\1/p' "$tmp/calls" | xargs)
[ "$signed" = "cthux-brief cthux-hook cthux-holder rlyehd cthux.app cthux.dmg" ] || fail "signed: $signed"
[ "$(grep -c '^codesign --force.*--options runtime' "$tmp/calls")" = 5 ] || fail "not all have the hardened runtime"
[ "$(grep '^codesign --force.*--entitlements' "$tmp/calls" | sed 's/.*\///' | xargs)" = "cthux-holder rlyehd cthux.app" ] || fail "the entitlements"
[ "$(grep -c '^xcrun notarytool submit' "$tmp/calls")" = 2 ] && [ "$(grep -c '^xcrun stapler validate' "$tmp/calls")" = 3 ] || fail "app and DMG aren't both notarized"

echo "xcrun notarytool history" >"$tmp/break"
refused "Apple can't be reached later" "nothing is built" build
[ -f "$tmp/out.d/0.10.0/built" ] && [ -f "$dmg" ] || fail "the draft that was fine can't be published any more"
rm "$tmp/break"
echo 3 >"$tmp/ticket-from"
ok "again: it replaces the draft, and waits for Apple's ticket" build
rm "$tmp/ticket-from"
[ "$(find "$tmp/releases" -name 'v0.10.0*' | wc -l)" -eq 1 ] || fail "more than one draft"
rm -r "$draft"

# breaks <what is made to fail> <the step it names>
breaks() {
  echo "$1" >"$tmp/break"
  refused "$1 fails" "$2" build
  if called "gh release create"; then fail "it uploads nevertheless"; fi
  nothing_left || fail "something is left behind"
  rm "$tmp/break"
}
breaks "check.sh" "Stopped at: check"
breaks "tauri build" "Stopped at: build"
breaks "codesign --force" "Stopped at: sign"
breaks "xcrun notarytool submit" "Stopped at: notarize the app"
breaks "xcrun stapler staple" "Stopped at: notarize the app"
breaks "hdiutil create" "Stopped at: pack the DMG"
breaks "hdiutil attach" "Stopped at: test the DMG"
breaks "spctl" "Stopped at: test the DMG"
breaks "codesign --verify" "Stopped at: test the DMG"
breaks "tauri signer sign --app-version 0.10.0 $tmp/out.d" "Stopped at: sign the update"
never_shown
breaks "codesign --verify --deep --strict $tmp/out.d/0.10.0/unpacked" "Stopped at: test the update"
# macOS's tar puts a file's attributes into a ._ file beside it, and hides it again.
cp scripts/lib/update-files.sh "$tmp/update-files.sh"
cat >>scripts/lib/update-files.sh <<'END'
pack_update() { tar -czf "$2/cthux.app.tar.gz" -C "$(dirname "$1")" "$(basename "$1")"; }
END
refused "an archive with ._ files" "._rlyehd" build
grep -q "Stopped at: test the update" "$tmp/out" || fail "it stops elsewhere"
if called "gh release create"; then fail "it uploads nevertheless"; fi
cp "$tmp/update-files.sh" scripts/lib/update-files.sh
echo OTHERKEY >"$tmp/swapped"
refused "the key changes after the trial" "Stopped at: sign the update" build
grep -q "another key" "$tmp/out" || fail "it doesn't say why"
if called "gh release create"; then fail "it uploads nevertheless"; fi
never_shown
rm "$tmp/swapped"
echo Invalid >"$tmp/notary"
refused "Apple says no, politely" "Apple says: not signed properly" build
if called "gh release create"; then fail "it uploads nevertheless"; fi
rm "$tmp/notary"
echo 9.9.9 >"$tmp/wrong-version"
refused "another version in the app" "9.9.9" build
rm "$tmp/wrong-version"
echo rlyehd >"$tmp/missing"
refused "a program is missing" "rlyehd" build
rm "$tmp/missing"
touch "$tmp/no-licenses"
refused "no licences in the app" "licenses.txt" build
rm "$tmp/no-licenses"
echo OTHER >"$tmp/team-cthux-hook"
refused "a program of another team" "cthux-hook" build
rm "$tmp/team-cthux-hook"
touch "$tmp/cut"
refused "the upload breaks" "Stopped at: upload" build
[ ! -e "$draft" ] || fail "half a draft is left"
rm "$tmp/cut"

mkdir -p "$tmp/out.d/0.10.0/mount" && echo "$tmp/out.d/0.10.0/mount" >"$tmp/mounted"
git worktree add -q --detach .claude/worktrees/release && echo dirty >.claude/worktrees/release/dirty
ok "after a build that was killed" build
nothing_left || fail "something is left behind"

# It would take away the other one's worktree.
/usr/bin/lockf -k "$tmp/out.d/lock" sh -c 'touch "$TMP/locked"; while [ -e "$TMP/locked" ]; do /bin/sleep 0.1; done' &
until [ -e "$tmp/locked" ]; do /bin/sleep 0.1; done
refused "while another one runs" "already locked" build
rm "$tmp/locked"
wait

rm "$tmp/identities" "$tmp/password"
rm -r "$HOME/.config/cthux"
printf 'gh' >"$tmp/break"
ok "--local needs neither Apple nor GitHub" build --local
if called "gh " || called notarytool || called stapler || called spctl; then fail "it asked them"; fi
[ -f "$tmp/out.d/local/cthux.dmg" ] && called check.sh || fail "no DMG, or not checked"
called "codesign --verify" || fail "the signature isn't checked"
[ -f "$tmp/out.d/local/cthux.app.tar.gz" ] || fail "no archive"
[ "$(jq -r '.platforms["darwin-aarch64"].signature' "$tmp/out.d/local/latest.json")" = "$(minisign ED THROWAWY)" ] || fail "not signed with a key of its own"
[ -z "$(find "$tmp/out.d/local" -name 'key*')" ] || fail "the key of this run is left"
if called find-generic-password; then fail "it asked the keychain"; fi
rm "$tmp/break"
make_key
git switch -q -c other && git rm -q docs/releases/0.10.0.md && git commit -q -m none && git push -q -f origin other:main && git switch -q main
ok "--local without notes" build --local
git push -q -f origin main && git branch -q -D other
echo "$certificate" >"$tmp/identities"
refused "an option that doesn't exist" usage build --fast

echo "--- update-server"
# Not the stand-ins for sleep and curl.
curl=/usr/bin/curl
cc -O -Wall -Werror "$repo/scripts/lib/update-server.c" -o "$tmp/update-server"
mkdir -p "$tmp/served/update" "$tmp/got"
# More than the socket takes at once.
head -c 8000000 /dev/urandom >"$tmp/served/update/cthux.app.tar.gz"
echo '{"version":"1"}' >"$tmp/served/update/latest.json"
echo secret >"$tmp/served/x"
echo secret >"$tmp/served/update/other"
port=$(python3 -I -c 'import socket; s = socket.socket(); s.bind(("127.0.0.1", 0)); print(s.getsockname()[1])')
"$tmp/update-server" "$tmp/served/update" "$port" >"$tmp/server.out" 2>&1 &
server=$!
until grep -qx ready "$tmp/server.out" 2>/dev/null; do
  kill -0 "$server" 2>/dev/null || { cp "$tmp/server.out" "$tmp/out"; fail "the server doesn't start"; }
  /bin/sleep 0.1
done
# status <path> [<curl options>]: what the server answers; the body goes to got/body.
status() { "$curl" -s --max-time 10 -o "$tmp/got/body" -w '%{http_code}' "${@:2}" "http://127.0.0.1:$port$1"; }
for f in latest.json cthux.app.tar.gz; do
  [ "$(status "/$f" -D "$tmp/got/headers")" = 200 ] || fail "the server doesn't give $f"
  cmp "$tmp/served/update/$f" "$tmp/got/body" || fail "the server changes $f"
  grep -qi "^content-length: $(wc -c <"$tmp/served/update/$f" | tr -d ' ')"$'\r' "$tmp/got/headers" || fail "no length for $f"
done
pass "the server gives both files"
for path in /../x /other / /latest.json.sig; do
  [ "$(status "$path" --path-as-is)" = 404 ] || fail "$path isn't 404"
  if grep -q secret "$tmp/got/body"; then fail "$path gives a file"; fi
done
[ "$(status /latest.json -X POST)" = 404 ] || fail "POST isn't 404"
pass "everything else is not found"
[[ $(/usr/sbin/lsof -nP -a -p "$server" -iTCP -sTCP:LISTEN -Fn | grep '^n') = "n127.0.0.1:$port" ]] || fail "it listens elsewhere, too"
pass "only this Mac reaches it"
python3 -I - "$port" <<'END'
import socket, struct, sys
for _ in range(3):
    s = socket.create_connection(("127.0.0.1", int(sys.argv[1])))
    s.sendall(b"GET /cthux.app.tar.gz HTTP/1.1\r\n\r\n")
    s.recv(10)
    # Resets the connection while the server still writes.
    s.setsockopt(socket.SOL_SOCKET, socket.SO_LINGER, struct.pack("ii", 1, 0))
    s.close()
END
[ "$(status /latest.json)" = 200 ] || fail "a client that hangs up ends the server"
pass "a client can hang up"
stop_server

echo "--- trial"
trials=$tmp/trial.d
trial=$trials/trial
trial() { CTHUX_RELEASE_DIR=$trials scripts/release.sh trial "$@"; }
no_trial() { [ ! -e "$trial" ] && [ ! -e "$trials/trial.part" ] || fail "a folder is left"; }
# refused_early <what> <text in the message> [<branch>]
refused_early() {
  refused "$1" "$2" trial "${@:3}"
  if called "tauri " || called check.sh; then fail "$1: it started first"; fi
}
refused "usage lists the trial" "release.sh trial" scripts/release.sh
mkdir -p "$trial" && touch "$trial/last"
rm "$tmp/identities"
refused_early "a trial without a certificate" "no Developer ID Application certificate"
echo "$certificate" >"$tmp/identities"
echo "xcrun notarytool history" >"$tmp/break"
refused_early "a trial without the login for notarizing" "store-credentials"
rm "$tmp/break"
refused_early "a branch that isn't there" "no local branch nowhere" nowhere
refused_early "a commit is no branch" "no local branch" "$(git rev-parse HEAD)"
[ -f "$trial/last" ] || fail "a refused trial removes the last one"

# It needs no notes, no key for updates, and nothing of GitHub.
rm "$tmp/password"
rm -r "$HOME/.config/cthux"
git switch -q -c feature
git rm -q docs/releases/0.10.0.md
echo only >local.txt && git add local.txt && git commit -q -m feature
git switch -q main
echo gh >"$tmp/break"
: >"$tmp/sidecars"
ok "a trial of a branch" sh -c 'umask 077 && CTHUX_RELEASE_DIR="$1" scripts/release.sh trial feature' sh "$trials"
rm "$tmp/break"
grep -q "check.sh is skipped" "$tmp/out" || fail "it doesn't say that there is no check"
if called "gh " || called check.sh || called find-generic-password; then fail "it asked GitHub, the check or the keychain"; fi
[ "$(cd "$trial" && find . -maxdepth 2 ! -path . ! -path './cthux.app/*' | LC_ALL=C sort | xargs)" = "./cthux.app ./serve.command ./update ./update-server ./update/cthux.app.tar.gz ./update/latest.json" ] || fail "what the folder has"
shown() { plutil -extract CFBundleShortVersionString raw "$1/Contents/Info.plist"; }
[ "$(shown "$trial/cthux.app")" = 0.10.0 ] || fail "not the version of the branch"
mkdir "$tmp/unpacked" && tar -xzf "$trial/update/cthux.app.tar.gz" -C "$tmp/unpacked"
[ "$(shown "$tmp/unpacked/cthux.app")" = 0.10.1 ] || fail "the update isn't one patch higher"
[ -f "$trial/cthux.app/Contents/MacOS/local" ] && [ -f "$tmp/unpacked/cthux.app/Contents/MacOS/local" ] || fail "not built from the branch"
[ "$(xargs <"$tmp/sidecars")" = "0.10.0 0.10.1" ] || fail "the sidecars aren't built for both versions"
called "cargo update --workspace --offline" || fail "Cargo.lock isn't updated"
for v in 0.10.0 0.10.1; do
  [ "$(jq -cS . "$tmp/config-$v")" = "$(jq -ncS --arg key "$(minisign Ed THROWAWY)" '{plugins: {updater: {endpoints: ["http://127.0.0.1:47201/latest.json"], pubkey: $key, dangerousInsecureTransportProtocol: true}}}')" ] || fail "the configuration of $v"
done
[ "$(grep -c '^xcrun notarytool submit' "$tmp/calls")" = 2 ] || fail "not both are notarized"
[ -f "$trial/cthux.app/Contents/ticket" ] && [ -f "$tmp/unpacked/cthux.app/Contents/ticket" ] || fail "not both have their ticket"
[ "$(grep -c '^spctl .* exec ' "$tmp/calls")" = 2 ] || fail "Apple's assessment of both apps"
[ "$(grep -c '^codesign --force .*--timestamp ' "$tmp/calls")" = 10 ] || fail "not signed as a release is"
feed() { jq -r "$1" "$trial/update/latest.json"; }
[ "$(feed .version)" = 0.10.1 ] || fail "the feed's version"
[ "$(cat "$tmp/signed-version")" = 0.10.1 ] || fail "the signature isn't bound to the version"
[ "$(feed '.platforms["darwin-aarch64"].signature')" = "$(minisign ED THROWAWY)" ] || fail "not signed with a throwaway key"
[ "$(feed '.platforms["darwin-aarch64"].url')" = http://127.0.0.1:47201/cthux.app.tar.gz ] || fail "the feed's address"
feed .notes | grep -q trial || fail "the notes don't say that it is a trial"
[ -z "$(find "$trials" -name 'key*')" ] || fail "the key of this run is left"
[ -z "$(find "$trial" ! -perm -004)$(find "$trial" -type d ! -perm -001)" ] || fail "others can't read it"
[ -z "$(find "$trial/serve.command" "$trial/update-server" ! -perm -001)" ] || fail "others can't run it"
nothing_left || fail "something is left behind"
[ -z "$(git status --porcelain)" ] || fail "the checkout is changed"

# Wherever it was copied to. The stand-in doesn't take the real port.
cp -R "$trial" "$tmp/copied trial"
stand_in "$tmp/copied trial/update-server" <<<'pwd -P >"$TMP/served-in"'
ok "serve.command" "$tmp/copied trial/serve.command"
called "update-server update 47201" || fail "not the folder and the port"
[ "$(cat "$tmp/served-in")" = "$tmp/copied trial" ] || fail "not in its own folder"
grep -q "Ctrl-C" "$tmp/out" || fail "it doesn't say how to end it"
rm -rf "$tmp/copied trial" "$tmp/unpacked"

refused "publish finds nothing to publish" "nothing isn't built here" env CTHUX_RELEASE_DIR="$trials" scripts/release.sh publish
if called "gh "; then fail "it asked GitHub"; fi

git merge -q --ff-only origin/main
echo only >local.txt && git add local.txt && git commit -q -m "not pushed"
touch "$trial/last"
ok "a trial of origin/main replaces the last one" trial
[ ! -e "$trial/last" ] || fail "the last one is still there"
[ ! -e "$trial/cthux.app/Contents/MacOS/local" ] || fail "a local commit is in it"
git reset -q --hard origin/main

# trial_breaks <what is made to fail> <the step it names>
trial_breaks() {
  echo "$1" >"$tmp/break"
  refused "a trial where $1 fails" "Stopped at: $2" trial
  no_trial
  nothing_left || fail "something is left behind"
  rm "$tmp/break"
}
echo "cc " >"$tmp/break"
refused "a trial where cc fails" "Stopped at: make the server" trial
if called "tauri build"; then fail "it builds before it has the server"; fi
no_trial
nothing_left || fail "something is left behind"
rm "$tmp/break"
# A file where git wants the folder.
rmdir .claude/worktrees
touch .claude/worktrees
refused "a trial whose worktree can't be made" "Stopped at: make a worktree" trial
no_trial
rm .claude/worktrees
trial_breaks "tauri build" "build"
trial_breaks "cargo update" "raise the version"
trial_breaks "codesign --verify --deep --strict $trials/trial.part/unpacked" "test the update"
git branch -q -D feature
make_key

echo "--- publish"
# publish <what is typed> [<version>]
publish() { scripts/release.sh publish "${@:2}" <<<"$1"; }
is_draft() { [ "$(cat "$draft/draft")" = true ] || fail "it was published"; }
mv "$tmp/out.d/0.10.0" "$tmp/kept"
refused "nothing is built" "release.sh build" publish 0.10.0
mv "$tmp/kept" "$tmp/out.d/0.10.0"
mv "$draft" "$tmp/kept"
refused "no draft" "release.sh build" publish 0.10.0
mv "$tmp/kept" "$draft"
built=$(git rev-parse origin/main)

echo changed >>"$draft/cthux.dmg"
refused "the draft has another file" "isn't what was built" publish 0.10.0
is_draft
cp "$dmg" "$draft/cthux.dmg"
for f in cthux.app.tar.gz latest.json; do
  echo changed >>"$draft/$f"
  refused "the draft has another $f" "isn't what was built" publish 0.10.0
  is_draft
  rm "$draft/$f"
  refused "the draft lacks $f" "isn't what was built" publish 0.10.0
  is_draft
  cp "$tmp/out.d/0.10.0/$f" "$draft/$f"
done
echo 0000000000000000000000000000000000000000 >"$draft/commit"
refused "the draft is for another commit" "another commit" publish 0.10.0
is_draft
echo "$built" >"$draft/commit"
refused "the answer is no version" "Nothing is published" publish yes
is_draft
grep -q "${built:0:7}" "$tmp/out" && grep -qF 'A second thing, with "quotes" & more' "$tmp/out" || fail "it doesn't show what it would publish"
refused "no answer" "Nothing is published" sh -c 'scripts/release.sh publish </dev/null'
is_draft

merge_pr 3 "Something after the build"
git push -q origin main
ok "main has moved on, and the repository is private" publish 0.10.0
[ "$(cat "$draft/draft")" = false ] || fail "it is still a draft"
[ "$(cat "$draft/commit")" = "$built" ] || fail "not the commit that was built"
called "--latest" || fail "it isn't the latest"
grep -q "private" "$tmp/out" || fail "it doesn't say that nobody else can load it"
if called "curl"; then fail "it asked for the address"; fi
refused "published already" "0.10.0 is published" publish 0.10.0 0.10.0

echo PUBLIC >"$tmp/visibility"
echo true >"$draft/draft"
echo 3 >"$tmp/served-from"
ok "public: GitHub needs a moment" publish 0.10.0 0.10.0
[ "$(grep -c '^curl .*https://github.com/idesignz/cthux/releases/latest/download/cthux.dmg' "$tmp/calls")" = 3 ] || fail "not the button's address, three times"
called "https://github.com/idesignz/cthux/releases/latest/download/latest.json" || fail "not the feed's address"
called "https://github.com/idesignz/cthux/releases/download/v0.10.0/cthux.app.tar.gz" || fail "not the archive's address"
for f in latest.json cthux.app.tar.gz; do
  echo true >"$draft/draft"
  echo "$f" >"$tmp/stale"
  refused "the public $f is another one" "$f doesn't give its file" publish 0.10.0
done
rm "$tmp/stale"
echo true >"$draft/draft"
echo 99 >"$tmp/served-from"
refused "the address never gives the file" "is published, but" publish 0.10.0
refused "a version that isn't built" "release.sh build" publish 0.11.0 0.11.0
nothing_left || fail "something is left behind"

echo "All release tests passed."
