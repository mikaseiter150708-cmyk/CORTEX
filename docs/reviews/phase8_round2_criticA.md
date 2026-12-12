# Phase 8 "Superset I – thinking and learning" — critic A, round 2

Date: 2026-12-06. Read-only review. I built nothing, ran nothing, called no service.
I opened 34 screenshots of `docs/screenshots/phase8/` at full size and made frame sheets of all 16 films in
`docs/videos/phase8/` (12 frames per film). My sheets are in `/private/tmp/critic8r2/`.
I read the two change lists, D-081, and checked the named tests and docs by search.

## Verdict

| | Round 1 | Round 2 |
|---|---|---|
| **Overall, as the material stands** | 5.5 | **5.8** |
| **Overall, owner-only items waived** | — | **6.3** |

**Not a pass. The owner's bar is 7.0.**

What moved: Notebooks went from nonsense to readable, sourced output with a real voice file. Learn's broken
Browse list, card jump, statistics and Inbox count are fixed on screen. The launcher shots are clean. The
real folder path is gone from the pictures.

What holds it under 7:

1. **Half of the rework has no picture.** Canvas, Collections, Outliner, Lab views and CRT start are "code
   done, not re-shot". Nine of sixteen films are from the old build and now contradict the new shots.
2. **The rules path still writes junk cards and quizzes.** "What is Nothing?", "What are Two points?",
   quiz options "between" and "read". This path is what a user without a model gets.
3. **Three proof claims are wrong.** `notebooks/evidence.png` is the same file as `chat-footnotes.png`.
   The garbled sidebar text (X1) is still in two re-shot pictures. Slides still spill out of their boxes.
4. **Measurements and a test log of the merged state are still missing** (13 test 18, 15 test 25, K3).

## Scores per area

| Area | R1 | R2 | Why |
|---|---|---|---|
| Learn | 6.5 | 7.0 | Browse, card size, stats, slider, Inbox count fixed on screen. Forgetting map still reads white. Junk cards remain. Film is old. |
| Notebooks | 4.5 | 6.5 | Model chat, quiz, compare, gaps, mind map and audio are sensible and sourced. Cards tile is junk, slides overflow, evidence shot is a duplicate. |
| Canvas | 6.5 | 6.5 | Fixes are code only. Fill preview (C3–C5) not fixed. Film still says "Your AI laid out". |
| Collections & types | 6.5 | 6.5 | Fixes are code only. Old pictures and film unchanged. |
| Outliner | 6.5 | 6.5 | Fixes are code only. No seal in the film. |
| Studio | 5.5 | 6.0 | Serif report and honest "Extract" label. Quiz still fragments, mind map still filler words, raw id in the source panel. |
| Research | 6.5 | 6.5 | Chips better. The answer still skips the record's own decision. Fixtures only. |
| Reader + Daily Review | 7.0 | 7.0 | Unchanged. |
| Launcher | 6.0 | 6.5 | Shots clean. Film is old and shows the old faults. No global-window proof. |
| Plugin API | 6.5 | 6.5 | Unchanged. Green and red status stay. |
| Importers | 6.0 | 6.0 | Path fixed. Garbled text and wrong heading stay. One proof shot is a bare brain. Film removed. |
| Candidates + Hypothesis tree | 6.0 | 6.0 | Not re-shot. |
| Scoreboard | 5.5 | 5.5 | Fix is code only. |
| Session Spectrum | 6.5 | 6.5 | Fix is code only. |
| CRT start | 5.5 | 5.5 | Fix is code only. Film shows the old tiny letter. |
| Acceptance line, as it stands | 3.0 | 3.0 | No side-by-sides, no LongMemEval, tests 13/18 and 15/25 not measured. |
| Acceptance line, owner items waived | — | 5.5 | Left for builders: the two measurements and one test log of merged main. |
| Honesty of the docs | 8.0 | 7.5 | Still frank about gaps. Three claims do not match the pictures. |

The waived overall (6.3) is the mean of the fifteen feature areas. The as-it-stands score also weighs the
acceptance line.

## Checklist of round-1 findings

fixed = seen in a picture or film frame. code = a test or source exists, no picture. Paths are under
`docs/screenshots/phase8/` unless stated.

### Privacy and staged states

