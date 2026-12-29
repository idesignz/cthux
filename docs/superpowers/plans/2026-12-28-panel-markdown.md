# Markdown in the Panel Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** The session panel shows Claude's messages, questions and steps as formatted Markdown.

**Architecture:** A new `Markdown.tsx` wraps `react-markdown` in two components: `Markdown` (blocks) and `InlineMarkdown` (inline only). `Context` uses the first; question texts and signoff steps use the second. `Linked` and `withLinks` go, as nothing uses them any more.

**Tech Stack:** React 19, react-markdown 10.1.0, remark-gfm 4.0.1, remark-breaks 4.0.0, vitest, Playwright.

**Spec:** `docs/superpowers/specs/2026-12-28-panel-markdown-design.md`

## Global Constraints

- Work in the worktree of #192. Exact dependency versions, as above.
- No `rehype-raw`, no `dangerouslySetInnerHTML`, no `<img>`, no `<a href>`: links are `<button class="panel-link">` that call `openLink`.
- The text sent to Claude and the `aria-label`s (`Answer: …`, `Tried: …`) keep the raw text.
- Comments only for a reason the code can't show.
- Commits end with `Co-Authored-By: Claude Opus 5.6 <noreply@anthropic.com>`.

## Review Focus

1. A badge, `[![build](https://x.test/i.png)](https://x.test/b)`: one link, no button inside a button. (Task 1)
2. Paths with tildes, `~/a and b~`: no strikethrough. (Task 1)
3. A question that starts with `2.` or `-`: the marker stays. (Task 1)
4. A link to a file, `[a.ts](src/a.ts)`: its text, not a dead link. (Task 1)
5. A wide table or code line: scrolls inside the box, the panel keeps its width. (Task 2)

---

### Task 1: Render Markdown in the panel

**Files:**
- Create: `app/ui/src/Markdown.tsx`, `app/ui/src/markdown.test.tsx`
- Modify: `app/package.json`, `app/package-lock.json`, `app/ui/src/PanelParts.tsx`, `app/ui/src/SessionPanel.tsx` (both `asked-text` spans in `Answers`), `app/ui/src/SignoffWork.tsx` (the step), `app/ui/src/signoff.ts` (remove `withLinks`)

**Interfaces:**
- Produces: `Markdown({ text }: { text: string })`, memoized with `React.memo`, and `InlineMarkdown({ text }: { text: string })`. `Context({ text })` keeps its signature, region role and name.

- [ ] **Step 1: Install**

`npm --prefix app install --save-exact react-markdown@10.1.0 remark-gfm@4.0.1 remark-breaks@4.0.0`

- [ ] **Step 2: Write the failing tests** in `markdown.test.tsx` (jsdom, `openLink` from `./bridge` mocked; `box` is the container of `render(...)`)

| Test | Input | Assertions |
|---|---|---|
| formats a message | `**A**\n- \`x\`\n- two\n\n\`\`\`\nls\n\`\`\`` | `strong` is `A`; two `li`; `li code` is `x`; `pre` contains `ls` |
| shows a table | `\| a \| b \|\n\|---\|---\|\n\| 1 \| 2 \|` | `.md-table table` exists; two `td` |
| keeps single line breaks | `one\ntwo` | one `br` |
| HTML is text | `<img src=x onerror=y> <b>hi</b>` | no `img`, no `b`; text contains `<b>hi</b>` |
| an image is a link | `![shot](https://x.test/i.png)` | no `img`; a click on button `shot` calls `openLink("https://x.test/i.png")` |
| a badge is one link | Review Focus 1 | exactly one `button`; a click calls `openLink("https://x.test/b")` |
| links show where they go | `[docs](https://x.test/d) and https://x.test/1.` | titles `Open https://x.test/d` and `Open https://x.test/1` |
| other targets are no links | `[a.ts](src/a.ts) [b](javascript:x)` | no `button`; text is `a.ts b` |
| one tilde is text | `~/a and b~` | no `del`; text unchanged |
| inline: formatting only | `InlineMarkdown` with `**A** or \`B\`?` | `strong`, `code`; no `p` |
| inline: markers stay | `InlineMarkdown` with `2. A?`, `- A?`, `# A?` | text unchanged; no `ol`, `ul`, `h1` |

- [ ] **Step 3: Run:** `npm --prefix app test -- markdown`. Expected: FAIL, `./Markdown` not found.

