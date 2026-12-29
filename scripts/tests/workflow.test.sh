#!/usr/bin/env bash
# The git hooks, worktree.sh and signoff.sh, in temporary repositories with a
# local origin. No network and no real build; its processes are all its own.
set -Eeuo pipefail
trap 'echo "FAIL line $LINENO: $BASH_COMMAND" >&2' ERR
repo=$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd -P)
# Short, as sockets have to fit below it.
tmp=$(mktemp -d /private/tmp/cxw.XXXXXX)
# `pid start-time` of the shells in the made-up sessions: their program is /bin/sh.
shells=()

started_at() { ps -p "$1" -o lstart= 2>/dev/null || true; }
program_of() { lsof -w -a -p "$1" -d txt -Fn 2>/dev/null | awk '/^n/ && !found { found = 1; print substr($0, 2) }' || true; }

# A noted pid can be another program's by now, even one of the user's.
cleanup() {
  local pid program shell
  trap - ERR
  for shell in ${shells[@]+"${shells[@]}"}; do
    pid=${shell%% *}
    if [ "$(started_at "$pid")" = "${shell#* }" ]; then kill "$pid" 2>/dev/null || true; fi
  done
  ps -axww -o pid=,comm= | while read -r pid program; do
    case $program in "$tmp"/*) ;; *) continue ;; esac
    case $(program_of "$pid") in "$tmp"/*) kill "$pid" 2>/dev/null || true ;; esac
  done
  rm -rf "$tmp"
}
trap cleanup EXIT

while read -r v; do unset "$v"; done < <(env | sed -n 's/^\(GIT_[A-Z_]*\)=.*/\1/p')
export HOME=$tmp/home GIT_CONFIG_GLOBAL=$tmp/gitconfig GIT_CONFIG_NOSYSTEM=1 PATH="$tmp/bin:$PATH"
mkdir -p "$HOME" "$tmp/bin"
git config --file "$GIT_CONFIG_GLOBAL" user.name Test
git config --file "$GIT_CONFIG_GLOBAL" user.email test@example.com
git config --file "$GIT_CONFIG_GLOBAL" init.defaultBranch main
git config --file "$GIT_CONFIG_GLOBAL" advice.detachedHead false

count=0
pass() {
  count=$((count + 1))
  echo "ok   $1"
}
fail() {
  echo "FAIL $1" >&2
  [ ! -f "$tmp/out" ] || sed 's/^/     /' "$tmp/out" >&2
  exit 1
}
ok() {
  local what=$1
  shift
  "$@" >"$tmp/out" 2>&1 || fail "$what"
  pass "$what"
}
# refused <what> <text in the message> <command…>
refused() {
  local what=$1 text=$2
  shift 2
  if "$@" >"$tmp/out" 2>&1; then fail "$what: it went through"; fi
  grep -qF -- "$text" "$tmp/out" || fail "$what: no '$text' in the message"
  pass "$what"
}
not() { ! "$@"; }
# wait_for <what> <command…>: until it succeeds; long, as the Mac may be busy.
wait_for() {
  local what=$1 tries=300
  shift
  until "$@"; do
    [ "$tries" -gt 0 ] || fail "timed out waiting for $what"
    tries=$((tries - 1))
    sleep 0.1
  done
}
says() { grep -qF -- "$1" "$tmp/out" || fail "it doesn't say '$1'"; }

# --- the stand-ins -----------------------------------------------------------

cc -o "$tmp/fake" "$repo/scripts/tests/fake-program.c"

cat >"$tmp/bin/lockf" <<'SH'
#!/bin/bash
shift 2 # -k <file>
exec "$@"
SH
cat >"$tmp/bin/gh" <<'SH'
#!/bin/bash
# pr view <branch> --json …: state, base and head commit
cat "$(dirname "$0")/../pr" 2>/dev/null
SH
cat >"$tmp/bin/open" <<'SH'
#!/bin/bash
app=${!#}
main=$(plutil -extract CFBundleExecutable raw "$app/Contents/Info.plist")
"$app/Contents/MacOS/$main" >/dev/null 2>&1 &
SH
# As if there was no entry.
cat >"$tmp/bin/security" <<SH
#!/bin/bash
echo "\$*" >>"$tmp/security"
exit 44
SH
chmod +x "$tmp/bin/"*

# A repository with this checkout's scripts and hooks and a made-up app.
seed=$tmp/seed
mkdir -p "$seed/app/src-tauri" "$seed/app/scripts" "$seed/e2e"
cp -R "$repo/scripts" "$repo/.githooks" "$repo/.gitignore" "$seed"
cp "$repo/app/.gitignore" "$seed/app"
cp "$repo/app/src-tauri/.gitignore" "$seed/app/src-tauri"
cp "$repo/app/src-tauri/"tauri*.conf.json "$seed/app/src-tauri"
echo '{}' >"$seed/app/package-lock.json"
echo '{}' >"$seed/e2e/package-lock.json"
echo one >"$seed/file"
echo 'version = "0.1.0"' >"$seed/Cargo.toml"
cat >"$seed/app/scripts/copy-sidecars.sh" <<'SH'
#!/bin/bash
[ "$1" = --debug ]
SH
chmod +x "$seed/app/scripts/copy-sidecars.sh"
cat >"$tmp/tauri" <<SH
#!/bin/bash
set -e
# The signer, with minisign's layout: the algorithm and the key's ID, in base64 twice.
minisign() { printf 'untrusted comment: x\\n%s\\n' "\$(printf '%s%srest' "\$1" "\$2" | base64)" | base64 | tr -d '\\n'; }
if [ "\$1 \$2" = "signer generate" ]; then
  to=\${!#}
  echo THROWAWY >"\$to"
  minisign Ed THROWAWY >"\$to.pub"
  exit
fi
if [ "\$1 \$2 \$3" = "signer sign --app-version" ]; then
  [ -z "\${TAURI_SIGNING_PRIVATE_KEY_PASSWORD?}" ]
  echo "\$4" >"$tmp/signed-version"
  minisign ED "\$(cat "\$TAURI_SIGNING_PRIVATE_KEY_PATH")" >"\$5.sig"
  exit
fi
conf=\${!#}
version=\$(sed -n 's/^version = "\\(.*\\)"/\\1/p' ../Cargo.toml)
echo "\$version" >>"$tmp/builds"
app="\$CARGO_TARGET_DIR/debug/bundle/macos/\$(plutil -extract productName raw "\$conf").app/Contents"
mkdir -p "\$app/MacOS"
touch "\$CARGO_TARGET_DIR/debug/cthux-brief"
cp "$tmp/fake" "\$app/MacOS/cthux-app"
cp "$tmp/fake" "\$app/MacOS/rlyehd"
cp "\$PWD/../file" "\$app/file"
[ ! -e "\$PWD/../new" ] || cp "\$PWD/../new" "\$app/new"
echo "\$version" >"\$app/version"
cp "\$conf" "\$app/conf.json"
plutil -create xml1 "\$app/Info.plist"
plutil -insert CFBundleExecutable -string cthux-app "\$app/Info.plist"
[ "\$(cat "$tmp/fails-version" 2>/dev/null)" != "\$version" ]
[ ! -e "$tmp/tauri-fails" ]
SH
chmod +x "$tmp/tauri"
git -C "$seed" init -q
git -C "$seed" add -A
git -C "$seed" commit -qm one

# fresh <name>: a bare origin and a clone $main with the hooks on and some
# build output; $other is somebody else's clone.
fresh() {
  origin=$tmp/$1.git main=$tmp/$1 other=$tmp/$1-other
  git clone -q --bare "$seed" "$origin"
  git clone -q "$origin" "$main"
  git clone -q "$origin" "$other"
  git -C "$main" config core.hooksPath .githooks
  mkdir -p "$main/app/node_modules/.bin" "$main/e2e/node_modules" "$main/target/debug"
  cp "$tmp/tauri" "$main/app/node_modules/.bin/tauri"
  echo '{}' >"$main/app/node_modules/.package-lock.json"
  echo '{}' >"$main/e2e/node_modules/.package-lock.json"
  echo built >"$main/target/debug/output"
  cd "$main"
}
# commit <folder> <file> <text>
commit() {
  echo "$3" >"$1/$2"
  git -C "$1" add "$2"
  git -C "$1" -c core.hooksPath=/dev/null commit -qm "$2: $3"
}
push_other() {
  commit "$other" "$1" "$2"
  git -C "$other" push -q origin main
}
is_at() { [ "$(git rev-parse "$1")" = "$(git rev-parse "$2")" ]; }

echo "# hooks"
fresh hooks
start=$(git rev-parse main)
echo two >file
refused "a commit on main" "refused" git commit -qam two
says "gh pr create"
is_at main "$start" || fail "main moved"
ok "taking the change to a branch" git switch -q -c work
ok "a commit on another branch" git commit -qam two
ok "back to main" git switch -q main
refused "a fast-forward merge of a branch into main" "refused" git merge -q --ff-only work
git reset -q --hard main
refused "a merge commit on main" "refused" git merge -q --no-ff --no-edit work
git reset -q --hard main
refused "a reset of main to a branch" "refused" git reset -q --hard work
git reset -q --hard main
git switch -q --detach
refused "moving main with git branch -f" "refused" git branch -f main work
refused "deleting main" "refused" git branch -D main
refused "renaming main" "" git branch -m main old
is_at main "$start" || fail "main moved"
git switch -q main
push_other new three
ok "git pull --ff-only" git pull -q --ff-only
is_at main origin/main || fail "main isn't at origin/main"
ok "a reset to an older commit of origin/main" git reset -q --hard "$start"
git fetch -q
ok "git merge --ff-only origin/main" git merge -q --ff-only origin/main
ok "git gc" git gc -q --prune=now
ok "git pack-refs" git pack-refs --all
is_at main origin/main || fail "main moved"
commit "$main" ahead ahead
ok "git pack-refs while main is ahead" git pack-refs --all
ok "git gc while main is ahead" git gc -q --prune=now
git switch -q --detach
for state in packed "packed and loose" loose; do
  refused "deleting main ($state)" "refused" git branch -D main
  refused "deleting main by update-ref ($state)" "refused" git update-ref -d refs/heads/main "$(git rev-parse main)"
  refused "renaming main ($state)" "" git branch -m main old
  [ "$(git rev-parse main)" = "$(git rev-parse HEAD)" ] || fail "main is gone"
  case $state in
    packed) git -c core.hooksPath=/dev/null update-ref refs/heads/main HEAD~1 && git -c core.hooksPath=/dev/null update-ref refs/heads/main HEAD ;;
    *loose) sed -i '' '/refs\/heads\/main$/d' .git/packed-refs ;;
  esac
done
git -c core.hooksPath=/dev/null switch -q main
git -c core.hooksPath=/dev/null reset -q --hard origin/main
git switch -q work
git merge -q --no-edit origin/main
refused "a push of a branch to main" "refused to push to main" git push -q origin work:main
refused "deleting main on the remote" "refused to push to main" git push -q origin :main
refused "a push of main among others" "refused to push to main" git push -q origin work work:main
ok "a push of a branch" git push -q origin work
ok "a tag" git tag v1
ok "a branch, renamed and deleted" bash -c 'git branch a && git branch -m a b && git branch -D b'
git switch -q main
mkdir -p sub
echo x >file
refused "a commit on main from a subfolder" "refused" git -C sub commit -qam x
git reset -q --hard
git worktree add -q "$tmp/linked" work
refused "moving main from another worktree" "refused" git -C "$tmp/linked" update-ref refs/heads/main work
says "git fetch origin, then git merge --ff-only origin/main"
git update-ref -d refs/remotes/origin/main
refused "a commit on main without an origin/main" "there is none here yet" git commit -q --allow-empty -m x

echo "# worktree.sh new"
fresh new
git config --unset core.hooksPath
touch -t 202001010000 app/package-lock.json e2e/package-lock.json
ok "new" scripts/worktree.sh new 7 some-slug
wt=$main/.claude/worktrees/gh-7-some-slug
[ "$(tail -1 "$tmp/out")" = "$wt" ] || fail "the path isn't the last line"
[ "$(git -C "$wt" branch --show-current)" = workspace/gh-7-some-slug ] || fail "wrong branch"
[ "$(git config core.hooksPath)" = .githooks ] || fail "the hooks aren't on"
[ "$(cat "$wt/target/debug/output")" = built ] || fail "no build output"
[ -x "$wt/app/node_modules/.bin/tauri" ] || fail "no node_modules"
[ ! "$wt/app/package-lock.json" -nt "$wt/app/node_modules/.package-lock.json" ] || fail "node_modules would be installed again"
[ -f "$wt/e2e/node_modules/.package-lock.json" ] && [ ! "$wt/e2e/package-lock.json" -nt "$wt/e2e/node_modules/.package-lock.json" ] || fail "e2e/node_modules would be installed again"
[ -z "$(git config branch.workspace/gh-7-some-slug.merge || true)" ] || fail "the branch follows origin/main"
[ "$(git branch --show-current)" = main ] || fail "the main checkout changed its branch"
[ -z "$(git status --porcelain)" ] || fail "worktrees show up in git status"
pass "branch, hooks, build output, main checkout"
ok "new for an issue that has a worktree" "$wt/scripts/worktree.sh" new 7 other
[ "$(tail -1 "$tmp/out")" = "$wt" ] || fail "it doesn't print the existing one"
refused "a number that is none" "must be digits" scripts/worktree.sh new x7 slug
refused "a slug with a slash" "the slug" scripts/worktree.sh new 8 a/b
refused "a slug with capitals" "the slug" scripts/worktree.sh new 8 Ab
push_other new three
ok "new from inside a worktree" bash -c 'cd "$1/app" && ../scripts/worktree.sh new 8 fetched' _ "$wt"
is_at workspace/gh-8-fetched origin/main || fail "not at the fetched origin/main"
[ -f "$main/.claude/worktrees/gh-8-fetched/new" ] || fail "it didn't fetch"
ok "new with a base" scripts/worktree.sh new 9 based workspace/gh-7-some-slug
is_at workspace/gh-9-based workspace/gh-7-some-slug || fail "wrong base"
git -c core.hooksPath=/dev/null merge -q --ff-only origin/main
commit "$main" ahead four
ok "new while local main is ahead" scripts/worktree.sh new 10 ahead
says "1 commit(s) ahead of origin/main"
is_at workspace/gh-10-ahead main || fail "not at local main"
push_other newer five
refused "new while main has diverged" "diverged" scripts/worktree.sh new 11 diverged
[ ! -e .claude/worktrees/gh-11-diverged ] || fail "a worktree was left"

alive() { kill -0 "$1" 2>/dev/null; }
program_is() { [ "$(program_of "$1")" = "$2" ]; }

echo "# worktree.sh remove"
fresh remove
scripts/worktree.sh new 7 slug >/dev/null 2>&1
wt=$main/.claude/worktrees/gh-7-slug
rm -f "$tmp/pr"
refused "remove without a worktree" "has no worktree" scripts/worktree.sh remove 8
echo x >"$wt/untracked"
refused "remove with an untracked file" "untracked" scripts/worktree.sh remove 7
rm "$wt/untracked"
echo x >"$wt/file"
refused "remove with a change" "file" scripts/worktree.sh remove 7
git -C "$wt" checkout -q file
commit "$wt" done six
refused "remove without a pull request" "done: six" scripts/worktree.sh remove 7
head=$(git -C "$wt" rev-parse HEAD)
echo "OPEN main $head" >"$tmp/pr"
refused "remove with an open pull request" "done: six" scripts/worktree.sh remove 7
echo "MERGED other $head" >"$tmp/pr"
refused "remove with a pull request merged into another branch" "done: six" scripts/worktree.sh remove 7
echo "MERGED main $head" >"$tmp/pr"
commit "$wt" later seven
refused "remove with a commit after the merge" "later: seven" scripts/worktree.sh remove 7
git -C "$wt" reset -q --hard "$head"
git -C "$wt" switch -q --detach
commit "$wt" loose eight
refused "remove with a commit on no branch" "loose: eight" scripts/worktree.sh remove 7
git -C "$wt" switch -q workspace/gh-7-slug
mkdir -p "$wt/app/dist" "$wt/e2e/test-results" "$wt/e2e/site/out" "$wt/app/src-tauri/gen/schemas" "$wt/.superpowers/sdd" "$main/.superpowers/archive/gh-7"
touch "$wt/app/dist/x" "$wt/e2e/test-results/x" "$wt/e2e/site/out/x" "$wt/.DS_Store" "$wt/app/src-tauri/gen/schemas/x" "$wt/app/notes.log"
refused "remove with an ignored file that no build makes" "app/notes.log" scripts/worktree.sh remove 7
not grep -qE 'target|node_modules|dist|e2e|gen|DS_Store|superpowers' "$tmp/out" || fail "it names build output"
rm "$wt/app/notes.log"
echo brief >"$wt/.superpowers/sdd/brief.md"
echo older >"$main/.superpowers/archive/gh-7/keep"
cp "$tmp/fake" "$tmp/worker"
(cd "$wt/app" && exec "$tmp/worker") &
disown
worker=$!
wait_for "the worker" program_is "$worker" "$tmp/worker"
refused "remove while a program works in there" "$worker worker ($wt/app)" scripts/worktree.sh remove 7
kill "$worker"
wait_for "the worker's end" not alive "$worker"
[ -d "$wt" ] || fail "a refusal removed the worktree"
ok "remove after a squash merge, from inside" bash -c 'cd "$1" && scripts/worktree.sh remove 7' _ "$wt"
[ ! -e "$wt" ] || fail "the worktree is still there"
says "$main/.superpowers/archive/gh-7-2"
[ "$(cat "$main/.superpowers/archive/gh-7-2/sdd/brief.md")" = brief ] || fail "the brief is lost"
[ "$(cat "$main/.superpowers/archive/gh-7/keep")" = older ] || fail "the older archive changed"
[ -z "$(git status --porcelain)" ] || fail "the archive shows up in git status"
pass "its .superpowers is in the archive, beside an older one"
not git rev-parse -q --verify refs/heads/workspace/gh-7-slug >/dev/null || fail "the branch is still there"
rm "$tmp/pr"
scripts/worktree.sh new 8 merged >/dev/null 2>&1
commit "$main/.claude/worktrees/gh-8-merged" merged nine
git push -q origin workspace/gh-8-merged
git -C "$other" fetch -q
git -C "$other" merge -q --no-ff --no-edit origin/workspace/gh-8-merged
git -C "$other" push -q origin main
ok "remove after a merge that is only on origin" scripts/worktree.sh remove 8

echo "# signoff.sh"
fresh signoff
root=$HOME/.local/state/cthux-signoff
# The pid of the program $1.
pid_of() { ps -axww -o pid=,comm= | awk -v p="$1" '{ pid = $1; sub(/^ *[0-9]+ /, "") } $0 == p && !found { found = 1; print pid }'; }
child_of() { ps -axww -o pid=,ppid= | awk -v p="$1" '$2 == p && !found { found = 1; print $1 }'; }
has_child() { [ -n "$(child_of "$1")" ]; }
# Starts a holder with a session, which runs command $1; sets `holder_pid` and `shell_pid`.
session() {
  "$holder" "$@" &
  disown
  holder_pid=$!
  wait_for "the session's shell" has_child "$holder_pid"
  shell_pid=$(child_of "$holder_pid")
  shells+=("$shell_pid $(started_at "$shell_pid")")
}
# No bundle may stay that has no launcher.
no_bare_bundle() {
  local plist found=''
  while read -r plist; do
    [ "$(plutil -extract CFBundleExecutable raw "$plist")" = cthux-signoff ] || found="$found $plist"
  done < <(find "$main" "$root" -path '*.app/Contents/Info.plist' 2>/dev/null)
  [ -z "$found" ] || fail "a bundle without the launcher is left:$found"
}
for n in 1 2 3; do
  scripts/worktree.sh new $n slug >/dev/null 2>&1
done
commit "$main/.claude/worktrees/gh-1-slug" file from-1
commit "$main/.claude/worktrees/gh-2-slug" two from-2
commit "$main/.claude/worktrees/gh-3-slug" file from-3
b1=workspace/gh-1-slug b2=workspace/gh-2-slug b3=workspace/gh-3-slug

refused "up in the main checkout, without a name" "--id" scripts/signoff.sh up
refused "an id with a slash" "an id may only" scripts/signoff.sh up --id ../x
refused "a state folder too long for sockets" "too long for a socket" scripts/signoff.sh up --id "$(printf 'x%.0s' {1..60})"
refused "up with an unknown branch" "no such branch" scripts/signoff.sh up $b1 workspace/gh-9-none
refused "up with a conflict" "$b3 conflicts" scripts/signoff.sh up $b1 $b2 $b3
says "file"
[ ! -e "$root/gh-1" ] && [ ! -e .claude/worktrees/signoff-gh-1 ] || fail "the conflict left something"
[ "$(git worktree list | wc -l)" -eq 4 ] || fail "the conflict left a worktree"
refs=$(git for-each-ref)
touch "$tmp/tauri-fails"
refused "up with a failing build" "" scripts/signoff.sh up $b1 $b2
no_bare_bundle
rm "$tmp/tauri-fails"
printf '#!/bin/sh\necho no compiler >&2\nexit 1\n' >"$tmp/bin/cc"
chmod +x "$tmp/bin/cc"
refused "up without a launcher" "no compiler" scripts/signoff.sh up $b1 $b2
no_bare_bundle
[ -z "$(find "$main" "$root" -name '*.app')" ] || fail "it left an app"
rm "$tmp/bin/cc"
pass "a failed build leaves no bundle that could be opened"

ok "up with two branches, not opened" scripts/signoff.sh up --no-open $b1 $b2
dir=$root/gh-1
app="$dir/cthux gh-1.app"
[ "$(cat "$app/Contents/file")" = from-1 ] || fail "not built from the branch"
[ -f .claude/worktrees/signoff-gh-1/two ] || fail "the second branch isn't in it"
[ "$(git for-each-ref)" = "$refs" ] || fail "it changed a ref"
conf=$app/Contents/conf.json
[ "$(plutil -extract identifier raw "$conf")" = org.idesignz.cthux.signoff.gh-1 ] || fail "wrong identifier"
[ "$(plutil -extract app.windows.0.title raw "$conf")" = "cthux gh-1 +1 (signoff)" ] || fail "wrong title"
[ "$(plutil -extract app.windows.0.width raw "$conf")" = 1280 ] || fail "the window lost its size"
[ -z "$(git status --porcelain)" ] || fail "it changed the checkout"
[ ! -e .claude/worktrees/signoff-gh-1/target/debug/cthux-brief ] || fail "cthux-brief is left beside rlyehd, which fails its tests"
[ -z "$(pid_of "$app/Contents/MacOS/cthux-app")" ] || fail "it was opened"
[ -z "$(find "$main" -name '*.app')" ] || fail "a bundle is left in target"
no_bare_bundle
pass "its parts, name and title"

export CTHUX_HOME=$HOME/.local/state/cthux CTHUX_SESSION_ID=abc CLAUDECODE=1
ok "up again, opened" scripts/signoff.sh up $b1 $b2
says "is open"
grep -qxF "CTHUX_HOME=$dir/state" "$dir/state/env" || fail "wrong CTHUX_HOME"
not grep -qE 'CTHUX_SESSION_ID|CLAUDE' "$dir/state/env" || fail "the session's variables got in"
pass "a clean environment"
started_app=$(pid_of "$app/Contents/MacOS/cthux-app")
rm "$dir/state/env"
"$app/Contents/MacOS/cthux-signoff" &
disown
wait_for "the app opened from a session" test -e "$dir/state/env"
grep -qxF "CTHUX_HOME=$dir/state" "$dir/state/env" || fail "opened from a session, it takes that session's cthux"
not grep -qE 'CTHUX_SESSION_ID|CLAUDE' "$dir/state/env" || fail "opened from a session, it takes its variables"
pass "opened from inside a session, it still has its own state folder"
unset CTHUX_HOME CTHUX_SESSION_ID CLAUDECODE

# A session in the build, and others that look like it but aren't.
mkdir -p "$dir/state/bin" "$HOME/.local/state/cthux/bin" "$HOME/Applications/cthux.app/Contents/MacOS" "$root/gh-10/state/bin"
holder=$dir/state/bin/cthux-holder-1
cp "$tmp/fake" "$holder"
session
strangers=()
# stranger <program file> <command…>
stranger() {
  local program=$1
  shift
  "$@" &
  disown
  strangers+=($!)
  wait_for "$program" program_is $! "$program"
}
cp "$tmp/fake" "$HOME/.local/state/cthux/bin/cthux-holder-1"
cp "$tmp/fake" "$HOME/Applications/cthux.app/Contents/MacOS/rlyehd"
cp "$tmp/fake" "$root/gh-10/state/bin/cthux-holder-1"
for program in "$HOME/.local/state/cthux/bin/cthux-holder-1" "$root/gh-10/state/bin/cthux-holder-1" \
  "$HOME/Applications/cthux.app/Contents/MacOS/rlyehd"; do
  stranger "$program" "$program"
done
stranger "$tmp/fake" "$tmp/fake" "$dir/state/rlyehd.log"
stranger "$tmp/fake" bash -c 'exec -a "$1" "$2"' _ "$holder" "$tmp/fake"

ok "status" scripts/signoff.sh status
says "gh-1: running, 1 session(s)"
says "$b2"
service_pid=$(pid_of "$app/Contents/MacOS/rlyehd")
ok "up from a worktree, over the running build" bash -c 'cd "$1" && scripts/signoff.sh up' _ "$main/.claude/worktrees/gh-1-slug"
wait_for "the old app's end" not alive "$started_app"
wait_for "the old service's end" not alive "$service_pid"
alive "$holder_pid" && alive "$shell_pid" || fail "the session ended"
pass "up again keeps its sessions"
ending=("$holder_pid" "$shell_pid")
# It says when it ignores the hang-up.
session "trap '' HUP; touch '$tmp/deaf'; i=0; while [ \$i -lt 100 ]; do sleep 1; i=\$((i + 1)); done"
wait_for "the stubborn program" test -e "$tmp/deaf"
stubborn_pid=$shell_pid
ending+=("$holder_pid")
before=$(git -C .claude/worktrees/signoff-gh-1 rev-parse HEAD)
refused "a conflict in a build that is there already" "$b3 conflicts" scripts/signoff.sh up $b1 $b3
[ "$(git -C .claude/worktrees/signoff-gh-1 rev-parse HEAD)" = "$before" ] || fail "its worktree isn't as before"
[ -z "$(git -C .claude/worktrees/signoff-gh-1 status --porcelain)" ] || fail "its worktree isn't clean"
[ -n "$(pid_of "$app/Contents/MacOS/cthux-app")" ] || fail "the running build ended"
signoff=$main/.claude/worktrees/signoff-gh-1
commit "$signoff" lost ten
refused "up over a commit made in the signoff worktree" "lost: ten" scripts/signoff.sh up $b1 $b2
refused "destroy with a commit made in the signoff worktree" "lost: ten" scripts/signoff.sh destroy gh-1
echo "MERGED main $(git rev-parse $b1)" >"$tmp/pr"
refused "removing the issue's worktree with such a commit" "lost: ten" scripts/worktree.sh remove 1
[ -d "$main/.claude/worktrees/gh-1-slug" ] && [ -f "$signoff/lost" ] || fail "a refusal removed something"
[ -n "$(pid_of "$app/Contents/MacOS/cthux-app")" ] || fail "a refusal ended the build"
git -C "$signoff" checkout -q --detach "$before"
ok "destroy" scripts/signoff.sh destroy gh-1
says "Still running after their session ended"
says "$stubborn_pid"
alive "$stubborn_pid" || fail "it ended a program in a session by itself"
for pid in "${ending[@]}"; do wait_for "the sessions' end" not alive "$pid"; done
[ -z "$(pid_of "$app/Contents/MacOS/cthux-app")$(pid_of "$app/Contents/MacOS/rlyehd")" ] || fail "the app or its service still runs"
[ ! -e "$dir" ] && [ ! -e .claude/worktrees/signoff-gh-1 ] || fail "it left files"
for pid in "${strangers[@]}"; do alive "$pid" || fail "it ended a process that isn't its own"; done
pass "destroy ends its own processes and no others"
[ "$(cat "$tmp/security" 2>/dev/null)" = "delete-generic-password -s org.idesignz.cthux.linear -a $dir/state" ] ||
  fail "it left the build's Linear key in the Keychain"
pass "destroy removes the build's Linear key"
ok "destroy again" scripts/signoff.sh destroy gh-1
scripts/signoff.sh destroy gh-10 >/dev/null 2>&1
mkdir -p "$HOME/.local/state/cthux" "$root/gh-6"
ln -s "$HOME/.local/state/cthux" "$root/gh-5"
ln -s "$HOME/.local/state/cthux" "$root/gh-6/state"
for n in 5 6; do
  refused "destroy with a linked folder ($n)" "is a symlink" scripts/signoff.sh destroy gh-$n
  refused "up with a linked folder ($n)" "is a symlink" scripts/signoff.sh up --id gh-$n $b1
done
rm -r "$root"
ln -s "$HOME/.local/state/cthux" "$root"
refused "up with a linked root" "is a symlink" scripts/signoff.sh up $b1
refused "status with a linked root" "is a symlink" scripts/signoff.sh status
rm "$root"
[ -d "$HOME/.local/state/cthux/bin" ] || fail "it followed the link"

wt=$main/.claude/worktrees/gh-2-slug
ok "up in a worktree" bash -c 'cd "$1" && scripts/signoff.sh up' _ "$wt"
service_pid=$(pid_of "$root/gh-2/cthux gh-2.app/Contents/MacOS/rlyehd")
echo "MERGED main $(git rev-parse $b2)" >"$tmp/pr"
ok "removing the worktree ends its signoff build" scripts/worktree.sh remove 2
wait_for "the service's end" not alive "$service_pid"
[ ! -e "$root" ] || fail "the build is still there"

echo "# signoff.sh up --update"
fresh update
scripts/worktree.sh new 1 slug >/dev/null 2>&1
wt=$main/.claude/worktrees/gh-1-slug
dir=$root/gh-1
app="$dir/cthux gh-1.app"
second=$main/.claude/worktrees/signoff-gh-1-update
server=$dir/update-server
echo staged >"$wt/file"
git -C "$wt" add file
echo unstaged >"$wt/file"
echo untracked >"$wt/new"
untouched() { git for-each-ref; git -C "$wt" status --porcelain; git -C "$wt" ls-files --stage; }
before=$(untouched)
no_second_source() {
  [ ! -e "$second" ] || fail "the temporary worktree is still there"
  not grep -qF "$second" <<<"$(git worktree list --porcelain)" || fail "git still knows the temporary worktree"
  [ "$(untouched)" = "$before" ] || fail "it changed the refs, the index or the files"
}
up_update() { (cd "$wt" && scripts/signoff.sh up "$@"); }
address() { sed -n 's/^CTHUX_UPDATE_URL=//p' "$dir/state/env"; }
fetch() { curl -sf --noproxy '*' --max-time 30 "$@"; }

refused "an id that ends in -update" "-update" scripts/signoff.sh up --id gh-1-update
echo 0.1.1 >"$tmp/fails-version"
refused "up --update with a failing second build" "" up_update --update
no_second_source
no_bare_bundle
[ -z "$(pid_of "$server")" ] || fail "a failed build started a server"
rm "$tmp/fails-version"
pass "a failed second build leaves no temporary worktree"

rm "$tmp/builds"
ok "up --update" up_update --update
says "the badge at the bottom"
[ "$(tr '\n' ' ' <"$tmp/builds")" = "0.1.0 0.1.1 " ] || fail "it doesn't build the version, then one patch higher"
[ "$(cat "$app/Contents/version")" = 0.1.0 ] || fail "the app isn't the lower version"
no_second_source
no_bare_bundle
[ ! -e "$dir/key" ] || fail "the key is still there"
unpacked=$tmp/unpacked
mkdir -p "$unpacked"
# As the updater does: without the archive's top folder.
tar -xzf "$dir/update/cthux.app.tar.gz" -C "$unpacked" --strip-components=1
[ "$(cat "$unpacked/Contents/version")" = 0.1.1 ] || fail "the update isn't the higher version"
for bundle in "$app" "$unpacked"; do
  [ "$(cat "$bundle/Contents/file")" = unstaged ] || fail "an uncommitted change isn't in $bundle"
  [ "$(cat "$bundle/Contents/new")" = untracked ] || fail "a new file isn't in $bundle"
  [ "$(plutil -extract CFBundleExecutable raw "$bundle/Contents/Info.plist")" = cthux-signoff ] || fail "no launcher in $bundle"
  [ "$(plutil -extract identifier raw "$bundle/Contents/conf.json")" = org.idesignz.cthux.signoff.gh-1 ] || fail "wrong identifier in $bundle"
  public=$(plutil -extract plugins.updater.pubkey raw "$bundle/Contents/conf.json")
  bash -c '. "$1"; signed_by "$2" "$(cat "$3")"' _ scripts/lib/update-files.sh \
    <(fetch "$(address)" | jq -r '.platforms["darwin-aarch64"].signature') <(echo "$public") ||
    fail "the key in $bundle doesn't fit the signature"
done
pass "two builds with the launcher, and a key that fits"
server_pid=$(pid_of "$server")
[ -n "$server_pid" ] || fail "the server doesn't run from the build's folder"
[[ $(address) == http://127.0.0.1:*/latest.json ]] || fail "the app's address is '$(address)'"
feed=$(fetch "$(address)") || fail "the server doesn't serve the feed"
[ "$(jq -r .version <<<"$feed")" = 0.1.1 ] && [ "$(cat "$tmp/signed-version")" = 0.1.1 ] || fail "wrong version in the feed"
[ "$(jq -r .notes <<<"$feed" | grep -c '^- ')" = 3 ] || fail "the notes aren't a list of three"
fetch -o "$tmp/loaded" "$(jq -r '.platforms["darwin-aarch64"].url' <<<"$feed")" || fail "the server doesn't serve the archive"
cmp -s "$tmp/loaded" "$dir/update/cthux.app.tar.gz" || fail "the archive isn't the one that was made"
ok "status" scripts/signoff.sh status
says "an update to try: 0.1.1"
pass "the server serves the update"

# What the updater does, then what it starts.
rm -rf "$app" "$dir/state/env"
mv "$unpacked" "$app"
"$tmp/bin/open" -n "$app"
wait_for "the updated app" test -e "$dir/state/env"
grep -qxF "CTHUX_HOME=$dir/state" "$dir/state/env" || fail "the updated app has another state folder"
[[ $(address) == http://127.0.0.1:* ]] || fail "the updated app has no address"
pass "the unpacked update starts with its own state folder"

ok "up --update again" up_update --update
wait_for "the old server's end" not alive "$server_pid"
[ "$(cat "$app/Contents/version")" = 0.1.0 ] || fail "it doesn't start over with the lower version"
fetch "$(address)" >/dev/null || fail "the new server doesn't serve the feed"
server_pid=$(pid_of "$server")
pass "up --update again starts over"

ok "up without --update" up_update
wait_for "the server's end" not alive "$server_pid"
[ -z "$(address)" ] || fail "the app has an address"
[ ! -e "$server" ] && [ ! -e "$dir/update" ] || fail "the update is still there"
ok "status" scripts/signoff.sh status
not grep -qF "update to try" "$tmp/out" || fail "it says there is an update"
pass "up without --update ends the server"

printf '#!/bin/bash\ncase "$*" in *update-server.c*) ;; *) exec /usr/bin/cc "$@" ;; esac\nwhile [ "$1" != -o ]; do shift; done\nprintf "#!/bin/sh\\nexit 1\\n" >"$2"\nchmod +x "$2"\n' >"$tmp/bin/cc"
chmod +x "$tmp/bin/cc"
refused "a server that doesn't come" "server didn't start" up_update --update
rm "$tmp/bin/cc"

ok "up --update with a branch, not opened" scripts/signoff.sh up --update --no-open workspace/gh-1-slug
says "the badge at the bottom"
mkdir -p "$unpacked"
tar -xzf "$dir/update/cthux.app.tar.gz" -C "$unpacked" --strip-components=1
[ "$(cat "$unpacked/Contents/file")" = one ] && [ "$(cat "$unpacked/Contents/version")" = 0.1.1 ] || fail "the update isn't the branch"
server_pid=$(pid_of "$server")
[ -n "$server_pid" ] || fail "no server"
no_second_source
# As after a restart of the Mac.
kill "$server_pid"
wait_for "the server's end" not alive "$server_pid"
ok "status without the server" scripts/signoff.sh status
says "server isn't running"
ok "up --update once more" scripts/signoff.sh up --update --no-open workspace/gh-1-slug
server_pid=$(pid_of "$server")
# As a killed run leaves it.
git worktree add -q --detach "$second" HEAD
ok "destroy" scripts/signoff.sh destroy gh-1
wait_for "the server's end" not alive "$server_pid"
no_second_source
[ ! -e "$dir" ] || fail "it left files"
git worktree add -q --detach "$second" HEAD
ok "destroy with only a temporary worktree left" scripts/signoff.sh destroy gh-1
no_second_source
pass "destroy ends the server and removes the temporary worktree"

echo "all $count passed"
