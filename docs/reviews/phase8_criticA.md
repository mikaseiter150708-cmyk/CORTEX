# Phase 8 "Superset I – thinking and learning" — critic A

Date: 2026-12-06. Read-only review. I built nothing, ran nothing, called no service.
I looked at 60 of the 110 screenshots in `docs/screenshots/phase8/` at full size, and at frames of all 19 films in
`docs/videos/phase8/` (one frame per second as sheets, extra frames at 15 fps for the card turn).
My frames are in `/private/tmp/critic8a/`. Frame times below are seconds into the film.

## Verdict

**Overall: 5.5 / 10. Not a pass (a pass needs 8).**

The breadth is real. Every line of the phase-8 list has a screen and a test file I could read.
The builders' docs are honest about what is missing. That is the best part of this phase.

It fails for three reasons.

1. **The acceptance line is not met.** No side-by-side screenshot with any original tool exists. No
   LongMemEval result is published. Anki export test 2 is written as steps, not done. Tests 13/18 and 15/25
   (60 fps) are not measured. The builders say all of this themselves.
2. **No model is wired.** Notebooks, Studio, Research, Fill-from-question, field fill and the launcher's `?`
   are word-overlap extracts. For the tasks NotebookLM, Perplexity and Raycast AI are used for, the output
   shown is clearly worse than the original, and in Notebooks it is often nonsense.
3. **The pictures have visible faults.** Clipped columns, overlapping labels, a garbled sentence, a graded
   quiz with empty answers, layout jumps on the card turn, and the owner's real folder path in three shots
   and one film.

## Scores per area

| Area | Score | One line |
|---|---|---|
| Learn (Anki class) | 6.5 | Strong engine by its tests; review screen calm; Browse is broken; forgetting map not shown; modern Anki files refused |
| Notebooks (NotebookLM class) | 4.5 | All tiles exist; no audio, no model; quiz, mind map, compare and "What is missing?" produce junk |
| Canvas | 6.5 | Open format, typed arrows, fill preview and undo shown; labels overlap; preview unreadable |
| Collections & types | 6.5 | Five views and value history shown; fill-from-record barely shown; clipped column; empty calendar |
| Outliner | 6.5 | Works and stays Markdown; raw block ids in the text; thin next to Logseq |
| Studio | 5.5 | Report with sources is decent; quiz is broken; no audio; no serif in reports |
| Research | 6.5 | Best idea of the phase (known / new / contradicts a dead end); only fixtures, no real web run |
| Reader + Daily Review | 7.0 | Cleanest screens of the phase; narrow feature set |
| Launcher ⌥Space | 6.0 | Fast and sealed capture; raw Markdown in results; no proof of the real global window |
| Plugin API | 6.5 | Rights in plain words, sandbox stop shown; Touch-ID yes not shown; one real example |
| Importers | 6.0 | 15 tools listed; only invented exports of 2–7 entries; real path in the shot |
| Candidates + Hypothesis tree | 6.0 | Real run, striking form; the labels shown are word junk |
| Scoreboard | 5.5 | Honest "Demo data" mark; labels collide when turned |
| Session Spectrum | 6.5 | Clear and true to the data; small label collisions |
| CRT start | 5.5 | Real numbers, click ends it; text is tiny and off-centre; numbers disagree |
| Acceptance line (comparisons, LongMemEval, named tests) | 3.0 | Mostly not delivered |
| Honesty of the docs | 8.0 | Weakness lists are frank and match what I saw |

## The phase-8 list, line by line

"Test exists" means I read a test with that claim. I cannot see that any test ran: the repo holds no test log
for phase 8, and `docs/PROGRESS.md` gives no run counts for these branches.