| # | State | Proof |
|---|---|---|
| P1 real path in importer shot and film | fixed | `import/sources-from-comparison-tools.png` shows `/tmp/cortex-demo/exports/…`; `import.mp4` removed |
| P2 real path in `docs/SECURITY.md` | fixed | search of `docs/` finds no such line there. But see new defect G1 |
| P3 quiz graded with empty answers | **not fixed on screen** | `studio/quiz-graded.png`: question 1 "RIGHT." and question 2 "NOT QUITE." with no radio chosen. Question 3 says "NOT ANSWERED". Test exists (`app/src/studio/StudioPage.tsx`, `notebooks/OutputView.tsx`) |
| P4 "Your AI laid out" with no AI | code | `crates/cortex-core/tests/fill_model.rs`. `canvas.mp4` (my sheet, row 2–3) still says "Your AI laid out 60 cards" |
| P5 one plugin in doc, five in shot | not fixed | `plugins/waiting-for-yes-rights.png` |
| P7 shots from different builds | not fixed | Learn badge "10" in `learn/decks.png`, "9" in `learn/brain-knowledge.png`, none in `notebooks/*.png`; films from the old build |

### Learn

| # | State | Proof |
|---|---|---|
| L1 Browse column clipped | fixed | `learn/browse.png` |
| L2 forgetting map not visible | partly | `learn/brain-knowledge.png`: legend and open fold show. The brain is still white. No label carries "· fading · N % recall". The colour box cuts "Knowledge"; "Machine" is cut to "Ma" |
| L3 `collection.anki21b` refused | code | `crates/cortex-core/tests/learn.rs` l. 1223. The package is built by the test, not exported by Anki |
| L4 card width jumps | fixed | `learn/review-question.png` vs `review-answer.png`. The question still moves up about 130 px |
| L5 occlusion picture grows | fixed | `learn/occlusion-question.png` vs `occlusion-answer.png` |
| L6, L8 poor proposals, no context | partly | `learn/browse.png`: "What is Nothing?", "What is Staying?", "What is Monthly first?" |
| L7 "Nothing to decide" | fixed | `learn/review-proposals.png`: "4 to decide" |
| L9 sentence three times | fixed | `learn/review-proposals.png` |
| L10, L11 statistics | fixed | `learn/stats-calm.png` |
| L12 blue slider | fixed | `learn/options.png` |
| L13 Optimise too early | fixed | `learn/options.png`: "50 of 1000 reviews; optimising starts at 1000." |
| L14 empty frame in the turn | code | `learn.mp4` is the old film |
| L15 raw cloze, typo | fixed | `learn/browse.png` |

### Notebooks

| # | State | Proof |
|---|---|---|
| N1 no audio | fixed | `notebooks/audio-player.png` (Play, 0:46 / 2:14, "Read by this Mac's own voice"); `notebooks.mp4` row 3. I cannot hear it |
| N2 quiz not English | fixed (model) | `notebooks/quiz.png`. All five questions ask for a number |
| N3 assistant offers as open questions | fixed | `notebooks/what-is-missing.png` |
| N4 Compare without contradiction | fixed | `notebooks/compare.png`. Found by the rules, not the model. The page says so |
| N5 mind map filler words | fixed in Notebooks, **not in Studio** | `notebooks/mindmap.png` good, flat, plain SVG. `studio/mindmap.png`: "between", "read", "run", "add", "built" |
| N6 chat does not answer | fixed | `notebooks/chat-footnotes.png` |
| N7 repeated script, over length | fixed | `notebooks/audio-script.png`: "389 of about 450 words" |
| N8 layout squeeze | fixed | `notebooks.mp4`, frame 3 of my sheet: source panel over the Studio column. **`notebooks/evidence.png` is not the proof**: it is byte-identical to `chat-footnotes.png` |
| N9 interrupt field in the script | fixed | `notebooks/audio-script.png` |
| N10 slides: no chart, cut line | partly | `notebooks/slides.png`: charts on slides 2–3. Slide 4 ("Vector clocks") and slide 5 (last line) spill over the box border |
| N11 raw ids | fixed in Notebooks, **not in Studio** | `studio/report.png` right panel: `rec_01M96JZR…` |
| N12 "Mind map" twice | fixed | every Notebooks shot |
| N13 template record | fixed | all Notebooks and Learn shots; `demo/src/talk.rs` |

### Canvas, Collections, Outliner

| # | State | Proof |
|---|---|---|
| C1, C2, C6 | code | `app/src/board/model.test.ts`. `canvas.mp4` still shows `relates_to` on the cards |
| C3, C4, C5 fill preview | not fixed | builders say so |
| C7–C13 | code | `collections/model.test.ts`. `collections.mp4` still shows dot galleries with "0 mentions" and the empty calendar |
| C14 | code | `outline/model.test.ts` |
| C15 | not fixed | builders say so |

