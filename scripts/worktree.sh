#!/usr/bin/env bash
# One worktree and one branch per GitHub issue.
#   scripts/worktree.sh new <N> <slug> [base]   .claude/worktrees/gh-<N>-<slug>, branch workspace/gh-<N>-<slug>
#   scripts/worktree.sh remove <N>              after its pull request is merged
set -euo pipefail
here=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd -P)
# shellcheck source=scripts/lib/worktrees.sh
. "$here/lib/worktrees.sh"

usage() {
  sed -n '2,4s/^# \{0,1\}//p' "$0" >&2
  exit 2
}

check_number() {
  [[ $1 =~ ^[1-9][0-9]*$ ]] || die "the issue number must be digits, not '$1'"
}

# The worktree of issue $1, whatever its slug.
worktree_of() {
  # Reads to the end: with pipefail, an early exit can fail git.
  git worktree list --porcelain | awk -v p="worktree $main/.claude/worktrees/gh-$1-" 'index($0, p) == 1 && !n++ { print substr($0, 10) }'
}

new() {
  local n=$1 slug=$2 base=${3:-} path branch
  check_number "$n"
  [[ $slug =~ ^[a-z0-9-]+$ ]] || die "the slug may only have a-z, 0-9 and -, not '$slug'"
  path=$(worktree_of "$n")
  if [ -n "$path" ]; then
    echo "Issue $n has a worktree already:"
    echo "$path"
    return
  fi
  path=$main/.claude/worktrees/gh-$n-$slug
  branch=workspace/gh-$n-$slug
  [ ! -e "$path" ] || die "$path is in the way, and it is no worktree"
  git fetch -q origin
  if git rev-parse -q --verify "refs/heads/$branch" >/dev/null; then
    echo "Branch $branch exists already: using it."
    git worktree add -q "$path" "$branch"
  else
    if [ -z "$base" ]; then
      base=$(pick_base)
    fi
    git rev-parse -q --verify "$base^{commit}" >/dev/null || die "no such base: $base"
    # Without --no-track the branch would follow origin/main.
    git worktree add -q --no-track -b "$branch" "$path" "$base"
    echo "$branch starts from $base ($(git rev-parse --short "$base^{commit}"))."
  fi
  git config core.hooksPath .githooks
  clone_build_output "$main" "$path"
  echo "$path"
}

# Whether commit $1 of branch $2 is in the branch's pull request, merged into
# main. A squash merge leaves the branch's own commits out of main.
in_merged_pr() {
  local pr state base head
  pr=$(gh pr view "$2" --json state,baseRefName,headRefOid --jq '.state + " " + .baseRefName + " " + .headRefOid' 2>/dev/null) || return 1
  read -r state base head <<<"$pr"
  [ "$state" = MERGED ] && [ "$base" = main ] && [ -n "$head" ] || return 1
  [ "$1" != "$head" ] || return 0
  git cat-file -e "$head^{commit}" 2>/dev/null || git fetch -q origin "$head" 2>/dev/null || return 1
  git merge-base --is-ancestor "$1" "$head"
}

# The ignored files and folders of worktree $1 that no build makes again.
# .superpowers/ is left out: `archive` keeps it.
ignored_work() {
  local entry
  git -C "$1" status --porcelain -z --ignored=matching --untracked-files=all | while IFS= read -r -d '' entry; do
    case ${entry#'!! '} in
      target/ | node_modules/ | */node_modules/ | app/dist/ | e2e/test-results/ | e2e/site/out/ | app/src-tauri/binaries/ | app/src-tauri/gen/*) ;;
      .DS_Store | */.DS_Store | .superpowers/) ;;
      *) echo "${entry#'!! '}" ;;
    esac
  done
}

# `pid program (folder)` of what works in folder $1, without this script and
# what it was started from.
working_in() {
  local own=' ' pid=$$ all
  while [ "$pid" -gt 1 ]; do
    own="$own$pid "
    pid=$(ps -o ppid= -p "$pid" | tr -d ' ')
    [ -n "$pid" ] || break
  done
  # lsof also fails when it can't look into a single process.
  all=$(lsof -w -a -d cwd -u "$(id -u)" -Fpcn 2>/dev/null) || true
  [ -n "$all" ] || die "can't tell whether something still works in $1: lsof says nothing"
  awk -v dir="$1" -v own="$own" '
    /^p/ { pid = substr($0, 2) }
    /^c/ { program = substr($0, 2) }
    /^n/ {
      cwd = substr($0, 2)
      if ((cwd == dir || index(cwd, dir "/") == 1) && !index(own, " " pid " ")) print pid, program, "(" cwd ")"
    }' <<<"$all"
}

# Briefs, reports and ledgers aren't in git: they move to the main checkout.
archive() {
  local from=$1/.superpowers to=$main/.superpowers/archive/gh-$2 i=2
  [ -d "$from" ] || return 0
  while [ -e "$to" ] || [ -L "$to" ]; do
    to=$main/.superpowers/archive/gh-$2-$i
    i=$((i + 1))
  done
  mkdir -p "$(dirname "$to")"
  mv "$from" "$to"
  echo "Moved .superpowers to $to."
}

remove() {
  local n=$1 path branch dirty tip tips
  check_number "$n"
  path=$(worktree_of "$n")
  [ -n "$path" ] || die "issue $n has no worktree"
  branch=workspace/$(basename "$path")
  dirty=$(git -C "$path" status --porcelain --untracked-files=all)
  [ -z "$dirty" ] || die "$path has changes that aren't committed:
$dirty"
  dirty=$(ignored_work "$path")
  [ -z "$dirty" ] || die "$path has ignored files that aren't build output. Move or delete them first:
$dirty"
  dirty=$(working_in "$path")
  [ -z "$dirty" ] || die "these programs still work in $path:
$dirty"
  git fetch -q origin
  # HEAD can be elsewhere: detached, in a rebase, on another branch.
  tips=$(git -C "$path" rev-parse HEAD)
  if tip=$(git rev-parse -q --verify "refs/heads/$branch"); then
    [ "$tip" = "$tips" ] || tips="$tips $tip"
  else
    branch=
  fi
  for tip in $tips; do
    git merge-base --is-ancestor "$tip" refs/remotes/origin/main && continue
    in_merged_pr "$tip" "${branch:-$(git -C "$path" rev-parse --abbrev-ref HEAD)}" && continue
    die "these commits are neither in origin/main nor in a merged pull request:
$(git log --oneline "refs/remotes/origin/main..$tip")"
  done
  "$here/signoff.sh" destroy "gh-$n"
  archive "$path" "$n"
  git worktree remove "$path"
  [ -z "$branch" ] || git branch -q -D "$branch"
  echo "Removed $path${branch:+ and branch $branch}."
}

main=$(main_checkout)
[ -n "$main" ] || exit 1
# `remove` may run inside the worktree that goes away.
cd "$main"
case "${1:-}:$#" in
  new:3 | new:4)
    shift
    new "$@"
    ;;
  remove:2) remove "$2" ;;
  *) usage ;;
esac
