#!/usr/bin/env bash
# Makes the releases that cthux.app offers for download, on this Mac only.
#   scripts/release.sh prepare <version>   a pull request with the version and what's new
#   scripts/release.sh build [--local]     check, build, sign, notarize, test and upload a draft;
#                                          with --local without Apple and GitHub, to try the script
#   scripts/release.sh trial [<branch>]    two builds on this Mac, to try an update between them
#   scripts/release.sh publish [<version>] make the draft public
# How to: docs/releases/README.md
set -euo pipefail
here=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd -P)
# shellcheck source=scripts/lib/worktrees.sh
. "$here/lib/worktrees.sh"
# shellcheck source=scripts/lib/update-files.sh
. "$here/lib/update-files.sh"

repo=idesignz/cthux
# The button on the homepage.
download=https://github.com/$repo/releases/latest/download/cthux.dmg
# Where installed copies ask for a new version.
feed=https://github.com/$repo/releases/latest/download/latest.json
# What a release has on GitHub.
assets=(cthux.dmg cthux.app.tar.gz latest.json)
# The key that installed copies know updates by; its password is in the keychain.
update_key=$HOME/.config/cthux/update.key
# Where a trial's server is, on this Mac.
trial_port=47201
out=${CTHUX_RELEASE_DIR:-$HOME/.local/state/cthux-release}
# One at a time: they share a worktree.
if [ -z "${CTHUX_RELEASE_LOCKED:-}" ]; then
  mkdir -p "$out"
  CTHUX_RELEASE_LOCKED=1 exec lockf -k -t 0 "$out/lock" "$here/release.sh" "$@"
fi
# check.sh runs this script's test, which needs a lock of its own.
unset CTHUX_RELEASE_LOCKED
cd "$here/.."
main=$(main_checkout)
worktree=$main/.claude/worktrees/release
settings=${CTHUX_RELEASE_ENV:-$HOME/.config/cthux/release.env}
notary_profile=cthux
step=''
mount=''
# A folder that a run has only half made.
unfinished=''

usage() {
  echo "usage:" >&2
  sed -n '3,7s/^# \{0,1\}//p' "$here/release.sh" >&2
  exit 2
}

step() {
  step=$1
  echo "=== $step"
}

unmount() {
  if [ -n "$mount" ] && [ -d "$mount" ]; then hdiutil detach "$mount" -force >/dev/null 2>&1 || true; fi
}

clean_up() {
  unmount
  if [ -e "$worktree" ]; then
    git worktree remove --force "$worktree" 2>/dev/null || rm -rf "$worktree"
    git worktree prune
  fi
}

finish() {
  local status=$?
  clean_up
  [ -z "$unfinished" ] || rm -rf "$unfinished"
  [ "$status" -eq 0 ] || [ -z "$step" ] || echo "Stopped at: $step" >&2
}

# Also what a run left that was killed.
fresh_worktree() {
  clean_up
  trap finish EXIT
  git worktree add -q --detach "$worktree" "$1"
}

version_at() { git show "$1:Cargo.toml" | sed -n 's/^version = "\(.*\)"$/\1/p'; }

# The versions of the published releases (`false`) or the drafts (`true`), one per line.
releases() {
  gh release list --repo "$repo" --limit 1000 --json tagName,isDraft --jq ".[] | select(.isDraft == $1) | .tagName" | sed -n 's/^v//p'
}

published() { releases false; }

is_published() {
  local all
  all=$(published) || die "can't read the releases of $repo"
  grep -qxF "$1" <<<"$all"
}

is_higher() { [ "$1" != "$2" ] && [ "$(printf '%s\n' "$1" "$2" | sort -V | tail -1)" = "$1" ]; }

# The titles of the pull requests merged in a range, the oldest first.
merged_titles() {
  local commit
  for commit in $(git rev-list --merges --first-parent --reverse "$1"); do
    git log -1 --format=%b "$commit" | sed -n '1s/^/- /p'
  done
}

