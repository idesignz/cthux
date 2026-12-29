# Making a release

A release is made on a Mac, with `scripts/release.sh`. The button on [cthux.app](https://cthux.app/) always loads the newest one from GitHub, so a release never touches the website. Why it is made like this: `docs/superpowers/specs/2026-12-28-homepage-release-design.md`.

## Once per Mac

You need a paid membership in the Apple Developer Program. Nothing of this belongs into the repository.

1. **Certificate.** Only the team's Account Holder can make it.
   1. In Keychain Access, choose Certificate Assistant → Request a Certificate From a Certificate Authority, and save the request to disk.
   2. On [developer.apple.com](https://developer.apple.com/account/resources/certificates/list), click **+** next to Certificates, choose **Developer ID**, then **Developer ID Application**. Upload the request and download the certificate.
   3. Double-click it. `security find-identity -v -p codesigning` now lists "Developer ID Application: …".
2. **Key for notarizing.** An admin makes it in [App Store Connect](https://appstoreconnect.apple.com/access/integrations/api), under Users and Access → Integrations → App Store Connect API → **Team Keys**. An individual key doesn't work. Start with the access "Developer". The key can be downloaded only once.
3. **Store it in the keychain,** under the name that the script uses:

       xcrun notarytool store-credentials cthux --key <the .p8 file> --key-id <key ID> --issuer <issuer ID>

   This also tries the login. If Apple refuses it, the key needs more access. Afterwards, keep the .p8 file somewhere safe, or delete it.
4. **Only with several certificates:** put `CTHUX_SIGN_IDENTITY="Developer ID Application: …"` into `~/.config/cthux/release.env`.
5. **Key for updates.** Installed copies of cthux only accept an update that is signed with it. It is made once, not once per Mac: on another Mac, copy it from the backup instead. Make it with a password, after `npm --prefix app ci`:

       app/node_modules/.bin/tauri signer generate -w ~/.config/cthux/update.key

6. **Its password** goes into the keychain. Use only plain ASCII characters, no umlauts: `security` doesn't give others back as they were typed. The command asks for it:

       security add-generic-password -a "$USER" -s cthux-update-key -w

7. **Its public half,** the content of `~/.config/cthux/update.key.pub`, goes into `app/src-tauri/tauri.conf.json` as `plugins.updater.pubkey`, by pull request. It has to be there before the first release.
8. **Back up** `update.key`, `update.key.pub` and the password in a safe place, outside this Mac and the repository. If they are lost, installed copies can't be updated any more, and everybody has to load the DMG once. If somebody steals them and can also change our releases, they can install anything on those Macs.

## Each release

1. `scripts/release.sh prepare <version>` opens a pull request with the version and a list of what was merged. Turn the list in `docs/releases/<version>.md` into what's new for users: plain English, only what they notice. Merge it.
2. `scripts/release.sh build` checks, builds, signs and tests what is on `origin/main`, and uploads it as a draft that only we can see: the DMG, and `cthux.app.tar.gz` and `latest.json` for the update of installed copies. If something fails, fix it and run it again: it replaces the draft.
3. Try the draft, see below.
4. `scripts/release.sh publish` makes it public. The user decides that. A published release never changes: a mistake in it needs a higher version.

`scripts/release.sh build --local` tries all of it without Apple and GitHub, and without the key for updates. The result only runs on this Mac.

## Trying a draft

**It is the real cthux, not a build beside it.** Opened on a Mac with cthux, it takes over that cthux's service. So use another Mac or another user account first, and update your own cthux only when you mean to.

Load `cthux.dmg` from the draft with a browser, so that macOS treats it as a download.

- Opened straight from the disk image, it says "Move cthux to Applications first", and no `rlyehd` starts.
- It opens without a warning that blocks it, and cthux starts from Applications.
- A Claude session and a shell session start.
- In a session, `osascript -e 'tell application "Finder" to get name of home'` makes macOS ask for permission, instead of failing at once. If it fails, that is an issue, but doesn't stop the release.
- With an older version running: quit cthux, replace it in Applications with the Finder, and open it. The sessions are still there.
- What the handbook marks as `untested`: `npm --prefix e2e run check -- --list`.

## Trying an update

Whether macOS lets cthux replace itself shows only between two builds that are signed and notarized. `scripts/release.sh trial [<branch>]` makes them from a local branch, or from `origin/main`, into `~/.local/state/cthux-release/trial`: `cthux.app`, and its update to the next patch version with a server for it. It needs the certificate and the login for notarizing, skips `check.sh`, and uploads nothing.

**Both are the real cthux by their identifier.** So try them in another user account on this Mac, not in your own.

For the Claude part, the other account needs `claude` installed and logged in. Without it, try only the shell.

1. In your account, put the folder where the other one can read it. Don't send it with AirDrop or load it with a browser: macOS would then block the server.

       rm -rf /Users/Shared/cthux-trial
       ditto ~/.local/state/cthux-release/trial /Users/Shared/cthux-trial

2. Switch to the other account with fast user switching (not `su` or `ssh`: cthux's service needs an account that is logged in on the screen).
3. Put the app into that account's Applications:

       mkdir -p ~/Applications
       ditto /Users/Shared/cthux-trial/cthux.app ~/Applications/cthux.app

4. In the Finder, double-click `serve.command` in `/Users/Shared/cthux-trial`, and leave its window open.
5. Open cthux. Start a shell and run `sleep 1000` in it, and start a Claude.
6. In Terminal, run `pgrep -x -u $UID rlyehd` and note the number.
7. Click the badge for the new version, and install it.

What to see:

- macOS doesn't ask for permission under "App Management".
- cthux is in front again, and Settings shows the new version.
- Both sessions still run.
- `pgrep -x -u $UID rlyehd` shows exactly one number, and another one than before: the new service has replaced the old one.
- `launchctl print gui/$UID/org.idesignz.cthux.rlyehd` still finds the agent, so the service starts at the next login. "not running" is fine there: cthux has started the new service itself.

If macOS asks or refuses something about cthux during the update, keep what it says: the update can't be released like this.

To try again, quit cthux, move `cthux.app` in that account's Applications to the Trash in the Finder, and repeat steps 3 and 5 to 7; `serve.command` goes on running. (Removing it in Terminal can make macOS ask for a permission for Terminal.)

**Clean up, in the other account only.** In your own account, these commands would end your sessions and delete your cthux.

1. End the sessions in cthux, quit it, and end `serve.command` with Ctrl-C.
2. Remove the service and its data. After an update, only the second command ends it, as cthux started it itself:

       launchctl bootout gui/$UID/org.idesignz.cthux.rlyehd
       pkill -x -u $UID rlyehd
       rm ~/Library/LaunchAgents/org.idesignz.cthux.rlyehd.plist
       rm -rf ~/.local/state/cthux

3. In the Finder, move `cthux.app` in that account's Applications to the Trash.

### Then in `/Applications`

Most people have cthux there, and a standard account needs an administrator's password to replace it. **Only if there is no `/Applications/cthux.app` and nobody uses a cthux on this Mac:** the trial's would take its place.

1. In your account, an administrator's, put the trial there:

       ditto /Users/Shared/cthux-trial/cthux.app /Applications/cthux.app

2. Switch to a standard account and do steps 4 to 6, but open `/Applications/cthux.app`. A shell is enough, without a Claude.
3. Click the badge and install the update. When macOS asks for an administrator's password, click **Cancel**. The dialog says **macOS didn't allow replacing cthux.**, Settings shows the old version, and the shell still runs.
4. Click **Try again**, and give the password this time. Check the same things as above.

Clean up: in the standard account, end the sessions and remove the service and its data as above. Then, in yours, move `/Applications/cthux.app` to the Trash in the Finder.

Back in your own account, after the last round: `rm -rf /Users/Shared/cthux-trial`.
