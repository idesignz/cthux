// The start page of cthux.app.
import { tentacles } from "./tentacles.ts";

const REPO = "https://github.com/idesignz/cthux";
const SENTENCE =
  "cthux is a Mac app that puts your terminals and Claude Code sessions on one canvas. Each says whether it is working, idle or waiting for you.";
/** In the handbook's folder. Its tests take it, so it shows the app as it is. */
export const PICTURE = "arranged.png";

/** `counted`: the page counts its visits, and the privacy page exists. */
export function homePage(picture: { width: number; height: number }, counted: boolean): string {
  return `<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>cthux</title>
<meta name="description" content="${SENTENCE}">
<meta property="og:title" content="cthux">
<meta property="og:description" content="${SENTENCE}">
<meta property="og:image" content="https://cthux.app/handbook/images/${PICTURE}">
<meta property="og:url" content="https://cthux.app/">
<meta name="color-scheme" content="light">
<link rel="icon" href="handbook/icon.svg" type="image/svg+xml">
<link rel="stylesheet" href="home.css">
${counted ? `<script src="handbook/count.js" defer></script>\n` : ""}</head>
<body>
<header><img src="handbook/icon.svg" alt="" width="32" height="32">cthux</header>
<main>
<div class="hero">
<div class="words">
<h1>See which session needs you</h1>
<p>${SENTENCE}</p>
<a class="get" href="${REPO}/releases/latest/download/cthux.dmg">Download for Mac</a>
<p class="small">For Macs with Apple silicon and macOS 26 or later. <a href="${REPO}/releases/latest">What’s new</a></p>
</div>
${tentacles}
</div>
<img class="app" src="handbook/images/${PICTURE}" alt="cthux with five sessions on its canvas. One of them needs an answer." width="${picture.width}" height="${picture.height}">
</main>
<nav aria-label="More about cthux">
<a href="handbook/">Handbook</a>
<a href="${REPO}">GitHub</a>
${counted ? `<a href="handbook/privacy/">Privacy</a>\n` : ""}</nav>
</body>
</html>
`;
}