# set_version <version>: in the worktree.
set_version() {
  [ ! -f "$HOME/.cargo/env" ] || . "$HOME/.cargo/env"
  sed -i '' "s/^version = \".*\"$/version = \"$1\"/" "$worktree/Cargo.toml"
  (cd "$worktree" && cargo update --workspace --offline)
}

prepare() {
  local version=$1 number='(0|[1-9][0-9]*)' branch notes last range=origin/main
  [[ $version =~ ^$number\.$number\.$number$ ]] || die "a version is X.Y.Z, not '$version'"
  branch=workspace/release-$version
  notes=docs/releases/$version.md
  git fetch -q --tags origin
  last=$(published) || die "can't read the releases of $repo"
  last=$(sort -V <<<"$last" | tail -1)
  [ -z "$last" ] || is_higher "$version" "$last" || die "$version isn't higher than $last, which is published"
  ! git cat-file -e "origin/main:$notes" 2>/dev/null || die "$version is prepared already. Next: scripts/release.sh build"
  [ -z "$(git ls-remote origin "refs/heads/$branch")" ] || die "$branch is on GitHub already: use its pull request, or delete it first"
  [ -z "$last" ] || range=v$last..origin/main

  fresh_worktree origin/main
  mkdir -p "$worktree/docs/releases"
  merged_titles "$range" >"$worktree/$notes"
  [ "$(version_at origin/main)" = "$version" ] || set_version "$version"
  git -C "$worktree" add -A
  git -C "$worktree" commit -q -m "release: $version"
  git -C "$worktree" push -q origin "HEAD:refs/heads/$branch"
  gh pr create --repo "$repo" --base main --head "$branch" --title "Release $version" \
    --body "The version, and what's new in it: \`$notes\` becomes the text of the release. After the merge: \`scripts/release.sh build\`."
  echo "Turn the list in $notes on $branch into what's new for users. Then merge the pull request."
}

# Sets `identity`: what signs the release.
find_identity() {
  local all
  CTHUX_SIGN_IDENTITY=${CTHUX_SIGN_IDENTITY:-}
  # shellcheck source=/dev/null
  [ ! -f "$settings" ] || . "$settings"
  all=$(security find-identity -v -p codesigning | grep '"Developer ID Application: ' || true)
  if [ -n "$CTHUX_SIGN_IDENTITY" ]; then
    grep -qF -- "$CTHUX_SIGN_IDENTITY" <<<"$all" || { echo "$settings names '$CTHUX_SIGN_IDENTITY', but the keychain has no such Developer ID Application certificate"; return 1; }
    identity=$CTHUX_SIGN_IDENTITY
  elif [ -z "$all" ]; then
    echo "the keychain has no Developer ID Application certificate"
    return 1
  elif [ "$(wc -l <<<"$all")" -gt 1 ]; then
    echo "there are several certificates; say which one in $settings, as CTHUX_SIGN_IDENTITY=…:
$all"
    return 1
  else
    identity=$(awk '{ print $2 }' <<<"$all")
  fi
}

keychain_password() { security find-generic-password -a "$USER" -s cthux-update-key -w; }

# The key that the app of a commit accepts updates from.
public_key() { git show "$1:app/src-tauri/tauri.conf.json" | jq -r .plugins.updater.pubkey; }

# Of the version's own release: `latest` would move on.
archive_address() { echo "https://github.com/$repo/releases/download/v$1/cthux.app.tar.gz"; }

# Sets `tauri` to the CLI of this checkout, for what is needed before there is a worktree.
own_tauri() {
  tauri=$here/../app/node_modules/.bin/tauri
  [ -x "$tauri" ] || npm --prefix "$here/../app" ci --no-audit --no-fund >&2
}