| # | Line (spec/10 l. 235–252) | State | Proof | What is missing |
|---|---|---|---|---|
| 1 | Canvas, open `.canvas` | present | `canvas/board.png`, `damaged.png`, `canvas.mp4` 0–15 s; `tests/superset.rs` | no model for Fill; no watcher; no marquee, minimap, snapping |
| 2 | Collections & types | present | `collections/table.png`, `history.png`, `collections.mp4` | type proposal from record not built; Task/Meeting/Article read-only |
| 3 | Outliner, addressable blocks | present | `outline/embed-and-reference.png`, `outline.mp4` | no multi-select, no drag, Logseq ids not converted |
| 4 | Studio: report and outline over a selection | partly | `studio/report.png`, `outline.png`, `studio.mp4` | extracts only; audio "Needs an AI model"; no job queue; pickers for folder/project/board missing |
| 5 | Learn core (decks, types, FSRS/SM-2, steps, 04:00, bury/suspend/leech, filter, cram, search) | present | `learn/decks.png`, `options.png`, `occlusion-*.png`, `settings.png`; `tests/learn.rs`, `learn_sched.rs` | KaTeX and code highlighting missing (A5); semantic search missing (A3) |
| 6 | Learn: cards from the record as proposals | partly | `learn/review-proposals.png` | PDF/lecture and notebook sources missing (A4 rows 5–6); proposal quality poor |
| 7 | Learn: review screen, statistics, forgetting colour in the brain | partly | `review-question.png`, `stats-calm.png`, `learn.mp4` 2–3 s (turn) | forgetting map not visible in `brain-knowledge.png` or `learn.mp4` 17–22 s; 60 fps not measured |
| 8 | Learn: `.apkg`/`.colpkg` import, export, CSV, AnkiConnect, MCP | partly | `settings.png` (33 actions); `tests/learn.rs` | `collection.anki21b` refused (today's Anki default); export into real Anki never tried; no screenshot of an import |
| 9 | Notebooks | partly | `notebooks/*.png`, `notebooks.mp4`; `tests/notebooks.rs` t18–t23 | no audio at all (script only); no model; `web`, PDF, YouTube sources missing; share page not shown |
| 10 | Research (record + web, apart) | partly | `research/answer-dead-end.png`, `research.mp4` | no real web run; contradiction by word overlap only |
| 11 | Reader with highlights; Daily Review through Learn | present | `reader/margin-note.png`, `daily-review.png`, `daily-turned-into-card.png` | no feeds, tags, extension, EPUB; PDF as text |
| 12 | Global launcher ⌥Space | partly | `launcher/*.png`, `launcher.mp4` | every shot is the bare web view; no frame shows it over another app; shortcut conflict notice missing |
| 13 | Plugin API with sandbox and rights | partly | `plugins/waiting-for-yes-rights.png`, `stopped-over-memory.png`; `tests/plugins.rs` | `ai.complete`, recall, events, live views missing; Touch-ID yes not in any frame |
| 14 | Importers for all comparison tools | partly | `import/sources-from-comparison-tools.png` | checked only against invented exports; Notion databases, Heptabase boards, Logseq refs not carried over |
| 15 | Candidates, Hypothesis tree | present | `candidates/*.png`, `tree/*.png`, both films; `tests/labviews.rs` | test 18 (60 fps at 200k threads) not measured |
| 16 | Scoreboard, serif only here and in Studio reports | partly | `scoreboard/*.png` | demo rows only; Studio report is not serif (`studio/report.png`) |
| 17 | Session Spectrum | present | `spectrum/*.png`, `spectrum.mp4`, `multiples.mp4` | — |
| 18 | CRT start | present | `crt-boot.mp4` 0–3 s, `app/src/crt/crt.test.tsx` | legibility |

### The acceptance line

| Part | State | Proof |
|---|---|---|
| Same task in the original tool, screenshots side by side | **missing** | `docs/SUPERSET.md` l. 10–16: "could not be run here"; originals described from the spec only |
| Honest list where CORTEX is worse | present | `docs/SUPERSET.md`, nine lists; none for Learn or Notebooks |
| LongMemEval result published | **missing** | no result in `docs/` or `README.md`; only a harness note in D-070 area of `docs/DECISIONS.md` |
| Spec 13 tests 10, 14–17 | test exists | `crates/cortex-core/tests/labviews.rs`, `app/src/canvas/lab/lab.test.ts` |
| Spec 13 test 18 | not measured | D-065 "Gaps" |
| Spec 14 tests 12, 16 | test exists | `labviews.rs`, `app/src/crt/crt.test.tsx` |
| Spec 15 tests 1, 3–17, 24 | test exists | `tests/learn.rs`, `learn_sched.rs` |
| Spec 15 test 2 (manual Anki import) | **not done** | `docs/PROGRESS.md` l. 636: steps for the owner |
| Spec 15 tests 18–23 | test exists | `tests/notebooks.rs` l. 282–756 |
| Spec 15 test 21 | partly | D-060: research answers `started: false, sent: 0` |
| Spec 15 test 25 (60 fps) | not measured | `docs/PROGRESS.md` l. 637 |
| Learn ↔ Anki, Notebooks ↔ NotebookLM on the same task | **missing** | `docs/SUPERSET.md` l. 7: "the owner's part" |

## Findings

Severity: A = blocks a pass, B = a demanding user notices at once, C = polish.

### Privacy and staged states

| # | Sev | Finding | Proof |
|---|---|---|---|
| P1 | A | The owner's real folder path is in the picture: the owner's home folder path (name withheld) on every row | `import/sources-from-comparison-tools.png`; `import.mp4` 1–5 s |
| P2 | B | The owner's real user name and path are in a doc: the owner's home folder path (name withheld) | `docs/SECURITY.md` l. 287 (older phase, still in the repo) |
| P3 | B | The quiz is shown graded "Right." with an empty text field and no radio chosen. Either staged or a bug | `studio/quiz-graded.png` questions 1 and 3 |
| P4 | B | "Your AI laid out 60 cards in 4 phases" while the status line says NO AI RUNNING and Fill uses rules | `canvas.mp4` 7–9 s; `SUPERSET.md` l. 40 |
| P5 | B | The doc says one shipped plugin. The shot shows four "Invented Example" plugins plus Weekly Digest | `plugins/waiting-for-yes-rights.png`, `plugins.mp4` 3–5 s vs `PROGRESS.md` l. 723 |
| P6 | C | Demo marks are honest where they exist: "Demo data: invented council rows…", "to invented web pages (fixtures)", "· demo places" | `scoreboard-full-4.5s.png`, `research/answer-dead-end.png` |
| P7 | C | Shots come from four different builds. The sidebar says Numbers LATER and Add LATER in Learn, not elsewhere; Lab has 3 tabs in Notebooks and 6 in Studio | `learn/decks.png` vs `notebooks/chat-footnotes.png` vs `studio/tiles.png` |
| P8 | C | No real names of the owner in the invented records (Mara Lind, Noor, Lena Hart are invented) | all shots |

### Learn

| # | Sev | Finding | Proof |
|---|---|---|---|
| L1 | A | Browse: the Front column is clipped on both sides. Text starts mid-word ("ve split the bedtime out", "afor}} mentioned") | `learn/browse.png` |
| L2 | A | The forgetting map cannot be seen. WHAT SHOWS is closed, there is no legend, the brain is plain grey | `learn/brain-knowledge.png`; `learn.mp4` 17–22 s |
| L3 | A | `collection.anki21b` is refused. That is what current Anki exports by default, so a real Anki user's first import fails | `PROGRESS.md` l. 642 |
| L4 | B | The card changes width when it turns: three narrow lines as a question, two wide lines as an answer. The text jumps | `review-question.png` vs `review-answer.png`; `learn.mp4` 5→6 s |
| L5 | B | The occlusion picture grows by about 80 % between question and answer | `occlusion-question.png` vs `occlusion-answer.png` |
| L6 | B | Proposals break the spec's own quality rules: "Here is how I would approach the […] schema.", "Mara […] mentioned the bedtime last time" | `review-proposals.png`, `review-question.png` |
| L7 | B | Inbox says "Nothing to decide" and "To decide 0" above six card proposals | `review-proposals.png` top right |
| L8 | B | Cards have no context: "What is the risk?" → "mostly in the sleep score…" in a deck called Projects | `learn.mp4` 1–4 s |
| L9 | B | Each proposal shows the same sentence three times (cloze, full, quote) | `decks.png` lower half |
| L10 | C | Statistics disagree with the deck list: Biology has 0 due yet 89 % recall is listed; Chemistry (7 due) is absent | `stats-calm.png` vs `decks.png` |
| L11 | C | Review calendar has no months and no scale. "Due · next 30 days" is one tall bar and dust | `stats-calm.png` |
| L12 | C | The retention slider is the system's blue control | `options.png` |
| L13 | C | "Optimise" is offered at 888 of 1,000 reviews | `options.png` |
| L14 | C | One empty frame between the particle break-up and the back side | `/private/tmp/critic8a/learn/flip.jpg`, about 3.2 s |
| L15 | C | Seed typo "the the archivist"; raw `{{c1::…}}` in the list | `browse.png` |

### Notebooks

| # | Sev | Finding | Proof |
|---|---|---|---|
| N1 | A | Audio overview has no audio. The page says "CORTEX did not call any voice service". The list item asks for a local voice or an own key, and interrupt while it plays | `notebooks.mp4` 19–24 s; `audio-script.png` |
| N2 | A | Quiz questions are not English: "What is I think the replication test?", "What is simpler option?". No multiple choice is shown | `notebooks/quiz.png` |
| N3 | A | "What is missing?" lists the assistant's own "Want me to start with the SQLite schema?" as open questions and offers "Look it up on the web…" for them | `what-is-missing.png` |
| N4 | A | Compare shows only "agreements" that are the same stock sentence twice. No contradiction is on screen | `compare.png` |
| N5 | B | Mind map nodes are filler words: "mind", "time", "mentioned", "after", "down", "existing", "Short answer". It is plain SVG, not the particle look the spec names | `mindmap.png` |
| N6 | B | The chat does not answer "Why…". It lists four quotes, two of them about other things | `chat-footnotes.png` |
| N7 | B | The script reads "And there is more: The assistant said, 22 November 2026: …" fourteen times. "480 of about 450 words" | `audio-script.png`, `notebooks.mp4` 20 s |
| N8 | B | Opening a source squeezes the page: the Studio tiles shrink and the question chips fall into one column | `notebooks.mp4` 5→6 s |
| N9 | B | The interrupt field sits in the middle of the script and script lines show under it | `notebooks.mp4` 19–22 s |
| N10 | B | Slides: no chart on any slide though the tile says "with charts from the data"; slide 2 cuts its last line | `slides.png` |
| N11 | C | Raw record ids (`rec_01M95…`) and "(claimed)" shown to the reader | `notebooks.mp4` 6 s; `studio/report.png` right column |
| N12 | C | "Mind map" is listed twice under Saved | `notebooks.mp4` 18 s |
| N13 | C | The demo record is one template with nouns swapped. Every output looks broken because of it | all Notebooks shots |

### Canvas, Collections, Outliner

| # | Sev | Finding | Proof |
|---|---|---|---|
| C1 | B | Arrow labels sit on top of card text: `relates_to` and `contradicts` cover words of the next card | `canvas/board.png` |
| C2 | B | Link types are raw identifiers (`relates_to`, `fixed_by`, `part_of`) | `canvas/arrow-types.png` |
| C3 | B | Fill preview: phase headings printed twice on top of each other, group frames cut through cards, text unreadable at 42 % | `canvas/fill-preview.png` |
| C4 | B | Preview footer says "4 cards", header says 60. Board picker says "· 5", footer says "6 cards" | `fill-preview.png`, `board.png` |
| C5 | B | The preview starts half-way down an empty board | `canvas.mp4` 4–6 s |
| C6 | C | A card's excerpt repeats its title | `board.png` |
| C7 | B | Books table: the ISBN column is cut at the window edge ("ISE", "97"); the ghost value "2026-12-01 ✦ ?" is cramped and its chip is cut | `collections/table.png` |
| C8 | B | Gallery: nine random dot fields that mean nothing, each "0 mentions" — while Fill claims values come from mentions | `collections/gallery.png` |
| C9 | B | The calendar proof shot is an empty month with no weekday names | `collections/calendar.png` |
| C10 | B | "Suggestions" shot is one film with one ghost value and no evidence sentence | `collections/suggestions.png` |
| C11 | C | The history panel covers the view switcher | `collections/history.png` |
| C12 | C | The filter placeholder looks like an active filter | every Collections shot |
| C13 | C | Board: the fourth column is cut at the edge | `collections.mp4` 3–6 s |
| C14 | C | Outline shows raw `!((blk_ms68dkn9zh))` in the sentence; the ⌘⇧C hint glyph is faint | `outline/embed-and-reference.png` |
| C15 | C | The outline film never shows the 2-second sealing or a version change | `outline.mp4` |

### Studio, Research, Reader

| # | Sev | Finding | Proof |
|---|---|---|---|
| S1 | A | Quiz: "What is Then the device database?". Options are sentence fragments ("changes between", "never") | `studio/quiz-graded.png` |
| S2 | B | Whole questions turn green or red. Spec 08 rule 2 keeps green for verified and red for a broken seal | `studio/quiz-graded.png` |
| S3 | B | The report is sans-serif. Spec/10 and 13 test 17 put the serif in Scoreboard and Studio reports | `studio/report.png` |
| S4 | B | The summary opens with "Then the device database is the truth…" — a sentence torn from its context | `studio/report.png` |
| S5 | C | Tiles re-flow from five to three columns when a source opens | `studio.mp4` 6–7 s |
| R1 | B | Answer line "KNOWN: This is the whole pitch of Fieldbook in one line." says nothing about the question | `research/answer-dead-end.png` |
| R2 | C | Source numbers in the right column sit in wide empty boxes; the web chips are too small to read | `research/answer-dead-end.png` |
| R3 | B | No run against the real web was ever made | `SUPERSET.md` l. 190 |
| D1 | C | The Reader's message "Highlighted. Press N to add a note in the margin." stays on the Daily Review page | `reader.mp4` 8 s |
| D2 | C | The margin note field is far smaller than the body type | `reader/margin-note.png` |

### Launcher, Plugins, Importers

| # | Sev | Finding | Proof |
|---|---|---|---|
| X1 | B | Garbled text in the sidebar: "This list -M3AR FW*K1>" | `import/sources-from-comparison-tools.png` |
| X2 | B | All fifteen tools stand under the heading "VOICE & FILES" | same shot |
| X3 | B | Launcher results show raw Markdown: `[[Atlas]]`, "# Atlas", "- Talked…", "TODO", file names like `2026_03_03` | `launcher/search-atlas.png`, `ask-answer-with-sources.png` |
| X4 | B | The `?` answer is "Closest passages in your record: [1] [2] [3] [4] [5]." Five are named, three are shown, the window cuts the rest | `ask-answer-with-sources.png` |
| X5 | C | The mode sign is drawn twice ("?  ? what did…", ">  >") | `launcher/*.png` |
| X6 | C | The last result row is cut by the window | `search-atlas.png`, `commands-with-plugins.png` |
| X7 | B | No frame shows the launcher over another app, and none shows the press. Global ⌥Space cannot be judged | `launcher.mp4` (640×480 web view only) |
| X8 | B | Plugin status in green and red text | `plugins/waiting-for-yes-rights.png` |
| X9 | B | The Touch-ID yes is never on screen. "Allow and switch on…" is not pressed in the film | `plugins.mp4` |
| X10 | C | The import film cuts to the "Welcome, Demo" start film in the middle | `import.mp4` 0 s and 5 s |
| X11 | C | "Open plugins" in lower case next to "Open Inbox" | `commands-with-plugins.png` |

### Lab views and CRT start

| # | Sev | Finding | Proof |
|---|---|---|---|
| V1 | B | The one sentence the views show is word junk: "Both talk about ahead and go." and "Leave Ok, go ahead with the progress." | `candidates-full-4.0s.png`; `tree.mp4` 0–8 s |
| V2 | B | Scoreboard turned: "MONTHS SINCE CONNECTED · 13" prints over "OPEN QUESTIONS CLOSED · BY SPACE"; "too few" under "BY SPACE"; dot rows leave their labels | `scoreboard.mp4` 3–5 s; `scoreboard-full-4.5s.png` |
| V3 | C | "MODEL-C 37 %" sits inside the lines; the axis says "50 %" and "25" | `scoreboard-full-4.5s.png` |
| V4 | C | Spectrum: the session title covers the "+10 min" mark and the first points; small fans overlap when turned | `spectrum-full-7.0s.png`; `multiples.mp4` 3–4 s |
| V5 | C | The tree's crown is one dark green mass; single branches cannot be told apart | `tree.mp4` |
| V6 | C | The window title says "cortex — Brain" on every Lab view | all Lab shots |
| V7 | B | CRT letter: about 9 px type, every line underlined, set in the upper left of an empty screen | `crt-boot.mp4` 0–3 s |
| V8 | C | CRT numbers disagree: "you hold 20,000 in all" and "20,001 entries waiting for the seal"; "226 new lessons today" | `crt-boot.mp4` 3 s |

### Docs

| # | Sev | Finding | Proof |
|---|---|---|---|
| K1 | B | `docs/CHECKLIST.md` phase 8 is the old list (no Learn, no Notebooks lines) and nothing is ticked | `CHECKLIST.md` l. 210–226 |
| K2 | B | `docs/PROGRESS.md` has no Notebooks section; only D-060 describes it | `PROGRESS.md` l. 617–742 |
| K3 | B | No test run is recorded for the merged phase-8 state | `PROGRESS.md` (last counts are from phase 4) |
| K4 | C | `docs/SUPERSET.md` has no part for Learn or Notebooks | `SUPERSET.md` l. 6–7 |

## Would a demanding first user prefer it to the original?

- **Anki → Learn:** not yet. The scheduler and import are claimed at Anki level and the tests are there. But the
  default Anki file is refused, formulas show as text, the card browser is broken on screen, and the one thing
  Learn has over Anki (the forgetting map) cannot be seen. Source chips on cards are a real plus.
- **NotebookLM → Notebooks:** no. NotebookLM's draw is the spoken overview and a written answer. Here there is
  no sound and no written answer.
- **Obsidian Canvas / Heptabase → Canvas:** close for simple boards. Typed links and the damaged-file screen
  are better. Drawing comfort is behind.
- **Notion / Tana / Capacities → Collections:** behind for daily use (one cell at a time, no formulas). Value
  history is better.
- **Logseq / Roam → Outliner:** behind. No block selection, no queries, references shown under the block.
- **Perplexity → Research:** the split of own record and web and the dead-end mark are better ideas. The
  answer itself is a list, and it has never met the real web.
- **Readwise Reader → Reader:** a pleasant reading page and a good Daily Review. Far fewer sources.
- **Raycast → Launcher:** only for the record. No apps, no files, no fuzzy match.

## (a) Builders can fix

1. Remove the real path from the importer shots and film (P1); re-shoot from a neutral folder. Take the user
   path out of `docs/SECURITY.md` (P2).
2. Fix the Browse column (L1).
3. Make the forgetting map visible: open WHAT SHOWS → Colour → Knowledge in the shot and the film, add a
   legend, label a weak region (L2).
4. Read `collection.anki21b` (L3). Add KaTeX and code highlighting, or mark the line partly in the docs.
5. Keep the card and the occlusion picture the same size on both sides (L4, L5).
6. Fix the quiz maker in Notebooks and Studio: no "What is I think…", real options, no grading of empty
   answers (N2, S1, P3).
7. Filter stop words from the mind map; drop assistant offers from "What is missing?"; show at least one
   real contradiction in Compare or hide the tile until it can (N3–N5).
8. Build a demo record with varied, sensible text. The template record makes every output look broken (N13,
   L6, L8, V1).
9. Give the audio overview a voice. `say` already renders for Studio; use it in Notebooks, with a player and
   the transcript beside it. Until then call the tile "Script" (N1).
10. Fix every overlap: canvas arrow labels, fill-preview headings, Scoreboard when turned, Spectrum title,
    history panel, interrupt field (C1, C3, V2, V4, C11, N9).
11. Fix the garbled sidebar sentence and the "VOICE & FILES" heading (X1, X2).
12. Render Markdown in launcher results; show all cited passages or cite only those shown; let the window grow
    (X3, X4, X6).
13. Bring colours back to spec 08 rule 2: quiz, plugin status, system slider (S2, X8, L12). Decide and record
    the red and green in Research.
14. Set the Studio report in the editorial serif, or change the spec line by a recorded decision (S3).
15. Make the CRT letter larger and centred, without underlines; make its numbers agree (V7, V8).
16. Say "Laid out by rules" where no model ran (P4). Show friendly link names (C2). Hide raw ids (N11, C14).
17. Fix "Nothing to decide" over six proposals (L7). Show a proposal's sentence once (L9).
18. Fix cut columns and rows: ISBN, board column, slide 2 (C7, C13, N10).
19. Film what is claimed but not shown: the Touch-ID yes, the launcher over another app, an `.apkg` import,
    Fill from record with its evidence sentence, the 2-second seal in the outliner (X9, X7, C10, C15).
20. Measure and write down: 13 test 18, 15 test 25, and one full test run of the merged state (K3).
21. Bring `CHECKLIST.md`, `PROGRESS.md` (Notebooks section) and `SUPERSET.md` (Learn, Notebooks) up to date
    (K1, K2, K4). Re-shoot all phase-8 pictures from one build (P7).

## (b) Only the owner can supply or decide

1. Side-by-side screenshots with the real tools on the same task: Anki, NotebookLM, Obsidian Canvas, Notion
   or Tana, Logseq, Perplexity, Readwise Reader, Raycast. The acceptance line asks for them.
2. Spec 15 test 2: import a CORTEX `.apkg` into current Anki and record the result.
3. A model for the service (built-in or a key). Without it Notebooks, Studio, Research and Fill stay extracts.
   Or decide that phase 8 is accepted as "No AI" and say so in the spec.
4. A voice for the audio overview: the Mac's voice, or an own ElevenLabs key.
5. A real search provider for Research and one run against the real web.
6. Real exports from the fifteen tools (or a few of them) to check the importers.
7. The LongMemEval run and where it is published.
8. Whether green and red in Research and plugin status are wanted (a change to spec 08 rule 2).
9. Whether the SVG mind map is accepted in place of the particle look (D-060).
10. Whether to accept phase 8 below 8/10, as was done for spec 23.

## What cannot be judged from the material

- Whether any test passed. I read test code; no log of a phase-8 run is in the repo.
- Frame rate. The films are rendered frame by frame in film mode; they do not show live speed.
- The launcher as a system-wide window, its 100 ms opening, and ⌥Space conflicts.
- The sandbox itself (no network, no files) and the Touch-ID step.
- Whether `.apkg` import and export work with real Anki files and real media.
- FSRS correctness beyond what the test names claim.
- Calm and Off for most views (only Learn statistics, Candidates, Tree and CRT have such shots).
- Sound of any kind.
- The 50 screenshots I did not open at full size (mostly second states of screens I did open).
