# Self-Update Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** cthux finds a new version, shows it in a badge, asks once, and then replaces and reopens itself.

**Architecture:** `Updates` in the Rust shell owns the state and the timing, and talks to a `Source`: the Tauri updater plugin in the app, a stand-in in the tests. The page watches the state over a channel and draws badge, question and Settings from it. `release.sh` adds the signed archive and `latest.json` to a release; `release.sh trial` and `signoff.sh up --update` make updates to try.

**Tech Stack:** Tauri 2.13, tauri-plugin-updater 2.14.1, tokio, React 19, vitest, Playwright, bash, a little C.

**Spec:** `docs/superpowers/specs/2026-12-29-self-update-design.md`

## Global Constraints

- **Starts after #194 is merged:** merge `origin/main` into the branch first. Work in the worktree of #201. One pull request.
- Feed: `https://github.com/idesignz/cthux/releases/latest/download/latest.json`. `requireSignedVersion: true`. No `createUpdaterArtifacts`.
- Checks: at start; 24 h after the last one that got an answer; looked at every 15 min by the clock; a failed one again after 1 h; 30 s limit; never two at once.
- Only a release build in an Applications folder without `CTHUX_HOME` updates itself. A debug build only with `CTHUX_UPDATE_URL`, which a release ignores.
- No permission for the plugin's own commands in `capabilities/default.json`.
- No test reaches GitHub, uses the real key, or touches the real cthux.
- UI texts exactly as in the spec. Comments only for a reason the code can't show.
- Heavy cargo runs: `RUST_TEST_THREADS=4 lockf -k /private/tmp/cthux-check.lock cargo …`.
- Commits end with `Co-Authored-By: Claude Opus 5.6 <noreply@anthropic.com>`.

## Review Focus

1. A download that takes longer than 30 seconds: it goes on. The plugin hands the check's time limit to the download. (Task 2)
2. **Cancel** in the moment the download ends: either cancelled or installed, never "cancelled" and then a restart. (Task 1)
3. The page reloads during an update: the dialog is there again, with the progress. (Task 3)
4. The clock is set back, or the Mac slept for days: the next look checks, instead of never. (Task 1)
5. Quick double click on **Update**, or a check by the clock during an update: one download, and the state isn't overwritten. (Task 1)

---

### Task 1: State and timing

**Files:**
- Create: `app/src-tauri/src/update.rs` (with its unit tests), `crates/cthux-test-bridge/src/update.rs`
- Modify: `app/src-tauri/src/lib.rs` (commands, `with_commands`, `run`), `app/src-tauri/src/launch_agent.rs`, `crates/cthux-test-bridge/src/main.rs`

**Interfaces:**
- Produces, in `update.rs`:

```rust
pub type Answer<T> = Pin<Box<dyn Future<Output = Result<T, String>> + Send>>;  // Err: a sentence for the user

pub trait Source: Send + Sync + 'static {
    fn check(&self) -> Answer<Option<Available>>;
    /// Loads and verifies what the last `check` found. `progress`: percent, None if the size isn't known.
    fn load(&self, progress: Box<dyn Fn(Option<u8>) + Send + Sync>) -> Answer<Vec<u8>>;
    fn install(&self, package: Vec<u8>) -> Answer<()>;
    fn restart(&self);
}

#[derive(Serialize, Clone, PartialEq, Debug)]
pub struct Available { pub version: String, pub notes: String }
#[serde(tag = "state", rename_all = "snake_case")]
pub enum Check { Idle, Checking, Done, Failed { why: String } }
#[serde(tag = "state", rename_all = "snake_case")]
pub enum Install { Idle, Loading { percent: Option<u8> }, Installing, Failed { why: String } }
#[derive(Serialize, Clone, PartialEq, Debug)]
pub struct UpdateState { pub current: String, pub supported: bool, pub available: Option<Available>, pub check: Check, pub install: Install }

pub struct Updates;  // used as Arc<Updates>
impl Updates {
    pub fn new(current: &str) -> Arc<Updates>;               // unsupported until `start`
    pub fn start(self: &Arc<Self>, source: Arc<dyn Source>); // supported; checks now, then by the clock
    pub fn watch(&self, on: impl Fn(UpdateState) -> bool + Send + 'static); // at once and on each change; replaces the last watcher; false ends it
    pub async fn check(self: &Arc<Self>);
    pub fn install(self: &Arc<Self>);
    pub fn cancel(&self);
}
pub fn due(now: SystemTime, answered: Option<SystemTime>, failed: Option<SystemTime>) -> bool;

pub enum Feed { Release, At(String) }
pub fn feed(in_applications: bool, own_home: bool, debug: bool, url: Option<&str>) -> Option<Feed>;
```

