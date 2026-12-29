#!/usr/bin/env bash
# A build of a branch that runs next to the installed cthux, to try it.
#   scripts/signoff.sh up [--id <id>] [--no-open] [--update] [<branch>…]   build and open; without branches: this worktree
#   scripts/signoff.sh status
#   scripts/signoff.sh destroy [<id>]
# With --update, the build can update itself to a second one with a higher version.
#
# The installed cthux stays untouched:
# - Everything of a build is in ~/.local/state/cthux-signoff/<id>: its app, and
#   its state folder with service, sessions and sockets. The bundle's main
#   program (lib/signoff-launcher.c) sets that state folder, however it is
#   opened. Without it the app would take over the installed cthux's service,
#   so the bundle that Tauri makes doesn't stay in target/, and it is only
#   called .app again once the launcher is in it.
# - No login agent: launch_agent.rs registers one only for an app in an
#   Applications folder, and never when CTHUX_HOME is set.
# - A signal only goes to a process whose program file, as the kernel has it,
#   is inside that folder (`ours`), looked up right before each signal. The
#   programs in a session (a shell, claude) are never signalled: they get the
#   hang-up from their terminal when its holder ends.
set -euo pipefail
here=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd -P)
# shellcheck source=scripts/lib/worktrees.sh
. "$here/lib/worktrees.sh"
# shellcheck source=scripts/lib/update-files.sh
. "$here/lib/update-files.sh"

# The lock that every heavy cthux build on this Mac takes.
build_lock=/private/tmp/cthux-check.lock
max_socket_path=103

usage() {
  sed -n '2,5s/^# \{0,1\}//p' "$0" >&2
  exit 2
}

# Sets everything that follows from the id.
use_id() {
  id=$1
  [[ $id =~ ^[a-z0-9][a-z0-9-]*$ ]] || die "an id may only have a-z, 0-9 and -, not '$id'"
  # It would take another build's temporary worktree for its own.
  [[ $id != *-update ]] || die "an id mustn't end in -update"
  dir=$root/$id
  home=$dir/state
  app="$dir/cthux $id.app"
  identifier=org.idesignz.cthux.signoff.$id
  merged=$main/.claude/worktrees/signoff-$id
  update_source=$merged-update
  no_link "$dir"
  no_link "$home"
}

# A link could lead to the installed cthux's own folder.
no_link() {
  [ ! -L "$1" ] || die "$1 is a symlink; a signoff build needs a folder of its own"
}

