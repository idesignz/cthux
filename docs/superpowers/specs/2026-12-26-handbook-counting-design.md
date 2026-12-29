# cthux: count visits to the published handbook — Design

**Date:** 2026-12-26 · **Issue:** #159 · **Status:** approved by the orchestrator for the user
**Builds on:** `2026-12-25-publish-handbook-design.md`, and replaces its "no JavaScript, nothing loaded from other servers, no tracking"

**Why:** to see which pages of the handbook are read (user), with as little as possible known about the readers.

**What**
- The published pages count page views with Matomo at `stats.cthux.app`, site 4. All other builds (tests, full check, `npm --prefix e2e run site`) don't.
- A slim privacy page, linked at the bottom of every published page. It says what is counted, no cookies, shortened IP addresses, how to object, whom to contact.
- A button there turns counting off in this browser.
- A page works the same when the script is blocked or the server is down.

**How**
- `site/main.ts` takes a contact, "Name <address>", as its last argument. It is the switch: with it come the script, the privacy page and the link. So no page counts without saying who is responsible.
- The contact comes from `HANDBOOK_CONTACT` in `~/.config/cthux/publish.env`, as the repository will be public.
- The privacy text is `e2e/site/privacy.md`. It is no chapter: it says nothing about the app, so the claims check doesn't fit.
- `count.js` loads `matomo.js` with `disableCookies`, `disableBrowserFeatureDetection` and `disablePerformanceTracking`. No link tracking.
- "Off" is kept in `localStorage`. Matomo's own opt-out would set a cookie. When it is off, or can't be read, `matomo.js` isn't loaded. The button only says "off" when the choice was kept.
- With "Do Not Track" on, `matomo.js` isn't loaded either. The privacy page says so and shows no button.
- The Content-Security-Policy allows `https://stats.cthux.app` for scripts, requests and images, and the site's own scripts. `publish-handbook.sh` checks these in the live policy before it builds or uploads.

**Where the privacy text comes from**
- What is sent: the real `matomo.js` with these settings, in Chromium and WebKit, with the Caddyfile's headers and all requests intercepted (2026-12-26). It sent the page's address and title and the local time, no cookie, and stored nothing. From one page of the handbook to the next it sent no page before, because of `Referrer-Policy: no-referrer`; from another site, that site's address.
- One visit: https://matomo.org/faq/general/how-is-the-visitor-config_id-processed/ (a hash of system, browser, IP address and language). In Matomo's source, `Tracker/Settings.php` adds a random seed that is new every day, and `FingerprintSalt.php` deletes old seeds some days later, so the text says "a different one every day" and not "thrown away daily".
- Country from the language: without a GeoIP database, `UserCountry/LocationProvider/DefaultProvider.php` guesses it so.
- Shortened IP addresses, 180 days and no GeoIP database: as the server is set up (user).

**Approaches:** Matomo's opt-out: sets a cookie. A second build for the published site: what is tested would not be what is published.

**Order:** merge, then the user puts the new Caddyfile into the container and the contact into `publish.env`, then publishes. Until both are there, `publish-handbook.sh` stops.