- `launch_agent::in_applications(exe: &Path, home: &Path) -> bool`, taken out of `must_move`, which then calls it.
- `with_commands(builder, client, updates: Arc<Updates>)`. Commands: `watch_update(on_state: Channel<UpdateState>)`, `check_for_update()`, `install_update()`, `cancel_update()`.
- The bridge's stand-in `FileSource`, on version `0.1.0` whatever the crate's is, so that pictures stay the same. It reads `<CTHUX_HOME>/update.json` at each check: missing → no update; `{"version","notes"}`; `{"error"}`. `load` reports 40 %, then waits until `<CTHUX_HOME>/update-go` exists: with the text `fail` it fails with "The download broke off.", else it goes on. `restart` writes `<CTHUX_HOME>/update-restarted`.

- [ ] **Step 1: Write the failing unit tests**, with a fake source whose answers the test releases one by one (`tokio::sync::oneshot`):

| Test | Assertions |
|---|---|
| `due_at_start_and_after_a_day` | nothing yet → true; answered 23 h 59 min ago → false; 24 h → true; 3 days → true |
| `due_an_hour_after_a_failure` | failed 59 min ago → false; 60 min → true; also when the last answer is 2 days old |
| `due_when_the_clock_was_set_back` | `answered` or `failed` in the future → true |
| `which_builds_update_themselves` | `feed(true,false,false,None)` = Release; `(true,false,false,Some("http://x"))` = Release; `(false,false,false,_)`, `(true,true,false,_)`, `(true,false,true,None)` = None; `(false,true,true,Some("http://x"))` = At("http://x") |
| `one_check_at_a_time` | two `check()` at once → the source is asked once, both return with its answer |
| `a_failed_check_keeps_what_is_known` | found 0.2.0, then a failure → `available` still 0.2.0, `check` = Failed |
| `installs_and_restarts` | states in order: Loading(None), Loading(Some(40)), Installing; `restart` called once, after `install` |
| `cancel_while_loading` | → Idle; when the load then ends, neither `install` nor `restart` is called |
| `no_cancel_while_installing` | state stays Installing, `restart` is called |
| `install_twice_loads_once` | second call while Loading → one `load` |
| `no_check_during_an_update` | `check()` while Loading → the source isn't asked |
| `a_failed_install_can_be_tried_again` | Failed{why}; `install()` → Loading again |
| `watching_starts_with_the_state` | a second watcher gets the current state at once, the first gets nothing more |

- [ ] **Step 2: Run:** `RUST_TEST_THREADS=4 lockf -k /private/tmp/cthux-check.lock cargo test -p cthux-app update`. Expected: FAIL to compile.
- [ ] **Step 3: Implement `update.rs`.** One mutex around the state. Loading → Installing happens under it and only if the state is still the Loading of this run (a run number); `cancel` acts under it and only on Loading. That settles Review Focus 2.
- [ ] **Step 4: Wire it:** the commands, `in_applications`, and the bridge's stand-in. `run()` creates `Updates::new(env!("CARGO_PKG_VERSION"))`, still without a source.
- [ ] **Step 5: Run** the tests of `cthux-app` and `cthux-test-bridge`. Expected: PASS.
- [ ] **Step 6: Commit:** `feat: cthux knows when to look for an update (#201)`