id_of_name() {
  local name=${1#origin/}
  name=${name#workspace/}
  [[ $name =~ ^(gh-[1-9][0-9]*)(-|$) ]] && echo "${BASH_REMATCH[1]}"
}

current_id() {
  id_of_name "$(basename "$top")" || id_of_name "$(git -C "$top" rev-parse --abbrev-ref HEAD)"
}

# --- processes ---------------------------------------------------------------

# `pid program` of the build's processes. The name in `ps` can be made up, so
# it only finds candidates; `ours` decides.
processes() {
  ps -axww -o pid=,comm= | while read -r pid program; do
    case $program in "$dir"/*) if ours "$pid"; then echo "$pid $program"; fi ;; esac
  done
}

ours() {
  local program
  program=$(lsof -a -p "$1" -d txt -Fn 2>/dev/null | awk '/^n/ && !found { found = 1; print substr($0, 2) }') || true
  case $program in "$dir"/*) return 0 ;; esac
  return 1
}

# The pids of one kind: app, service, holders, server or all.
pids() {
  processes | while read -r pid program; do
    case "$1:$program" in
      all:* | app:*/Contents/MacOS/cthux-app | service:*/Contents/MacOS/rlyehd | holders:*/state/bin/cthux-holder-* | server:*/update-server)
        echo "$pid"
        ;;
    esac
  done
}

wait_gone() {
  local kind=$1 tenths=$2
  while [ -n "$(pids "$kind")" ]; do
    [ "$tenths" -gt 0 ] || return 1
    tenths=$((tenths - 1))
    sleep 0.1
  done
}

stop() {
  local kind=$1 signal pid
  for signal in TERM KILL; do
    for pid in $(pids "$kind"); do
      if ours "$pid"; then
        kill -s "$signal" "$pid" 2>/dev/null || true
      fi
    done
    if wait_gone "$kind" 50; then return; fi
  done
  die "these processes of $id don't end:
$(processes)"
}

# `pid start-time command` of everything that runs below the holders.
session_programs() {
  local holders
  holders=$(pids holders | tr '\n' ' ')
  [ -n "$holders" ] || return 0
  ps -axww -o pid=,ppid=,lstart=,command= | awk -v holders="$holders" '
    { pid[NR] = $1; parent[$1] = $2; $2 = ""; line[NR] = $0 }
    END {
      n = split(holders, h, " ")
      for (i = 1; i <= n; i++) holder[h[i]] = 1
      for (i = 1; i <= NR; i++) {
        depth = 0
        for (p = parent[pid[i]]; p > 1 && !(p in holder) && depth < 100; p = parent[p]) depth++
        if (p in holder) print line[i]
      }
    }'
}

# The lines of `session_programs` output $1 whose process is still there.
still_there() {
  local now line pid
  now=$(ps -axww -o pid=,lstart= | awk '{ $1 = $1; print }')
  while read -r line; do
    [ -n "$line" ] || continue
    line=$(awk '{ $1 = $1; print }' <<<"$line")
    pid=${line%% *}
    # pid and start time, which together name one process.
    if grep -qxF "$(cut -d ' ' -f 1-6 <<<"$line")" <<<"$now"; then echo "$pid ${line#"$(cut -d ' ' -f 1-6 <<<"$line") "}"; fi
  done <<<"$1"
}

# --- up ----------------------------------------------------------------------

# Notes the detached worktree's HEAD as signoff.sh leaves it, in git's own
# folder for that worktree, so it goes when the worktree goes.
note_head() {
  git -C "$merged" rev-parse HEAD >"$(git -C "$merged" rev-parse --absolute-git-dir)/signoff-head"
}

# Nothing refers to a commit made in the detached worktree: the next `up` or
# `destroy` would lose it.
check_merged() {
  local changes noted
  changes=$(git -C "$merged" status --porcelain)
  [ -z "$changes" ] || die "$merged has changes that aren't committed. Take them to their branch first:
$changes"
  noted=$(cat "$(git -C "$merged" rev-parse --absolute-git-dir)/signoff-head" 2>/dev/null) || noted=
  [ -n "$noted" ] || noted=$(git rev-parse refs/remotes/origin/main)
  [ "$(git -C "$merged" rev-parse HEAD)" = "$noted" ] || die "$merged isn't as signoff.sh left it. Commits made there:
$(git -C "$merged" log --oneline "$noted..HEAD")
Keep them with: git -C '$merged' branch <name>
Then go back:   git -C '$merged' checkout --detach $noted"
}

# Merges the branches into a detached worktree; sets `source`.
merge_branches() {
  local base made='' before='' b commit commits=() out files i
  git fetch -q origin
  base=$(pick_base)
  for b in "$@"; do
    commit=$(git rev-parse -q --verify "refs/heads/$b^{commit}" || git rev-parse -q --verify "refs/remotes/origin/$b^{commit}" ||
      git rev-parse -q --verify "$b^{commit}") || die "no such branch: $b"
    commits+=("$commit")
  done
  if grep -qxF "worktree $merged" <<<"$(git worktree list --porcelain)"; then
    check_merged
    before=$(git -C "$merged" rev-parse HEAD)
    git -C "$merged" checkout -q --detach "$base"
  else
    [ ! -e "$merged" ] || die "$merged is in the way, and it is no worktree"
    git worktree add -q --detach "$merged" "$base"
    made=1
  fi
  note_head
  parts="$base $(git rev-parse --short "$base")"
  i=0
  for b in "$@"; do
    if ! out=$(git -C "$merged" -c commit.gpgsign=false merge --no-ff --no-edit -m "signoff: $b" "${commits[$i]}" 2>&1); then
      files=$(git -C "$merged" diff --name-only --diff-filter=U)
      if [ -n "$made" ]; then
        git worktree remove --force "$merged"
      else
        git -C "$merged" merge --abort 2>/dev/null || true
        git -C "$merged" checkout -q --detach "$before"
        note_head
      fi
      if [ -n "$files" ]; then die "$b conflicts with what is merged before it ($parts), in:
$files"; fi
      die "can't merge $b:
$out"
    fi
    note_head
    parts="$parts + $b $(git rev-parse --short "${commits[$i]}")"
    i=$((i + 1))
  done
  clone_build_output "$main" "$merged"
  source=$merged
}

# The part of the Tauri configuration that differs. `windows` is a list, which
# Tauri replaces as a whole. $1 is the public key of the update, or empty.
write_config() {
  python3 - "$source/app/src-tauri" "$dir/tauri.conf.json" "cthux $id" "$identifier" "$title" "$1" <<'PY'
import json, sys
src, out, product, identifier, title, pubkey = sys.argv[1:]
conf = json.load(open(f"{src}/tauri.bundle.conf.json"))
windows = json.load(open(f"{src}/tauri.conf.json"))["app"]["windows"]
for w in windows:
    w["title"] = title
conf.update(productName=product, identifier=identifier, app={"windows": windows})
if pubkey:
    conf["plugins"] = {"updater": {"pubkey": pubkey}}
json.dump(conf, open(out, "w"), indent=2)
PY
}

# In app/.
install_modules() {
  if [ ! -f node_modules/.package-lock.json ] || [ package-lock.json -nt node_modules/.package-lock.json ]; then
    npm ci --no-audit --no-fund
  fi
}
export -f install_modules

# build <source> <folder for the bundle>
build() {
  local source=$1
  echo "Building $source (waits while another cthux build has the lock) …"
  # A debug build bundles the frontend like a release one, in a fraction of the time.
  # shellcheck disable=SC2016
  CARGO_TARGET_DIR=$source/target lockf -k "$build_lock" bash -c '
    set -euo pipefail
    [ -f "$HOME/.cargo/env" ] && . "$HOME/.cargo/env"
    # Tauri puts the sidecars next to the built rlyehd. With cthux-brief there,
    # tests that count on its absence fail.
    # The bundle has no launcher yet, so it must not stay either.
    built="$CARGO_TARGET_DIR/debug/bundle/macos/$3.app"
    trap '"'"'rm -rf "$CARGO_TARGET_DIR/debug/cthux-brief" "$built"'"'"' EXIT
    cd "$1/app"
    install_modules
    scripts/copy-sidecars.sh --debug
    node_modules/.bin/tauri build --debug --bundles app --config "$2"
    rm -rf "$4"
    mv "$built" "$4"
  ' build "$source" "$dir/tauri.conf.json" "cthux $id" "$2"
}

# add_launcher <bundle> <address of the update, or empty>: makes the launcher
# the bundle's main program.
add_launcher() {
  local new=$1 define=()
  [ -z "$2" ] || define=("-DSIGNOFF_UPDATE_URL=\"$2\"")
  cc -O -Wall -Werror "-DSIGNOFF_HOME=\"$home\"" "-DSIGNOFF_APP=\"$app/Contents/MacOS/cthux-app\"" \
    ${define[@]+"${define[@]}"} -o "$new/Contents/MacOS/cthux-signoff" "$here/lib/signoff-launcher.c"
  plutil -replace CFBundleExecutable -string cthux-signoff "$new/Contents/Info.plist"
}

# --- update ------------------------------------------------------------------

# Commits $source as it is, with what isn't committed; sets `update_commit`.
# Through an index of its own: the user's index and branch stay as they are.
snapshot() {
  local index=$dir/index tree
  # With its time, or git can miss a change made just after the index was written.
  cp -p "$(git -C "$source" rev-parse --absolute-git-dir)/index" "$index"
  GIT_INDEX_FILE=$index git -C "$source" add -A
  tree=$(GIT_INDEX_FILE=$index git -C "$source" write-tree)
  update_commit=$(git -C "$source" commit-tree -p HEAD -m 'signoff: the update' "$tree")
  rm "$index"
}

make_key() {
  # The Tauri CLI, which makes it, may not be installed yet.
  lockf -k "$build_lock" bash -c '
    set -euo pipefail
    [ -f "$HOME/.cargo/env" ] && . "$HOME/.cargo/env"
    cd "$1/app"
    install_modules
  ' modules "$source"
  rm -rf "$dir/key"
  throwaway_key "$dir/key" "$source/app/node_modules/.bin/tauri"
}

drop_update_source() {
  git worktree remove --force "$update_source" 2>/dev/null || rm -rf "$update_source"
}

# Builds $update_commit with version $higher into $dir/next.
build_update() {
  drop_update_source
  git worktree add -q --detach "$update_source" "$update_commit"
  clone_build_output "$source" "$update_source"
  # So the helper programs differ too, and the update replaces the service.
  sed -i '' "s/^version = \".*\"$/version = \"$higher\"/" "$update_source/Cargo.toml"
  build "$update_source" "$dir/next"
}

# pack_feed <address of the server>: the update's files, in $dir/update.new.
pack_feed() {
  local out=$dir/update.new
  rm -rf "$out"
  mkdir "$out"
  pack_update "$dir/next" "$out"
  (
    export TAURI_SIGNING_PRIVATE_KEY_PATH="$dir/key/key" TAURI_SIGNING_PRIVATE_KEY_PASSWORD=''
    sign_update "$out/cthux.app.tar.gz" "$higher" "$source/app/node_modules/.bin/tauri"
  )
  cat >"$dir/notes" <<END
- This is a trial of cthux's update. It comes from this Mac, not from GitHub.
- The new version has the same code as this one, with a higher version number.
- Your sessions should still be there afterwards.
END
  write_feed "$higher" "$dir/notes" "$out/cthux.app.tar.gz.sig" "$1/cthux.app.tar.gz" "$out/latest.json"
  rm -rf "$dir/key" "$dir/next" "$dir/notes" "$out/cthux.app.tar.gz.sig"
}

free_port() {
  python3 -c 'import socket; s = socket.socket(); s.bind(("127.0.0.1", 0)); print(s.getsockname()[1])'
}

start_server() {
  local log=$dir/update-server.log pid tenths=100
  # It stays when the terminal of this run closes.
  (
    trap '' HUP
    exec "$dir/update-server" "$dir/update" "$1" </dev/null >"$log" 2>&1
  ) &
  pid=$!
  disown
  until grep -qx ready "$log" 2>/dev/null; do
    if [ "$tenths" -eq 0 ] || ! kill -0 "$pid" 2>/dev/null; then die "the update's server didn't start; see $log"; fi
    tenths=$((tenths - 1))
    sleep 0.1
  done
}

# --- open --------------------------------------------------------------------

open_app() {
  local opener tenths=300
  opener=$(command -v open)
  # Nothing of the session this runs in; launchd adds the usual variables.
  env -i HOME="$HOME" PATH=/usr/bin:/bin:/usr/sbin:/sbin "$opener" -g -n "$app"
  while [ -z "$(pids app)" ] || [ -z "$(pids service)" ]; do
    [ "$tenths" -gt 0 ] || die "the app or its service didn't start; see $home/rlyehd.log"
    tenths=$((tenths - 1))
    sleep 0.1
  done
}

up() {
  local want_id='' open=1 update='' branches=() more='' title source parts socket
  local version higher='' update_commit public='' url='' address='' port
  while [ $# -gt 0 ]; do
    case $1 in
      --id) [ $# -ge 2 ] || usage; want_id=$2; shift ;;
      --no-open) open= ;;
      --update) update=1 ;;
      -*) usage ;;
      *) branches+=("$1") ;;
    esac
    shift
  done
  if [ -z "$want_id" ]; then
    if [ ${#branches[@]} -gt 0 ]; then
      want_id=$(id_of_name "${branches[0]}") || die "${branches[0]} names no issue (gh-<N>-…); give the build a name with --id"
    else
      want_id=$(current_id) || die "$top belongs to no issue (gh-<N>-…); give the build a name with --id"
    fi
  fi
  use_id "$want_id"
  [ ${#branches[@]} -le 1 ] || more=" +$((${#branches[@]} - 1))"
  title="cthux $id$more (signoff)"
  # Session ids have 8 characters. The limit counts bytes.
  socket=$home/run/00000000.sock
  [ "$(printf %s "$socket" | wc -c)" -le "$max_socket_path" ] ||
    die "$socket is too long for a socket (at most $max_socket_path bytes); use a shorter --id"
  case $dir in *[\"\\]*) die "can't build in $dir: a quote or backslash in its path" ;; esac

  if [ ${#branches[@]} -gt 0 ]; then
    merge_branches "${branches[@]}"
  else
    source=$top
    parts="$(git -C "$top" rev-parse --abbrev-ref HEAD) $(git -C "$top" rev-parse --short HEAD)"
    [ -z "$(git -C "$top" status --porcelain)" ] || parts="$parts + uncommitted changes"
  fi
  mkdir -p "$root"
  chmod 700 "$root"
  mkdir -p "$dir"
  if [ -n "$update" ]; then
    version=$(sed -n 's/^version = "\(.*\)"$/\1/p' "$source/Cargo.toml")
    [[ $version =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || die "$source/Cargo.toml has no version X.Y.Z"
    higher=${version%.*}.$((${version##*.} + 1))
    # Before the builds, so that a compiler that fails costs nothing.
    cc -O -Wall -Werror "$here/lib/update-server.c" -o "$dir/server.new"
    snapshot
    make_key
    public=$(cat "$dir/key/key.pub")
    trap drop_update_source EXIT
  fi
  write_config "$public"
  build "$source" "$dir/new"
  if [ -n "$update" ]; then
    build_update
    # Picked late: the builds take long enough for another program to take it.
    port=$(free_port)
    address=http://127.0.0.1:$port
    url=$address/latest.json
    add_launcher "$dir/next" "$url"
  fi
  add_launcher "$dir/new" "$url"
  [ -z "$update" ] || pack_feed "$address"

  # The holders go on, so its sessions are still there afterwards.
  stop app
  stop service
  stop server
  rm -rf "$app" "$dir/update" "$dir/update-server" "$dir/update-server.log"
  mv "$dir/new" "$app"
  if [ -n "$update" ]; then
    mv "$dir/update.new" "$dir/update"
    mv "$dir/server.new" "$dir/update-server"
    start_server "$port"
  fi
  printf '%s\n' "$title" >"$dir/title"
  printf '%s\n' "$parts" >"$dir/parts"

  if [ -z "$open" ]; then
    echo "Built, not opened: $app"
    echo "Open it with: open -g -n '$app'"
    say_update
    return
  fi
  open_app
  echo "\"$title\" is open, in the background."
  echo "It has: $parts"
  echo "Its sessions are its own: your cthux and its sessions aren't in it, and stay as they are."
  say_update
  echo "When you are done: scripts/signoff.sh destroy $id"
}

say_update() {
  [ -z "$higher" ] || echo "To try the update to $higher: the badge at the bottom of the window."
}

# --- status, destroy ---------------------------------------------------------

status() {
  local d state none=1
  for d in "$root"/*/; do
    [ -d "$d" ] || continue
    none=
    use_id "$(basename "$d")"
    state="not running"
    [ -z "$(pids service)" ] || state="service running, app closed"
    [ -z "$(pids app)" ] || state=running
    echo "$id: $state, $(pids holders | wc -l | tr -d ' ') session(s)"
    [ ! -f "$dir/title" ] || echo "  $(cat "$dir/title"): $(cat "$dir/parts")"
    if [ -f "$dir/update/latest.json" ]; then
      if [ -n "$(pids server)" ]; then
        echo "  an update to try: $(jq -r .version "$dir/update/latest.json")"
      else
        echo "  an update to try, but its server isn't running: up --update again"
      fi
    fi
    echo "  $dir"
  done
  [ -z "$none" ] || echo "No signoff builds."
}

destroy() {
  local programs left='' tenths=50 library=$HOME/Library
  if [ ! -e "$dir" ] && [ ! -e "$merged" ] && [ ! -e "$update_source" ]; then
    echo "No signoff build $id."
    return
  fi
  [ ! -e "$merged" ] || check_merged
  stop app
  stop service
  programs=$(session_programs)
  stop all
  while left=$(still_there "$programs") && [ -n "$left" ] && [ "$tenths" -gt 0 ]; do
    tenths=$((tenths - 1))
    sleep 0.1
  done
  [ -z "$left" ] || echo "Still running after their session ended; end them yourself if you don't need them:
$left" >&2
  rm -rf "$dir"
  # The Linear key that was entered in it; mostly there is none.
  security delete-generic-password -s org.idesignz.cthux.linear -a "$home" >/dev/null 2>&1 || true
  # What macOS keeps for an app, by its identifier.
  rm -rf "$library/WebKit/$identifier" "$library/Caches/$identifier" "$library/HTTPStorages/$identifier" \
    "$library/HTTPStorages/$identifier.binarycookies" "$library/Preferences/$identifier.plist" \
    "$library/Saved Application State/$identifier.savedState"
  [ ! -e "$merged" ] || git worktree remove "$merged"
  drop_update_source
  rmdir "$root" 2>/dev/null || true
  echo "Removed the signoff build $id."
}

top=$(git rev-parse --show-toplevel)
main=$(main_checkout)
mkdir -p "$HOME/.local/state"
root=$(cd "$HOME/.local/state" && pwd -P)/cthux-signoff
no_link "$root"
cd "$main"
case ${1:-} in
  up)
    shift
    up "$@"
    ;;
  status) [ $# -eq 1 ] || usage; status ;;
  destroy)
    [ $# -le 2 ] || usage
    want=${2:-$(current_id)} || die "$top belongs to no issue; name the build (see status)"
    use_id "$want"
    destroy
    ;;
  *) usage ;;
esac