# try_key <password> <public key of the app>: signs a small file, so that a key that can't be
# used is known now. Says what is wrong.
try_key() (
  own_tauri ||
    { echo "the Tauri CLI, which tries the key for updates, can't be installed: npm --prefix app ci"; exit 1; }
  folder=$(mktemp -d "${TMPDIR:-/tmp}/cthux-key.XXXXXX") || exit 1
  trap 'rm -rf "$folder"' EXIT
  echo trial >"$folder/file"
  export TAURI_SIGNING_PRIVATE_KEY_PATH="$update_key" TAURI_SIGNING_PRIVATE_KEY_PASSWORD="$1"
  sign_update "$folder/file" "$version" "$tauri" ||
    { echo "the password in the keychain doesn't open $update_key"; exit 1; }
  # Another .pub than the app's is named already.
  [ "$(cat "$update_key.pub")" != "$2" ] || signed_by "$folder/file.sig" "$2" ||
    { echo "$update_key is another key than the one the app knows"; exit 1; }
)

# Adds to `problems` what signing and notarizing lack.
check_apple() {
  # Not in a subshell: it sets `identity`.
  find_identity >"$problem" || problems+="
- $(cat "$problem")"
  xcrun notarytool history --keychain-profile "$notary_profile" >/dev/null 2>&1 ||
    problems+="
- the login for notarizing doesn't work: xcrun notarytool store-credentials $notary_profile"
}

refuse_problems() {
  [ -z "$problems" ] || die "nothing is built. docs/releases/README.md has the details.$problems"
}

# Adds to `problems` what installed copies would depend on for good.
check_updater() {
  local updater dangerous name where="app/src-tauri/tauri.conf.json on origin/main"
  updater=$(git show "$commit:app/src-tauri/tauri.conf.json" | jq -c '.plugins.updater // {}')
  jq -e --arg feed "$feed" '.endpoints == [$feed]' <<<"$updater" >/dev/null ||
    problems+="
- plugins.updater.endpoints in $where isn't [\"$feed\"]"
  jq -e '.requireSignedVersion == true' <<<"$updater" >/dev/null ||
    problems+="
- plugins.updater.requireSignedVersion in $where isn't true"
  dangerous=$(jq -r 'keys[] | select(startswith("dangerous"))' <<<"$updater")
  for name in $dangerous; do
    problems+="
- plugins.updater.$name in $where has no place in a release"
  done
}

# Everything that would stop the build later, before anything slow.
check_ready() {
  local problems='' problem=$out/problem pubkey password='' file
  git cat-file -e "$commit:docs/releases/$version.md" 2>/dev/null ||
    problems+="
- $version has no docs/releases/$version.md on origin/main: scripts/release.sh prepare $version"
  check_apple
  for file in "$update_key" "$update_key.pub"; do
    [ -f "$file" ] || problems+="
- there is no key for updates in $file: docs/releases/README.md, Once per Mac"
  done
  password=$(keychain_password 2>/dev/null) ||
    problems+="
- the keychain has no password for that key: security add-generic-password -a \"\$USER\" -s cthux-update-key -w"
  check_updater
  pubkey=$(public_key "$commit")
  if [ "$pubkey" = PLACEHOLDER ]; then
    problems+="
- the public key in app/src-tauri/tauri.conf.json on origin/main is still PLACEHOLDER: docs/releases/README.md, Once per Mac"
  elif [ -f "$update_key.pub" ] && [ "$(cat "$update_key.pub")" != "$pubkey" ]; then
    problems+="
- $update_key.pub isn't the one in app/src-tauri/tauri.conf.json on origin/main"
  fi
  if [ -f "$update_key" ] && [ -f "$update_key.pub" ] && [ -n "$password" ]; then
    try_key "$password" "$pubkey" >"$problem" || problems+="
- $(cat "$problem")"
  fi
  if ! gh auth status >/dev/null 2>&1; then
    problems+="
- gh isn't logged in: gh auth login"
  elif is_published "$version"; then
    problems+="
- $version is published, and a published release never changes: scripts/release.sh prepare <higher version>"
  fi
  refuse_problems
}