- [ ] **Step 4: Implement `Markdown.tsx`**

- Plugins: `[remarkGfm, { singleTilde: false }]`, and `remarkBreaks` for `Markdown` only.
- `components`: `a` → the link button for `^https?://` (`title="Open <address>"`), else a `span`; `img` → the same button with `alt || src`, or only the alt text inside a link (a React context tells it); `table` → wrapped in `<div className="md-table">`. `InlineMarkdown` also maps `p` to a fragment.
- `InlineMarkdown` switches block syntax off with a small remark plugin that pushes this to `this.data().micromarkExtensions`:

```ts
{ disable: { null: ["blockQuote", "codeFenced", "codeIndented", "definition", "headingAtx", "htmlFlow", "list", "setextUnderline", "thematicBreak"] } }
```

- [ ] **Step 5: Use it.** `Context` renders `<Markdown>`; the two `asked-text` spans and the step's span render `<InlineMarkdown>`. Delete `Linked` and `withLinks`, with any test of `withLinks`.

- [ ] **Step 6: Run:** `npm --prefix app test && npm --prefix app run build`. Expected: PASS, including the existing link tests in `session-panel.test.tsx` and `signoff.test.tsx`.

- [ ] **Step 7: Commit:** `feat: Claude's messages in the panel are Markdown (#192)`

### Task 2: Styles and handbook

**Files:**
- Modify: `app/ui/src/styles.css` (from `.panel-context`), `docs/handbook/07-orchestrators.md` (step 1 below the question panel's picture), `e2e/handbook/07-orchestrators.spec.ts`, `docs/handbook/images/`

**Interfaces:**
- Consumes: the elements that `Markdown` renders inside `.panel-context`, and `.md-table`.

- [ ] **Step 1: Write the failing handbook test**, `test("Claude's formatting [questions.formatted]", …)`: set up like `asked()`, but Claude stops with a bold line, a two-item list with inline code, a code line of 200 characters and a table. Assert in the region `Message`: `strong`, two `li`, `li code` and `table` are visible; `li` has `display: list-item`; the region's `scrollWidth` is at most its `clientWidth`; the `pre`'s `scrollWidth` is greater than its `clientWidth`.

- [ ] **Step 2: Write the sentence** after "Read what Claude wrote when it asked.": `Lists, tables, code and bold text look as Claude meant them. <!-- claim: questions.formatted -->`

- [ ] **Step 3: Run** (after `npm --prefix e2e ci` and `RUST_TEST_THREADS=4 lockf -k /private/tmp/cthux-check.lock cargo build -p rlyehd -p cthux-holder -p cthux-hook -p cthux-test-bridge`): `npm --prefix e2e test -- e2e/handbook/07`. Expected: the new test FAILS on `display`, as `.session-panel li` is `flex`.

- [ ] **Step 4: Style, all scoped to `.panel-context`**

- Drop `white-space: pre-wrap` from the box. Blocks are 8px apart; none before the first or after the last.
- `li`: `display: list-item`, `padding: 0`. `ol`: `list-style: decimal`. Both lists: `padding-left: 20px`.
- `h1`–`h6`: 14px, bold. Quote: 2px left border in `var(--line)`, `var(--text-dim)`.
- `code`: Menlo, 12px; inline with a `var(--bg-raised)` background, also in `.asked-text` and `.signoff-work li`. `pre` and `.md-table`: `overflow-x: auto`; `pre` keeps `white-space: pre`. Cells: 1px `var(--line)` border, `padding: 2px 6px`.

- [ ] **Step 5: Make the picture show it.** Put bold text and a short list into `EXPLAINED`, and compare its assertion in `questions.context` with the rendered text. Run `CHAPTER=07 npm --prefix e2e run screenshots` and look at every changed picture.

- [ ] **Step 6: Run:** `npm --prefix app run build && npm --prefix e2e test -- e2e/handbook/07 && npm --prefix e2e run check`. Expected: PASS.

- [ ] **Step 7: Commit:** `docs: the handbook shows formatted messages (#192)`, with the styles.

### Task 3: Check and signoff

- [ ] **Step 1:** `scripts/check.sh`. Expected: `All checks passed.`
- [ ] **Step 2:** `scripts/signoff.sh up`, then ask the user to try: a message with a list, a table and code; a link; a question with bold text; a step with code. The PR follows once they agree.
