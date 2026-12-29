# shellcheck shell=bash
# Shared by worktree.sh and signoff.sh.

die() {
  echo "$(basename "$0"): $*" >&2
  exit 1
}

# git lists the main checkout first.
main_checkout() {
  git worktree list --porcelain | awk 'NR == 1 { print substr($0, 10) }'
}

# What new work starts from: origin/main, or local main while that is
# strictly ahead of it. Needs a fetch before it.
pick_base() {
  git rev-parse -q --verify "refs/remotes/origin/main^{commit}" >/dev/null || die "there is no origin/main"
  if ! git rev-parse -q --verify "refs/heads/main^{commit}" >/dev/null ||
    git merge-base --is-ancestor refs/heads/main refs/remotes/origin/main; then
    echo origin/main
  elif git merge-base --is-ancestor refs/remotes/origin/main refs/heads/main; then
    echo "Local main is $(git rev-list --count refs/remotes/origin/main..refs/heads/main) commit(s) ahead of origin/main: starting from local main." >&2
    echo main
  else
    die "local main and origin/main have diverged. Ask how to reconcile them first."
  fi
}

# Gives worktree $2 the build output of the main checkout $1, as APFS clones:
# they take no space, and cargo and npm don't start from nothing.
clone_build_output() {
  local main=$1 to=$2 jobs=() job
  if [ -d "$main/target/debug" ] && [ ! -e "$to/target/debug" ]; then
    mkdir -p "$to/target"
    cp -cRp "$main/target/debug" "$to/target/debug" &
    jobs+=($!)
  fi
  local of
  for of in app e2e; do
    if [ -d "$main/$of/node_modules" ] && [ -d "$to/$of" ] && [ ! -e "$to/$of/node_modules" ]; then
      cp -cRp "$main/$of/node_modules" "$to/$of/node_modules" &
      jobs+=($!)
    fi
  done
  for job in ${jobs[@]+"${jobs[@]}"}; do
    # A build running in the main checkout can take files away meanwhile.
    wait "$job" || echo "Not all of the build output could be cloned; the first build takes longer." >&2
  done
  # A new checkout's lockfile looks newer than node_modules, which would mean
  # an `npm ci` each time.
  local lock installed
  for of in app e2e; do
    lock=$of/package-lock.json installed=$of/node_modules/.package-lock.json
    if [ -f "$to/$installed" ] && [ ! "$main/$lock" -nt "$main/$installed" ] && cmp -s "$main/$lock" "$to/$lock"; then
      touch "$to/$installed"
    fi
  done
}