### Studio, Research, Reader

| # | State | Proof |
|---|---|---|
| S1 quiz fragments | partly | `studio/quiz-graded.png`: gap sentences read well. Options are still "between", "read", "relays encrypted" |
| S2 green/red verdicts | fixed | `studio/quiz-graded.png`, `notebooks/quiz.png` |
| S3 report not serif | fixed | `studio/report.png`. `studio.mp4` still shows the sans report |
| S4 torn opening | partly | `studio/report.png`: "Then the device database is the truth…" moved from Summary to Status |
| S5 tiles re-flow | fixed in the shot | `studio/report.png`. Old film still re-flows |
| R1 answer says nothing | partly | `research/answer-dead-end.png`: the pitch line is gone. The record's own "We decided on Tauri 2" (source 6) is not in the answer |
| R2 chips | fixed | same shot |
| R3 no real web run | owner | — |
| D1, D2 | not fixed | not touched |

### Launcher, Plugins, Importers

| # | State | Proof |
|---|---|---|
| X1 garbled sidebar text | **not fixed** | `import/sources-from-comparison-tools.png`: "This list comes lX+L2="; `plugins/what-can-leave-plugin-domains.png`: "Your folders show in 9GX L2=Q7 V& 0<O5CT#…". The change list says "no longer seen" |
| X2 "VOICE & FILES" heading | not fixed | same import shot |
| X3 raw Markdown | fixed in shots | `launcher/search-atlas.png`. `launcher.mp4` still shows `[[Atlas]]` and "- Talked" |
| X4 five named, three shown | fixed in shots | `launcher/ask-answer-with-sources.png`. Film still shows "[1] [2] [3] [4] [5]" |
| X5 mode sign twice | fixed | same shot ("ASK") |
| X6 last row cut | fixed | `launcher/search-atlas.png` |
| X7, X9, X10, X11 | not fixed | builders say so |
| X8 green/red plugin status | not fixed | `plugins/waiting-for-yes-rights.png` |

### Lab views, CRT start, docs

| # | State | Proof |
|---|---|---|
| V1 | cannot judge | Lab pictures are from 4 December |
| V2, V3, V4, V6 | code | no picture |
| V5 | not fixed | — |
| V7, V8 | code | `app/src/crt/crt.test.tsx`. `crt-boot.mp4` shows the old small underlined letter |
| K1 CHECKLIST | fixed | `docs/CHECKLIST.md` l. 210–233 |
| K2 PROGRESS Notebooks | fixed | `docs/PROGRESS.md` l. 744 |
| K3 test run of merged state | partly | counts stand in the two change lists, per branch. None for merged main in `docs/PROGRESS.md` |
| K4 SUPERSET Learn, Notebooks | fixed | `docs/SUPERSET.md` l. 132, 155. The Learn list still says `anki21b` "was refused" |

## New defects and regressions

| # | Sev | Finding | Proof |
|---|---|---|---|
| G1 | B | Privacy: the round-1 verdict itself quotes the owner's real user name and folder path (its P1 and P2 rows). An older review names a real worktree folder | `docs/reviews/phase8_criticA.md` P1, P2; `docs/reviews/sec23_round4_criticA.md` l. 3 |
| G2 | B | The "Cards" tile in Notebooks makes junk: "What is Nothing?", "What are Attachments wait until notes?", "What is Since the replay?", "What is Ninety days?", "What are Two points?". Raw `{{c1::notes}}` shows | `notebooks/card-suggestions.png` |
| G3 | B | Slides: text runs out of the slide box on slides 4 and 5 | `notebooks/slides.png` |
| G4 | B | Proof shot is a bare brain with no interface | `import/search-atlas-across-tools.png` |
| G5 | B | Card proposals marked "duplicate · 100 %" are still offered, with "Merge" | `learn/review-proposals.png`, `learn/decks.png` |
| G6 | B | Studio mind map: labels overlap at the top ("devices" on "local-first", "example" on "fieldnotes"); a cut button edge at the top right | `studio/mindmap.png` |
| G7 | C | Quiz radio buttons are the system's blue control | `notebooks/quiz.png` |
| G8 | C | Compare: the title is cut and "Back to the chat" is clipped at the edge | `notebooks/compare.png` |
| G9 | C | Three sources share one title, "Why did we stop storing the change log as one JSON file?" | every Notebooks shot |
| G10 | C | Browse says "8 cards"; the interval chart counts 59 | `learn/browse.png` vs `learn/stats-calm.png` |
| G11 | C | "What can leave this Mac" says "Research web search · not built"; Research offers "Search the web" | `plugins/what-can-leave-plugin-domains.png` vs `research/answer-dead-end.png` |
| G12 | C | Studio still shows "Audio briefing · Needs an AI model" while Notebooks reads aloud | `studio/quiz-graded.png` |
| G13 | C | Docs point at removed files | `docs/SUPERSET.md` l. 212 (`studio/audio-needs-model.png`) |
| G14 | B | Films and pictures disagree: `learn.mp4` (old record, "What is the risk?"), `launcher.mp4`, `canvas.mp4`, `studio.mp4`, `crt-boot.mp4` show faults the change lists call fixed | my sheets `learn.jpg`, `launcher.jpg`, `canvas.jpg`, `studio.jpg`, `crt-boot.jpg` |
| G15 | B | Model path is slow and blocks: 8 s to 11 min per call, and a long call holds the single writer | `docs/reviews/phase8_rework_round1_n.md`, "Not done" |
| G16 | C | The launcher's `?` still gives no answer, only "Closest passages" | `launcher/ask-answer-with-sources.png` |