### Task 2: The updater plugin

**Files:**
- Create: `app/src-tauri/src/update_plugin.rs`, `app/src-tauri/tests/update.rs`
- Modify: `app/src-tauri/Cargo.toml` (`tauri-plugin-updater = "2.14.1"`; dev: `minisign`, `flate2`, `tar`, `tempfile`), `app/src-tauri/tauri.conf.json`, `app/src-tauri/src/lib.rs` (`run`)

**Interfaces:**
- Consumes: `Source`, `Available`, `Updates::start`, `feed`.
- Produces: `PluginSource::new(app: AppHandle<R>, endpoint: Option<Url>, exe: Option<PathBuf>)`, a `Source`. `None`: from the configuration, and the running program.
- `tauri.conf.json`: `"plugins": {"updater": {"endpoints": [<feed>], "pubkey": "PLACEHOLDER", "requireSignedVersion": true}}`. Task 4 checks for exactly this placeholder.

- [ ] **Step 1: Write the failing integration tests.** Each has a temporary `Applications/cthux.app/Contents/MacOS/cthux-app` with the text `old`, a server on `127.0.0.1:0`, a key pair made in the test, and an archive with the text `new`, signed with the trusted comment `timestamp:1\tfile:cthux.app.tar.gz\tversion:0.2.0`. The app is Tauri's mock with version 0.1.0 and the plugin's configuration.

| Test | Assertions |
|---|---|
| `a_good_update_replaces_the_app` | `check` gives 0.2.0 with its notes; after `load` and `install` the file says `new` |
| `another_key_is_refused` | `load` fails; the file says `old` |
| `an_old_package_under_a_new_number_is_refused` | signed as 0.0.9, offered as 0.2.0 → `load` fails; `old` |
| `nothing_newer` | the feed says 0.1.0 → `Ok(None)` |
| `no_answer` | a closed port, and a 404 → `Err` with a sentence, no Rust error text |
| `a_slow_download_has_no_time_limit` | with a check limit of 1 s (a private constructor argument), a download that takes 2 s succeeds |

- [ ] **Step 2: Run:** `… cargo test -p cthux-app --test update`. Expected: FAIL to compile.
- [ ] **Step 3: Implement.** Set `update.timeout = None` after the check. `install` runs in `spawn_blocking`: the plugin may ask for a password on the main thread and waits for it. `restart` starts `/usr/bin/open -n <bundle>` and then exits with 0; if `open` fails, it falls back to `app.restart()`. Error sentences: no connection or no release → "GitHub didn't answer."; a signature that doesn't fit → "The download isn't from cthux's makers, so it wasn't installed."; no permission → "macOS didn't allow replacing cthux."; `PreviousAppNotRestored(path)` → names the path; anything else → its own text.
- [ ] **Step 4: Start it** in `run()`'s `setup`, with `feed(...)` from the program's path, `CTHUX_HOME`, `cfg!(debug_assertions)` and `CTHUX_UPDATE_URL`. Not on the screen of #194 that asks to move cthux: `feed` is `None` there anyway.
- [ ] **Step 5: Run** all tests of `cthux-app`. Expected: PASS; `the_window_may_use_only_the_notification_calls_it_makes` is unchanged.
- [ ] **Step 6: Commit:** `feat: load and install an update with Tauri's updater (#201)`

### Task 3: Badge, question, Settings

**Files:**
- Create: `app/ui/src/UpdateBadge.tsx`, `app/ui/src/UpdateDialog.tsx`, `app/ui/src/update.test.tsx`
- Modify: `app/ui/src/protocol.ts`, `bridge.ts`, `App.tsx`, `WorkspaceSidebar.tsx`, `SettingsDialog.tsx`, `styles.css`, and each test that mocks `./bridge` and mounts `App`

