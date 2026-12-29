#!/usr/bin/env bash
# The full check: scripts, app and Rust side by side, then the handbook's tests
# with what those built. Each one's output comes in one piece when it is done;
# fails if one of them does.
# Takes the build lock itself: don't run it under lockf.
set -euo pipefail
[ -f "$HOME/.cargo/env" ] && . "$HOME/.cargo/env"
cd "$(dirname "$0")/.."

# The development workflow: git hooks, worktree.sh, signoff.sh, release.sh.
check_scripts() {
  scripts/tests/workflow.test.sh
  scripts/tests/release.test.sh
  if command -v shellcheck >/dev/null; then
    shellcheck -x scripts/*.sh scripts/lib/*.sh scripts/tests/*.sh scripts/handbook-server/*.sh .githooks/* app/scripts/*.sh
  else
    echo "skipped: no shellcheck, scripts not linted"
  fi
  # Needs nothing but Node.
  npm --prefix e2e run test:check
  npm --prefix e2e run check
}

# Installs when the lockfile is newer than node_modules.
install_packages() {
  if [ ! -f "$1/node_modules/.package-lock.json" ] || [ "$1/package-lock.json" -nt "$1/node_modules/.package-lock.json" ]; then
    npm --prefix "$1" ci --no-audit --no-fund
  fi
}

check_app() {
  install_packages app
  npm --prefix app run build
  npm --prefix app test
  node --test app/scripts/licenses.test.mjs
  # Fails on a licence that nobody has looked at, before a release does.
  (cd app && node scripts/licenses.mjs src-tauri/binaries/licenses.txt)
  # The Swift helper for Apple's model: type-check only. It needs swiftc and the
  # macOS 26 SDK (Xcode 26); without them it is skipped.
  local sdk
  sdk=$(xcrun --sdk macosx --show-sdk-version 2>/dev/null || true)
  if xcrun --find swiftc >/dev/null 2>&1 && [ "${sdk%%.*}" -ge 26 ] 2>/dev/null; then
    xcrun swiftc -typecheck -parse-as-library -target arm64-apple-macosx26.0 helpers/cthux-brief/main.swift
  else
    echo "skipped: no swiftc or macOS 26 SDK, helpers/cthux-brief not type-checked"
  fi
}

# Includes cthux-app (app/src-tauri is a workspace member). More threads, or
# several sessions at once, make tests time out at start-up.
check_rust() {
  RUST_TEST_THREADS=4 lockf -k /private/tmp/cthux-check.lock cargo test --workspace --no-fail-fast
}

# The real UI in a browser, against a real service. It doesn't hold the build
# lock while it runs, but it waits for this checkout's own Rust tests.
check_handbook() {
  install_packages e2e
  # Does nothing when they are there.
  (cd e2e && npx playwright install --only-shell webkit chromium)
  lockf -k /private/tmp/cthux-check.lock cargo build -p rlyehd -p cthux-holder -p cthux-hook -p cthux-test-bridge
  npm --prefix e2e run typecheck
  npm --prefix e2e run test:site
  npm --prefix e2e run site
  scripts/tests/publish.test.sh
  npm --prefix e2e test
}

logs=$(mktemp -d)
pids=()
# Each check in its own process group, so that Ctrl-C can end all of it.
set -m
stop_all() {
  local pid
  # Only what still runs: the number of a check that has ended, waited for or
  # not, can be somebody else's by now.
  for pid in $(jobs -pr); do kill -TERM -- "-$pid" 2>/dev/null || true; done
  exit 130
}
trap 'rm -rf "$logs"' EXIT
trap stop_all INT TERM
start() {
  (set -e; "check_$1") >"$logs/$1" 2>&1 </dev/null &
  pids+=($!)
}
failed=()
# finish <index> <name>
finish() {
  local result=ok
  wait "${pids[$1]}" || { result=FAILED; failed+=("$2"); }
  echo "=== $2: $result"
  cat "$logs/$2"
}
names=(scripts app rust)
for name in "${names[@]}"; do start "$name"; done
echo "Checking ${names[*]} side by side; Rust waits while another cthux build has the lock …"
for i in 0 1 2; do finish "$i" "${names[$i]}"; done
case " ${failed[*]-} " in
  *" app "* | *" rust "*) echo "=== handbook: skipped, as it needs app and rust" ;;
  *)
    start handbook
    finish 3 handbook
    ;;
esac
[ ${#failed[@]} -eq 0 ] || { echo "FAILED: ${failed[*]}"; exit 1; }
echo "All checks passed."
# What they didn't cover, where it isn't overlooked.
grep -E "no screenshots were compared|but not compared" "$logs/handbook" || true