# sign <file> [<more options>]
sign() { codesign --force --sign "$identity" "$timestamp" "${@:2}" "$1"; }

sign_app() {
  local name options
  # The app comes last, as its signature covers the others. macOS may hold any
  # of the three with the entitlements responsible for a program in a session.
  for name in cthux-brief cthux-hook cthux-holder rlyehd; do
    options=(--options runtime --identifier "org.idesignz.cthux.$name")
    case $name in cthux-holder | rlyehd) options+=(--entitlements "$worktree/app/src-tauri/entitlements.plist") ;; esac
    sign "$app/Contents/MacOS/$name" "${options[@]}"
  done
  sign "$app" --options runtime --entitlements "$worktree/app/src-tauri/entitlements.plist"
}

# notarize <file to send> <file to staple>
notarize() {
  local answer status id tries
  answer=$(xcrun notarytool submit "$1" --keychain-profile "$notary_profile" --wait --output-format json)
  # It also ends well when Apple refuses.
  read -r status id < <(python3 -c 'import json, sys; a = json.load(sys.stdin); print(a["status"].replace(" ", "_"), a["id"])' <<<"$answer")
  if [ "$status" != Accepted ]; then
    xcrun notarytool log "$id" --keychain-profile "$notary_profile" >&2 || true
    die "Apple didn't accept $(basename "$1"): $status"
  fi
  # The ticket can take a moment to be there.
  for tries in 1 2 3 4 5 6; do
    [ "$tries" = 1 ] || sleep 10
    if xcrun stapler staple "$2"; then return; fi
  done
  die "Apple accepted $(basename "$1"), but its ticket couldn't be stapled"
}

pack() {
  mkdir "$dir/content"
  ditto "$app" "$dir/content/cthux.app"
  ln -s /Applications "$dir/content/Applications"
  hdiutil create -quiet -volname cthux -srcfolder "$dir/content" -format UDZO "$dir/cthux.dmg"
  rm -rf "$dir/content"
}

# test_app <app>
test_app() {
  local shown name team first=''
  codesign --verify --deep --strict "$1"
  shown=$(plutil -extract CFBundleShortVersionString raw "$1/Contents/Info.plist")
  [ "$shown" = "$version" ] || die "the app says it is $shown, not $version"
  for name in cthux-app cthux-brief cthux-hook cthux-holder rlyehd; do
    [ -f "$1/Contents/MacOS/$name" ] || die "$name is missing in the app"
    team=$(codesign -dv "$1/Contents/MacOS/$name" 2>&1 | sed -n 's/^TeamIdentifier=//p')
    first=${first:-$team}
    [ "$team" = "$first" ] || die "$name is signed by $team, the app by $first"
  done
  [ -s "$1/Contents/Resources/licenses.txt" ] || die "licenses.txt is missing in the app"
  if [ -z "$local" ]; then
    spctl -a -vv -t exec "$1"
    xcrun stapler validate "$1"
  fi
}

# As somebody gets it who downloaded it.
test_dmg() {
  local copy=$dir/downloaded.dmg
  cp "$dir/cthux.dmg" "$copy"
  xattr -w com.apple.quarantine "0083;00000000;Safari;" "$copy"
  mkdir -p "$mount"
  hdiutil attach -quiet -nobrowse -readonly -mountpoint "$mount" "$copy"
  test_app "$mount/cthux.app"
  if [ -z "$local" ]; then
    spctl -a -vv -t open --context context:primary-signature "$copy"
    xcrun stapler validate "$copy"
  fi
  unmount
  rm "$copy"
}

# make_feed <key> <password> <public key> <notes file> <address of the archive> <folder of the archive>
make_feed() {
  (
    export TAURI_SIGNING_PRIVATE_KEY_PATH="$1" TAURI_SIGNING_PRIVATE_KEY_PASSWORD="$2"
    sign_update "$6/cthux.app.tar.gz" "$version" "$tauri"
  )
  rm -rf "$dir/key"
  signed_by "$6/cthux.app.tar.gz.sig" "$3" ||
    die "the update is signed with another key than the one the app knows: nobody could install it"
  write_feed "$version" "$4" "$6/cthux.app.tar.gz.sig" "$5" "$6/latest.json"
}