**Interfaces:**
- `protocol.ts`: `UpdateState`, mirroring Rust: `{ current: string; supported: boolean; available: { version: string; notes: string } | null; check: { state: "idle" | "checking" | "done" } | { state: "failed"; why: string }; install: { state: "idle" | "installing" } | { state: "loading"; percent: number | null } | { state: "failed"; why: string } }`.
- `bridge.ts`: `watchUpdate(on: (s: UpdateState) => void)`, `checkForUpdate()`, `installUpdate()`, `cancelUpdate()`.
- `UpdateBadge({ version, onClick })`; `UpdateDialog({ update, unsent, onClose })`; `SettingsDialog` gets `update: UpdateState | null`, `onCheck`, `onUpdate`.

- [ ] **Step 1: Write the failing tests** in `update.test.tsx`; the mocked `watchUpdate` keeps its callback, so a test can send states:

| Test | Assertions |
|---|---|
| no badge without an update | no button `Update 0.2.0` |
| the badge asks | badge in `.sidebar-footer`; no dialog until the click; then "Update cthux to 0.2.0? You have 0.1.0.", "cthux closes and opens again. Your sessions keep running.", and the notes as Markdown (`li`) |
| hidden left menu | the badge is in `.main` |
| the badge keeps the terminal's focus | `mouseDown` is default-prevented |
| Later | has the focus; click and Esc close, `installUpdate` isn't called, the badge stays |
| Update | one `installUpdate`; `loading` 40 → "Loading… 40%", with `null` → "Loading…"; **Cancel** and Esc → `cancelUpdate`; `installing` → "Installing…", Esc does nothing |
| after a reload | first state `loading` → the dialog is open without a click |
| a failure | shows `why`; **Try again** → `installUpdate`; **Close** closes, the badge stays |
| a half-written answer | `drafts` has text → "The answer you wrote in the panel and didn't send is lost."; only spaces → not |
| shortcuts wait | ⌘T with the question open opens nothing |
| Settings: each line | checking, done without and with an update, failed: the spec's four texts; **Update…** closes Settings and opens the question |
| Settings: not supported | version and "This build doesn't update itself.", no button |

- [ ] **Step 2: Run:** `npm --prefix app test -- update`. Expected: FAIL.
- [ ] **Step 3: Implement.** Use `AlertDialog`: Later is `close`, Update is `other`; while loading there is only `close="Cancel"`; while installing `busy`. The notes scroll in a box of at most 40vh. The dialog counts as open wherever `settingsOpen` does. With the left menu hidden, the badge stands in a slim row of its own below the content of `.main`, so it covers nothing in canvas, grid or full-size.
- [ ] **Step 4: Run:** `npm --prefix app test && npm --prefix app run build`. Expected: PASS.
- [ ] **Step 5: Commit:** `feat: a badge and a question for updates (#201)`

### Task 4: Releases bring the update along

**Files:**
- Create: `scripts/lib/update-files.sh`
- Modify: `scripts/release.sh`, `scripts/tests/release.test.sh`, `docs/releases/README.md`

**Interfaces:**
- Produces, in `update-files.sh` (sourced):
  - `pack_update <app> <folder>` → `<folder>/cthux.app.tar.gz`, with `COPYFILE_DISABLE=1 tar --no-xattrs`
  - `sign_update <archive> <version> <tauri>` → `<archive>.sig`. Key and password only through `TAURI_SIGNING_PRIVATE_KEY_PATH` and `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`, never as arguments
  - `signed_by <sig file> <public key>` → succeeds if both name the same key (bytes 2–10 of the decoded second line)
  - `write_feed <version> <notes file> <sig file> <address of the archive> <out>` → `{"version","notes","pub_date","platforms":{"darwin-aarch64":{"signature","url"}}}`
  - `throwaway_key <folder>` → `<folder>/key` and `key.pub`, no password
