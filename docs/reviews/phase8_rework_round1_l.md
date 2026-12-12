# Phase 8 rework round 1 — agent L (Learn, Canvas, Collections, Outliner, Launcher, Plugins, Importers, Lab views, CRT)

Branch `p8/round1-learn`. Round cut short by the owner (usage limit): the A items and the B items in
progress were done; the rest of the C polish, the films and the 60-fps measurements were left. Each line
below says which. "Re-shot" means the picture comes from this branch's one build (main and
`p8/round1-notebooks` merged in), on an invented record.

## Critic finding → what changed → proof

| # | Finding | What changed | Proof | State |
|---|---|---|---|---|
| P1 | Owner's real folder path in the importer shot and film | `scripts/p8_launch_demo.mjs` puts the invented exports in a neutral folder (`/tmp/cortex-demo/exports`, or `CORTEX_P8_EXPORTS`); ports by env | `docs/screenshots/phase8/import/sources-from-comparison-tools.png` (re-shot, every row `/tmp/cortex-demo/exports/…`) | done for the shots; **`import.mp4` not re-filmed** (it still shows the old path) |
| L1 | Browse: Front column clipped mid-word | Two CSS classes were both called `.front` (the list's 360-px cell and the review card's flex column). The list cell is now `browseFront`, left-aligned, ellipsis at the end | `learn/browse.png` | done |
| L15 | Raw `{{c1::…}}` in the list; seed typo | The list shows a cloze as its answer (`plainFront`, test in `cards.test.ts`). The typo came from the old template record, gone with N's new record | `learn/browse.png` | done |
| L2 | Forgetting map not visible, no legend, no weak region | WHAT SHOWS opens itself when Colour is Knowledge; a legend (Remembered / Fading / Being forgotten / No cards); points without cards drawn faint and small, carded points 2.6× (two new palette rows: --data-0 on --bg, --data-dim on --bg — the old "dim" row read --text-3 without its alpha, so it was white); the region with the lowest recall gets "· fading · N % recall" on its label | `learn/brain-knowledge.png` | **partly**: legend, open fold and the named region show; the new demo record yields only ~10 cards from the record, so few points carry colour and the crown still reads mostly white |
| L3 | `collection.anki21b` refused | Read: zstd (crate `zstd 0.13`, from the local cargo cache, no network), schema 18 note types / fields / templates / decks / deck options read from their protobuf blobs (a 60-line reader in `learn/apkg.rs`), protobuf media list, zstd media files; the stub `collection.anki2` is skipped | `crates/cortex-core/tests/learn.rs` `anki21b_package_of_current_anki_imports_like_the_older_one` (500 cards, history, media, options, due count ±1 %) | done, but checked against a package **built by the test from Anki's published schema**, not a file exported by a real Anki (owner item b2/b6) |
| L4, L5 | Card and occlusion picture change size on the turn | Same cause as L1 (the 360-px `.front` rule capped the question side) | `learn/review-question.png` vs `review-answer.png`; `occlusion-question.png` vs `occlusion-answer.png` | done (seen in the pictures) |
| L6, L8 | Proposals are talk ("Here is how I would…", "… mentioned … last time"), cards without context ("What is the risk?") | The No-AI card maker skips sentences of talk (I/you/let us, "here is", "last time", "mentioned", torn openings like "Then …", lines ending in ":") and questions whose subject is a vague noun (risk, option, step, …); unit test in `suggest.rs` | `learn/review-proposals.png` | partly: the rules are better; a card like "What is Monthly first?" still passes |
| L7 | "Nothing to decide" over six proposals | Inbox counts card proposals in "To decide", "All" and the header | `learn/review-proposals.png` | done |
| L9 | Sentence three times per proposal | A cloze's back is not shown when it equals the evidence quote | `learn/review-proposals.png` | done |
| L10, L11 | Statistics disagree; calendar without months and scale | "Recall per deck · reviewed in these 30 days", decks not reviewed are named; due and minutes charts with a time axis and the highest bar's value; calendar with month names, weekday names and a 0 … N scale | `learn/stats-calm.png`, `stats-off.png` | done |
| L12 | System-blue slider | Hairline track, square thumb, tokens only | `learn/options.png` | done |
| L13 | Optimise offered at 888 of 1,000 | The button appears only from the threshold | `learn/options.png` | done |
| L14 | Empty frame in the turn | The back starts to build at 70 % of the particle fall and from 30 % opacity | code only | **not filmed** (`learn.mp4` not re-recorded) |
| P4 | "Your AI laid out …" while no AI ran | Canvas Fill goes through the LLM layer (D-081): with the person's model the model names the phases (each name must quote a card of its own phase); without it the preview says "Laid out by rules — no model ran (…)" and the banner "Laid out by rules: N cards in K phases" | `crates/cortex-core/tests/fill_model.rs`, `tests/superset.rs` t08 | done in code; canvas shots not re-taken (see below) |
| C1, C2 | Arrow names on card text; raw identifiers | Names read "relates to"; a name that does not fit its arrow stands above the two cards with a dotted leader | `app/src/board/model.test.ts` | code done, **shot not re-taken** |
| C6 | Excerpt repeats the title | Excerpt loses a leading copy of the title | — | code done, not re-shot |
| C7–C13 | Cut ISBN column, meaningless gallery, empty calendar, suggestions without evidence, history over the switcher, filter placeholder, cut board column | Collections use the whole width; a column holding a suggestion gets room; Gallery shows field values and "named N× in the record" (dots only from real mentions); Calendar opens on the latest month with entries and has weekday names; a "Suggested from your record" list with each value's evidence sentence and Accept / Reject; history panel below the switcher; placeholder "Filter, for example …" in grey italics; board columns shrink | `collections/model.test.ts` | code done, **shots not re-taken** |
| C14 | Raw `!((blk_…))` in the sentence; faint hint glyph | A block not being written shows references as the words of their block and drops embeds from the line; hint says "⌘ Shift C" | `outline/model.test.ts` | code done, not re-shot |
| C3–C5 | Fill preview: doubled headings, unreadable, starts half-way down | Not fixed (cause not found before the stop) | — | **not done** |
| C15 | Outline film without the 2-s seal | — | — | **not done** |
| X3 | Raw Markdown in launcher results | Titles, subtitles, quotes and answers in plain words (`plainLine`: heads, list marks, `[[links]]`, emphasis, TODO; dated file names as dates) | `launcher/search-atlas.png` | done |
| X4 | Five passages named, three shown | The answer cites only the passages the window shows (`launcher::cite_only`, unit test); "No AI · quoted from your record" under a No-AI answer; the window grows with the answer | `launcher/ask-answer-with-sources.png` | done |
| X5 | Mode sign drawn twice | The sign stays in the typed line; in front stands the mode's word (ASK, CAPTURE, …) | `launcher/ask-answer-with-sources.png` | done |
| X6 | Last row cut | Nine whole rows, the rest scroll | `launcher/search-atlas.png` | done |
| X1, X2 | Garbled sidebar line; all tools under "VOICE & FILES" | — | `import/sources-from-comparison-tools.png` still shows the heading | **not done** (X1 no longer seen in the new shot; X2 remains) |
| X7, X9, X8, X10, X11 | Launcher over another app, Touch-ID yes, plugin status colours, import film cut, "Open plugins" case | — | — | **not done** |
| V2, V3 | Scoreboard labels collide when turned; MODEL-C inside the lines | Marks of the Lab views never print over each other on screen (each steps below the one it hits, or hides); model names stand right of the chart at their line's height; axis ticks further left | code | code done, **not re-shot** |
| V4 | Spectrum title over "+10 min" | Title under the time marks | code | code done, not re-shot |
| V6 | Window title "cortex — Brain" on Lab views | "cortex — Scoreboard" etc. | code | code done, not re-shot |
| V7, V8 | CRT letter tiny, underlined, off-centre; numbers disagree | 18–30 px pixel type, the block as wide as its longest line and centred, only the line being typed underlined; counts say what they count ("All 20,000 entries you hold came in today", "N ledger rows wait for the seal") | `app/src/crt/crt.test.tsx` | code done, **not re-filmed** |
| V1, V5 | Word-junk sentence; tree crown one mass | V1 depends on N's new demo record; V5 not touched | — | not checked |
| S3 (shared) | serif test | `lab.test.ts` now allows the serif in Studio reports (spec/10), as N's S3 fix needs | `app/src/canvas/lab/lab.test.ts` | done |
| K3, 13/18, 15/25 | Test counts, 60 fps | Skipped on the owner's word (usage limit) | — | **not done** |

