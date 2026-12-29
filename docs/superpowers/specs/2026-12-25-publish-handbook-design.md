# cthux: the handbook at cthux.app — Design

**Date:** 2026-12-25 · **Issue:** #157 · **Status:** approved by the user
**Builds on:** `2026-12-25-handbook-design.md`

**Why:** the handbook is for people who don't know cthux, but only those with access to the repository can read it. It goes online for anyone (user).

**What**
- `https://cthux.app/handbook/` shows the handbook: one page per chapter, a menu made from `index.md`, previous and next. It looks like a plate in an old book on sea animals: white paper, and text, links and tentacles in one dark petrol ink, so the only other colours are in the pictures of the app. The tentacles are an engraving, beside the text, or below it where there is no room. They sway very slowly, and stand still with "reduce motion" on. The app's green was too loud for the user, and calmer dark and cream versions looked "very much like AI". It also reads well on a phone. No search, no JavaScript, nothing loaded from other servers, no tracking.
- `https://cthux.app/` and `www.cthux.app` lead there. The path is `/handbook/` so that links stay valid when a start page comes (#153). (my call)
- The marks (`claim`, `untested`, `no claim`) and `README.md` stay out. So does what pictures carry besides the picture, like text and camera data.
- `index.md` loses its last sentence, which links to that README. The README says the same to those who write chapters.
- The build fails when a chapter isn't in `index.md`, when a link or picture leads nowhere, or when a mark would be visible.
- Only chapters that are on `main` are published; each new one comes with the next publishing.

**How**
- `e2e/site/`: the build, in TypeScript next to the claims check, with `marked` for the Markdown. Its tests run in `scripts/check.sh`. `npm --prefix e2e run site` writes the pages to an ignored folder, to look at before publishing.
- `scripts/publish-handbook.sh`: builds what is on `origin/main`, from a temporary checkout, and never what is only local. It uploads next to the old pages, switches over in one step, and then checks that the site answers with the new version. If anything fails before the switch, the old pages stay.
- Where it uploads to comes from a file outside the repository, `~/.config/cthux/publish.env`. The repository will be public (#153), so it names no server. Without the file, the script says what belongs in it.
- Publishing is a command that someone runs after a merge. Nothing publishes by itself. (my call)

**The server:** a small container with Caddy, which gets the certificate and renews it. Its details are kept there, not here. It never sees the visitor's address, and the handbook doesn't need to know who reads it.

**Approaches:** a small build of our own (picked by the user: cthux's look, little to maintain, enough for about nine short chapters). VitePress: has search, but is a larger dependency to keep up to date and looks like any docs site. The chapters stay plain Markdown, so a later change costs little.

**Order:** set up the container and test it from inside. Build the pages, and the user looks at them locally (signoff). DNS and the proxy. Pull request and merge. Publish. Until then the address says that the handbook is coming.

**Not built:** a start page, a download, a search, translations, several versions, publishing by itself after a merge.