- The real key: `~/.config/cthux/update.key` and `.pub`; its password in the keychain as `cthux-update-key`.
- `$out/<version>/built`: `commit=…`, then one `shasum` line for each of `cthux.dmg`, `cthux.app.tar.gz`, `latest.json`.

- [ ] **Step 1: Write the failing cases** in `release.test.sh`. The stand-in for `tauri` learns `signer sign` and `signer generate`, the one for `security` the password, and `gh` and `curl` all three files:
  - refused, before `check.sh` starts: no key; no password; the public key in `tauri.conf.json` is `PLACEHOLDER`; `update.key.pub` is another one than in `tauri.conf.json`
  - refused after signing: the signature is from another key ("Stopped at: sign the update")
  - a draft has exactly the three files; `latest.json` has version, notes and signature, and the address `https://github.com/idesignz/cthux/releases/download/v0.10.0/cthux.app.tar.gz`
  - the archive has no `._` files, and is made after the app was stapled
  - `breaks "tauri signer sign"`, and a test of the archive that fails: nothing uploaded
  - the password appears neither in `$tmp/calls` nor in `$tmp/out`
  - `publish` refuses when any one of the three differs, and asks for all three public addresses
  - `build --local` works without the real key
- [ ] **Step 2: Run:** `scripts/tests/release.test.sh`. Expected: FAIL at the first new case.
- [ ] **Step 3: Implement.** Take the checks of an app (signature, version, five programs, team, Apple) out of `test_dmg` into `test_app <app>`, and use it for the unpacked archive, too. New steps: "pack the update", "sign the update", "test the update".
- [ ] **Step 4: README:** "Once per Mac" gets the key: `app/node_modules/.bin/tauri signer generate -w ~/.config/cthux/update.key`, `security add-generic-password -a "$USER" -s cthux-update-key -w` (asks for the password), the public key into `tauri.conf.json` by pull request, and the backup of key and password with why it matters.
- [ ] **Step 5: Run** the test again and `shellcheck -x scripts/*.sh scripts/lib/*.sh scripts/tests/*.sh`. Expected: PASS.
- [ ] **Step 6: Commit:** `feat: a release has what cthux needs to update itself (#201)`

### Task 5: A trial with real signatures

**Files:**
- Create: `scripts/lib/update-server.c`
- Modify: `scripts/release.sh`, `scripts/tests/release.test.sh`, `docs/releases/README.md`

**Interfaces:**
- `update-server <folder> <port>`: GET for `/latest.json` and `/cthux.app.tar.gz` from the folder, on 127.0.0.1 only; everything else 404. Prints `ready` when it listens.
- `scripts/release.sh trial [<branch>]` → `$out/trial/`: `cthux.app` (the version it has), `update/` (archive and feed of the next patch version), `update-server`, `serve.command`. Port 47201.

- [ ] **Step 1: Write the failing cases:** the server, really compiled: both files come back byte for byte, `/../x` and `/other` are 404. `trial`: two apps, the second one patch higher; both configurations name `http://127.0.0.1:47201/latest.json`, a throwaway public key and `dangerousInsecureTransportProtocol: true`; both notarized; `gh` is never called; `publish` finds nothing to publish; without a certificate it is refused.
- [ ] **Step 2: Run** `scripts/tests/release.test.sh`. Expected: FAIL.
- [ ] **Step 3: Implement.** Share `build`'s steps as a function that takes a second `--config` file. The higher version goes into the worktree's `Cargo.toml` with `cargo update --workspace --offline`. `trial` skips `check.sh`, says so, and always uses a throwaway key.
- [ ] **Step 4: README, "Trying an update":** another user account on this Mac; the folder through `/Users/Shared`; `cthux.app` into that account's `~/Applications`; start `serve.command`; open cthux; start a shell with `sleep 1000` and a Claude; click the badge. To see: no question about "App Management"; cthux is in front again with the new version in Settings; both sessions still run; `launchctl print gui/$UID/org.idesignz.cthux.rlyehd` shows a running service.
- [ ] **Step 5: Run** the tests. Expected: PASS. **Commit:** `feat: try an update between two signed builds (#201)`
- [ ] **Step 6: CHECKPOINT with the user.** Run `scripts/release.sh trial workspace/gh-201-self-update` and ask them to follow the README. Go on with Task 6 meanwhile. If macOS asks for permission or refuses, stop and change the spec with the user first.