## Not done, in one list

C3–C5 (fill preview), C15, X1/X2 heading, X7–X11, V1, V5, all films (`learn.mp4`, `canvas.mp4`,
`collections.mp4`, `outline.mp4`, `import.mp4` still has the real path, Lab view and CRT films), the
re-shoot of canvas / collections / outline / Lab views / CRT, the Collections fill through the model
(D-081 asks for it; only Canvas Fill and the launcher's `?` — which already used Ask's gates — go through
the LLM layer), the 60-fps measurements and the full test counts in `docs/PROGRESS.md`.

## Checks run on this branch (once, after the merges of main and `p8/round1-notebooks`)

- `cargo fmt --all -- --check`: clean.
- Clippy `-D warnings` on `cortex-core` and `cortex` with `dev-identity,test-unlock`: my three findings fixed;
  one remains in agent N's `notebooks/model.rs:1096` (`assert_is_empty`), left to N.
- `cortex-core`: lib 493, `learn` 18, `learn_sched` 9, `superset` 15, `fill_model` 1, `import_tools` 7 — all
  passed. `cortex` launcher tests 3 passed.
- `app/`: `tsc --noEmit` clean, `eslint . --max-warnings 0` clean, `vitest run` 77 files / 683 tests passed;
  `prettier --check .` flags only `src/notebooks/NotebooksPage.tsx` (agent N's).