# The signature and the feed for the archive.
sign_the_update() {
  local key=$update_key password='' public notes=$worktree/docs/releases/$version.md
  if [ -n "$local" ]; then
    # Nothing of it is uploaded, so the app needn't know the key.
    throwaway_key "$dir/key" "$tauri"
    key=$dir/key/key
    public=$(cat "$key.pub")
  else
    password=$(keychain_password) || die "can't read the password of the key from the keychain"
    public=$(public_key "$commit")
  fi
  # Only --local builds a version without notes.
  [ -f "$notes" ] || notes=/dev/null
  make_feed "$key" "$password" "$public" "$notes" "$(archive_address "$version")" "$dir"
}

# test_update <folder of the archive>
test_update() {
  local hidden
  # macOS's tar hides these when it unpacks. cthux writes them out, which breaks the app's signature.
  hidden=$(python3 -I -c 'import sys, tarfile
for name in tarfile.open(sys.argv[1]).getnames():
    if name.rsplit("/", 1)[-1].startswith("._"):
        print(name)' "$1/cthux.app.tar.gz")
  [ -z "$hidden" ] || die "the archive has ._ files, which would break the app's signature:
$hidden"
  mkdir "$dir/unpacked"
  tar -xzf "$1/cthux.app.tar.gz" -C "$dir/unpacked"
  test_app "$dir/unpacked/cthux.app"
  rm -rf "$dir/unpacked"
}

upload() {
  local drafts files=() name
  for name in "${assets[@]}"; do files+=("$dir/$name"); done
  # Somebody can have published it meanwhile.
  ! is_published "$version" || die "$version is published by now"
  drafts=$(releases true) || die "can't read the releases of $repo"
  if grep -qxF "$version" <<<"$drafts"; then gh release delete "v$version" --repo "$repo" --yes; fi
  if ! gh release create "v$version" --repo "$repo" --draft --target "$commit" --title "cthux $version" \
    --notes-file "$worktree/docs/releases/$version.md" "${files[@]}"; then
    # What is there of it would look complete.
    gh release delete "v$version" --repo "$repo" --yes >/dev/null 2>&1 || true
    die "the upload failed"
  fi
}

# build_app [<second configuration>]: builds what is in the worktree, signs it and,
# without `local`, has Apple notarize it. Sets `app` and `tauri`.
build_app() {
  step "build"
  # shellcheck disable=SC2016
  CARGO_TARGET_DIR=$worktree/target lockf -k /private/tmp/cthux-check.lock bash -c '
    set -euo pipefail
    [ ! -f "$HOME/.cargo/env" ] || . "$HOME/.cargo/env"
    cd "$1"
    npm --prefix app ci --no-audit --no-fund
    cd app
    scripts/copy-sidecars.sh
    node_modules/.bin/tauri build --bundles app --config src-tauri/tauri.bundle.conf.json ${2:+--config "$2"}
  ' build "$worktree" "${1:-}"
  app=$worktree/target/release/bundle/macos/cthux.app
  tauri=$worktree/app/node_modules/.bin/tauri

  step "sign"
  sign_app
  if [ -z "$local" ]; then
    step "notarize the app"
    ditto -c -k --keepParent "$app" "$dir/cthux.zip"
    notarize "$dir/cthux.zip" "$app"
    rm "$dir/cthux.zip"
  fi
}

build() {
  local local=$1 commit version dir app tauri identity=- timestamp=--timestamp=none
  git fetch -q origin
  commit=$(git rev-parse 'refs/remotes/origin/main^{commit}')
  version=$(version_at "$commit")
  [ -n "$version" ] || die "Cargo.toml on origin/main has no version"
  dir=$out/${local:-$version}
  # Before anything is removed: the last build may be a draft that is fine.
  if [ -z "$local" ]; then
    timestamp=--timestamp
    check_ready
  fi
  mount=$dir/mount
  unmount
  rm -rf "$dir"
  mkdir -p "$dir"

  echo "cthux $version, from ${commit:0:7} of origin/main"
  fresh_worktree "$commit"
  step "check"
  clone_build_output "$main" "$worktree"
  (cd "$worktree" && scripts/check.sh)

  build_app
  step "pack the DMG"
  pack
  sign "$dir/cthux.dmg"
  if [ -z "$local" ]; then
    step "notarize the DMG"
    notarize "$dir/cthux.dmg" "$dir/cthux.dmg"
  fi
  step "test the DMG"
  test_dmg
  step "pack the update"
  pack_update "$app" "$dir"
  step "sign the update"
  sign_the_update
  step "test the update"
  test_update "$dir"

  if [ -n "$local" ]; then
    echo "Only for this Mac, not for others: $dir/cthux.dmg"
    return
  fi
  step "upload"
  upload
  { echo "commit=$commit" && sums "$dir"; } >"$dir/built"
  echo "The draft of $version is on GitHub. Try it before you publish it; docs/releases/README.md says how."
}

# Two builds that are a release but for their feed: the first one can update to the
# second from a server on this Mac.
trial() {
  local branch=$1 ref=refs/remotes/origin/main local='' commit version higher dir app tauri identity timestamp=--timestamp
  local problems='' problem=$out/problem address=http://127.0.0.1:$trial_port public
  if [ -z "$branch" ]; then git fetch -q origin; else ref=refs/heads/$branch; fi
  commit=$(git rev-parse -q --verify "$ref^{commit}") || die "there is no local branch $branch"
  version=$(version_at "$commit")
  [ -n "$version" ] || die "Cargo.toml of ${branch:-origin/main} has no version"
  higher=${version%.*}.$((${version##*.} + 1))
  check_apple
  refuse_problems
  own_tauri || die "the Tauri CLI, which makes the trial's key, can't be installed: npm --prefix app ci"
  dir=$out/trial.part
  rm -rf "$out/trial" "$dir"

  echo "A trial with ${branch:-origin/main}, ${commit:0:7}: cthux $version and its update to $higher."
  echo "check.sh is skipped."
  unfinished=$dir
  step "make a worktree"
  fresh_worktree "$commit"
  # Before the builds, so that a compiler that fails costs nothing.
  step "make the server"
  mkdir -p "$dir/update"
  cc -O -Wall -Werror "$here/lib/update-server.c" -o "$dir/update-server"
  clone_build_output "$main" "$worktree"
  step "make a key"
  throwaway_key "$dir/key" "$tauri"
  public=$(cat "$dir/key/key.pub")
  jq -n --arg feed "$address/latest.json" --arg pubkey "$public" \
    '{plugins: {updater: {endpoints: [$feed], pubkey: $pubkey, dangerousInsecureTransportProtocol: true}}}' >"$dir/trial.conf.json"

  build_app "$dir/trial.conf.json"
  ditto "$app" "$dir/cthux.app"
  step "test the app"
  test_app "$dir/cthux.app"

  step "raise the version"
  version=$higher
  set_version "$version"
  build_app "$dir/trial.conf.json"
  step "pack the update"
  pack_update "$app" "$dir/update"
  step "sign the update"
  echo "This is a trial of cthux's update. It comes from this Mac, not from GitHub." >"$dir/notes"
  make_feed "$dir/key/key" '' "$public" "$dir/notes" "$address/cthux.app.tar.gz" "$dir/update"
  rm "$dir/update/cthux.app.tar.gz.sig" "$dir/notes" "$dir/trial.conf.json"
  step "test the update"
  test_update "$dir/update"

  write_serve_command "$dir/serve.command"
  # Another user account tries it.
  chmod -R go+rX "$dir"
  mv "$dir" "$out/trial"
  unfinished=''
  echo "The trial is in $out/trial. docs/releases/README.md, Trying an update, says what to do with it."
}

# write_serve_command <file>: a script that a double click starts.
write_serve_command() {
  cat >"$1" <<END
#!/bin/bash
cd "\$(dirname "\$0")" || exit 1
echo "This gives the trial's cthux its update, on this Mac only."
echo "Leave this window open while you try it. Ctrl-C ends it."
exec ./update-server update $trial_port
END
  chmod +x "$1"
}

# What `built` notes about a folder with the release's files.
sums() { (cd "$1" && shasum -a 256 "${assets[@]}"); }

# The newest version that was built here.
newest_built() {
  local file
  for file in "$out"/*.*.*/built; do
    [ ! -f "$file" ] || basename "$(dirname "$file")"
  done | sort -V | tail -1
}

# served <folder to load into>: whether the public addresses give what was built.
# Sets `missing` to the first one that doesn't.
served() {
  local address name
  for address in "$download" "$feed" "$(archive_address "$version")"; do
    name=${address##*/}
    rm -f "$1/$name"
    if ! curl -fsSL --max-time 120 -o "$1/$name" "$address" ||
      [ "$(cd "$1" && shasum -a 256 "$name")" != "$(grep "  $name\$" "$dir/built")" ]; then
      missing=$address
      return 1
    fi
  done
}

publish() {
  local version=$1 dir drafts commit target answer='' tries name patterns=() missing=''
  version=${version:-$(newest_built)}
  dir=$out/$version
  [ -n "$version" ] && [ -f "$dir/built" ] || die "${version:-nothing} isn't built here: scripts/release.sh build"
  commit=$(sed -n 's/^commit=//p' "$dir/built")
  ! is_published "$version" || die "$version is published already"
  drafts=$(releases true) || die "can't read the releases of $repo"
  grep -qxF "$version" <<<"$drafts" || die "$version has no draft on GitHub: scripts/release.sh build"
  target=$(gh release view "v$version" --repo "$repo" --json targetCommitish --jq .targetCommitish)
  [ "$target" = "$commit" ] || die "the draft is for another commit ($target) than the build ($commit)"
  rm -rf "$dir/from-github"
  mkdir "$dir/from-github"
  for name in "${assets[@]}"; do patterns+=(--pattern "$name"); done
  gh release download "v$version" --repo "$repo" "${patterns[@]}" --dir "$dir/from-github"
  [ "$(sums "$dir/from-github")" = "$(sed 1d "$dir/built")" ] || die "what the draft has isn't what was built"

  echo "cthux $version, from ${commit:0:7}:"
  git show "$commit:docs/releases/$version.md"
  echo
  echo "Type $version to publish it:"
  read -r answer || true
  [ "$answer" = "$version" ] || die "Nothing is published."
  gh release edit "v$version" --repo "$repo" --draft=false --latest

  if [ "$(gh repo view "$repo" --json visibility --jq .visibility)" != PUBLIC ]; then
    echo "$version is published. The repository is private, so nobody else can load it yet."
    return
  fi
  # GitHub can take a moment.
  for tries in 1 2 3 4 5 6; do
    [ "$tries" = 1 ] || sleep 5
    if served "$dir/from-github"; then
      echo "$version is published: $download gives it to everybody, and installed copies are offered the update."
      return
    fi
  done
  die "$version is published, but $missing doesn't give its file"
}

case ${1:-} in
  publish) [ $# -le 2 ] || usage; publish "${2:-}" ;;
  build)
    case $#:${2:-} in
      1:) build '' ;;
      2:--local) build local ;;
      *) usage ;;
    esac
    ;;
  prepare) [ $# -eq 2 ] || usage; prepare "$2" ;;
  trial) [ $# -le 2 ] || usage; trial "${2:-}" ;;
  *) usage ;;
esac