### Task 6: Updates in signoff builds

**Files:**
- Modify: `scripts/signoff.sh`, `scripts/lib/signoff-launcher.c`, `scripts/tests/workflow.test.sh`, `CLAUDE.md` ("Signoff builds", one sentence)

**Interfaces:**
- Consumes: `update-files.sh`, `update-server.c`, `CTHUX_UPDATE_URL`.
- `scripts/signoff.sh up --update [<branch>…]`. The launcher takes `-DSIGNOFF_UPDATE_URL="…"` and sets `CTHUX_UPDATE_URL` only if it is given.

- [ ] **Step 1: Write the failing cases:** `up --update` builds twice, the second one patch higher; the second bundle has the launcher, too; the public key in the configuration fits the signature; the server runs from `$dir` and serves the feed; `up` without `--update` ends it, and the app gets no address; `destroy` ends it; uncommitted and new files are in both builds; the temporary worktree is gone afterwards, also after a failed build.
- [ ] **Step 2: Run** `scripts/tests/workflow.test.sh`. Expected: FAIL.
- [ ] **Step 3: Implement.** The second source is a detached worktree `.claude/worktrees/signoff-<id>-update` of a commit made from the first with a temporary index (`GIT_INDEX_FILE`, `add -A`, `write-tree`, `commit-tree`), so the user's index and branch stay untouched. `pids` learns the kind `server`. A free port is picked at each `up --update`.
- [ ] **Step 4: Run** the tests and shellcheck. Expected: PASS. **Commit:** `feat: a signoff build can update itself (#201)`

### Task 7: Handbook, privacy, and the whole check

**Files:**
- Modify: `docs/handbook/08-restarts.md`, `09-settings-and-shortcuts.md`, their specs in `e2e/handbook/`, `docs/handbook/images/`, `e2e/site/privacy.md`, `e2e/site/build.test.ts`

- [ ] **Step 1: Write the failing tests**, playing the source through the files of Task 1:
  - `[update.badge]` after a check the badge `Update 0.2.0` is there, also with the left menu hidden
  - `[update.ask, update.later]` the question with what's new; **Later** leaves the badge
  - `[update.cancel]` "Loading… 40%", **Cancel**, no `update-restarted`
  - `[update.install]` with `update-go`: `update-restarted` appears
  - `[update.failed]` the reason and **Try again**
  - `[settings.version, settings.check]` version, button and answer in Settings
  - in `build.test.ts`: the privacy page names GitHub, "once a day" and the IP address
- [ ] **Step 2: Write the text.** Chapter 08 gets "Update cthux" after "When cthux restarts", with a picture of the question. That cthux really closes and opens again, and that macOS may ask for a password, is `untested: only the Mac app can replace itself; try it before a release`. Chapter 09 gets **Version**. The privacy page gets the section "Updates", as the spec words it.
- [ ] **Step 3: Pictures:** `CHAPTER=08` and `CHAPTER=09` with `npm --prefix e2e run screenshots`. Look at each.
- [ ] **Step 4: Run:** `scripts/check.sh`. Expected: "All checks passed."
- [ ] **Step 5: Commit:** `docs: how cthux updates itself (#201)`
- [ ] **Step 6: Signoff:** `scripts/signoff.sh up --update`, and ask the user to try what the spec lists under "In a signoff build".
- [ ] **Step 7:** Once the user agrees and the checkpoint of Task 5 went well: the pull request, `Closes #201`. In #195, replace "How to update" with "the update key is made, backed up and in the app".