Privacy sweep: no real name or real path in any picture or film frame I opened. `docs/` holds no real path
outside the two review files in G1. Code uses invented paths only (`/Users/x`, `/Users/lena`).

D-081 check: the test switch is behind `cfg(all(feature = "test-unlock", debug_assertions))` in
`crates/cortex/src/builtin_api.rs`. `scripts/check_no_test_unlock.sh` exists. I did not run it.

## (a) Builders can fix

1. Re-shoot Canvas, Collections, Outliner, Lab views and CRT start from the merged build. Re-film `learn`,
   `launcher`, `canvas`, `collections`, `outline`, `studio`, `research`, `crt-boot` and the import film (G14).
2. Fix the rules card and quiz maker: no "What is Nothing?", no single-word options, no raw cloze marks
   (G2, L6, S1). Or send both through the model and hide the tile without one.
3. Fix the garbled sidebar sentence and wait for it before each shot (X1). Fix "VOICE & FILES" (X2).
4. Make the forgetting map read: more carded entries in the demo record, a labelled weak region, no cut
   controls (L2).
5. Replace the wrong proof shots: a real evidence-panel picture (N8), a real cross-tool search picture (G4),
   a quiz picture where the chosen answers and the blank one show (P3).
6. Keep slide text inside the slide (G3, N10). Fix the Studio mind map words and overlaps (N5, G6). Hide the
   raw id in Studio (N11).
7. Remove the real path and name from `docs/reviews/phase8_criticA.md` and the worktree name from
   `docs/reviews/sec23_round4_criticA.md` (G1).
8. Measure 13 test 18 and 15 test 25. Record one full test run of merged main in `docs/PROGRESS.md` (K3).
9. Do not offer 100 % duplicates as proposals (G5).
10. Let Research use the record's own decision in the answer (R1). Shoot one model answer.
11. Fill preview (C3–C5), outline seal in the film (C15), plugin status colours (X8), plugin count in the
    doc (P5), Reader notes (D1, D2).
12. Small: token-styled radios (G7), compare header (G8), distinct source titles (G9), card counts (G10),
    the "not built" row (G11), Studio audio tile (G12), dead doc links (G13).
13. Free the writer during a model call and show progress (G15).

## (b) Only the owner can supply or decide (waived in the 6.3)

Side-by-sides with the original tools. Anki export test 2 and a real `anki21b` file. A real web search
provider. Real exports of the fifteen tools. LongMemEval. A voice key. Colours (red in Research and plugin
status). The mind map look (SVG or particles).

## What cannot be judged

- Whether any test passes on merged main. I read test code and the builders' counts.
- Sound. The voice file is claimed and a player shows; I did not hear it.
- Every "code done" fix without a picture: C1, C2, C6–C14, V2–V4, V6–V8, L14, P4.
- Frame rate, the global launcher window, the sandbox, the Touch-ID step.
- How the model path behaves in a release build with normal memory limits. The shots come from a debug
  build with a relaxed limit (D-081).
- Screenshots I did not open at full size (Reader, most Canvas and Collections, Lab views): the builders
  list them as not re-shot.
