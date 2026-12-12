# Phase 4 "Connection to the AI" – round 4 verdict of critic A

Date: 2026-12-06. Repo `main` at dff8e5c. Judged from `docs/screenshots/phase4/*.png` (58), `phase4-carry/*.png` (12), `phase4-builtin/*.png` (12), the twelve films in `docs/videos/phase4/` (frames extracted to `/private/tmp/critic4r4/`), `docs/BUILTIN_AI.md` and `docs/reviews/builtin_notes_for_critic.md`, against `spec/10_phasen.md` 147–164, `spec/08`, `09`, `22`, `25` and the quality bar of `spec/01`. The two round-4 change lists were used as claims only. Each claim was checked against an image, a film frame or the named test in the source. Nothing was built or run. No AI and no network service was called. Shots marked staged / store / service refuses count as design proof only. A named test counts as "a test exists", not as "it passed".

## Overall

- **With the owner items (b) waived: 8.0 / 10.** A pass, with no margin.
- **As the material stands: 7.5 / 10.** No pass. The phase's own acceptance line (video of a lesson injected and followed in Claude Code) is still not in the material, test 10 is open, and no answer written by a real model is on screen.

Round 1 was 6, round 2 was 7, round 3 was 7.5 (8 at the lower edge with the waiver).

What moved up: the tutorial keeps its form after every Undo, the undo film starts cleanly, the lesson film has no 45 ms frames and shows the banner leave, the answer film shows sources after the sentence, Set-Up has a clean first run and a real WILL DISCONNECT, Memory has Edit and Forget, Activity exists.

What keeps it at 8.0 and not higher:

1. Two proof files of carry over are broken. `context-menu.png` is a browser error page. `preview-hidden-local-only.png` shows a full sheet with Copy, not the empty hidden block it is named for.
2. A person's name stands in clear text in a block marked "BUILT FOR A CLOUD MODEL" (same file).
3. No image or film was taken on the merged `main`. The two sets come from two branches and three records.
4. New visible defects: the tutorial's brain goes about 37 % darker at step 4 and stays dark; a ghost "cortex" wordmark stands behind the wheel in all three undo films.
5. The built-in model's 30 notes are all empty. The catalogue still says "waiting".

## 1. Scores per area

| Area | Round 1 | Round 2 | Round 3 | Round 4 as it stands | Round 4 with (b) waived |
|---|---|---|---|---|---|
| Your AI column & talk-to-it | 6 | 7 | 8 | 8 | 8.5 |
| Set-Up screen | 7 | 7.5 | 8 | 8.5 | 8.5 |
| Recall Log & Memory Inspector | 7 | 7.5 | 8 | 8.5 | 8.5 |
| Tutorial | 5 | 6 | 7.5 | 8 | 8 |
| The four animations | 6.5 | 7 | 7.5 | 8 (thinks 8, answers 8, new lesson 8.5, undo 7.5) | 8 |
| Carry over | 6.5 | 7 | 8 | 7.5 | 7.5 |
| Built-in AI | 5 | 6 | 7 | 7.5 | 8 |
| **Overall** | **6** | **7** | **7.5** | **7.5** | **8.0** |

Carry over went down. The product may be fine, but two of its four new proofs do not show what they claim, and one shows a possible privacy defect.

**Notes task of the built-in AI (spec 22 §6): 1 / 10.** See section 5.

## 2. Do the two sets show one product?

Mostly yes in look and wording. The same question gives the same answer in stills and films ("First mention: 2 March 2026, in your own words", `ai-answer.png`, `aianswer.mp4` 2.0 s). Same sidebar, same lens, same model dropdown, same message head "YOUR AI · No AI · time", "DEMO CORPUS" everywhere.

Visible differences:

| Difference | Tutorial-branch stills | Films-branch films and stills |
|---|---|---|
| Activity icon top right of the canvas | absent (only the ⊙ icon, `ai-answer.png`, `tutorial.png`) | present (bar icon beside ⊙, every film, e.g. `undo.mp4` 0 s) |
| Record | 50,000 entries, 5 sources, time axis 1 Mar – 25 Nov 2026, "You · 2" | 50,051 entries, 10 sources, 20 Nov 2025 – 6 Dec 2026, "You · 614", "Review · 906" |
| Spaces | none in `ai-*.png`; "CLINIC 42" in the carry shots of the same round | none |
| Canvas labels | "CLAUDE.AI CHATS 313", "PEBBLE", "ORBIT" | also "ANTIGRAVITY CHATS 2", "CLAUDE CODE CHATS 2", "QUICK CAPTURE CHATS 128" |

Seven carry shots are still round 3's (`preview-sheet.png`, `preview-refresh-*.png`, `choose-list.png`, `copy-*.png`, `settings-carry-copy.png`): a third record (50,065 entries, "CLINIC 26", "Review · 918"). `recall-log-over.png`, `recall-log-empty.png`, `memory-empty.png` and `learn.png` are also round 3's.

So no shot proves the merged build. The films' changes (banner as label blocker, camera closer on a small form, sources reveal) and the tutorial's changes (camera held, labels clear of the histogram, lit rings) touch the same canvas code. Their meeting is in no image.

## 3. Checklist: round-3 defects and section 4(a)

### Section 4(a) of round 3

| # | Round-3 item | Status | Proof |
|---|---|---|---|
| 1a | Tutorial: camera and form after Undo of step 2 | **Fixed.** View cube "L", brain in its form, labels apart, through steps 3–6 | `tutorial-step2-undo.png`, `tutorial-step3.png`, `tutorial-step4-undo.png`, `tutorial-step5-undo.png` |
| 1b | Step 1: eight entries visibly light up | **Partly.** A ring mark and a tag "8 LIT" stand at the stem's end. The eight rings lie on one spot and read as one white scribble; no eight entries can be told apart. The brain above is near black | `tutorial-step1.png` (mark at about x 825, y 790 of 1440 × 900) |
| 1c | Step list and label in the table builder | **Fixed.** List, "TUTORIAL · DEMO CORPUS", "go back now" | `tutorial-step2.png` |
| 1d | Record id over an Undo of step 4 | **Fixed.** RECORD `rec_1501` in both; HISTORY names v1–v3 | `tutorial-step4.png`, `tutorial-step4-undo.png` |
| 1e | "Opened:" only for things opened | **Fixed** ("Corrected:", "Merged:", "Refreshed:", "Opened: Table builder") | `tutorial-step5.png`, `tutorial-step6.png`, `tutorial-step2.png` |
| 1f | Filled "Leave the tutorial" | **Fixed** | `tutorial-step6.png`, `tutorial-done.png` |
| 2 | Undo film: morph start (branches vanish, white tips, empty stretch) | **Fixed.** Frames 18–41 fade evenly; no white marks, no empty stretch. Same in Calm | `undo.mp4` 0.3–0.7 s, `undo-calm.mp4`, `undo-morph-start-round3-vs-round4.png` |
| 3 | New-lesson film: ~45 ms frames | **Fixed by the builders' numbers** (p95 16.8–18.5 ms, 0–0.7 % missed, one run with a 43 ms frame). Cannot be checked from the film. A cause is named and a test exists (`memory.test.ts`, `aeMip`) | change list F table |
| 4a | Answer film: sources after the sentence | **Fixed.** At 1.25 s "Closest passages" still streams and no SOURCES; at 1.5 s the sentence is complete and SOURCES · 5 stands | `aianswer.mp4` 1.0–2.0 s |
| 4b | Shorter or bowed lines | **Fixed.** Two bowed lines, bright at the ends | `aianswer.mp4` 1.75–2.5 s |
| 4c | Labels off each other and out from under the banner | **Fixed.** "Codex CLI" in words; "CLAUDE.AI CHATS 313" moves below the banner | `aianswer.mp4` 7 s, `undo.mp4` 6.5 s, `newlesson.mp4` 1–6 s |
| 5a | Score the 30 notes | **Done here:** 1 / 10 (section 5) | `builtin_notes_for_critic.md` |
| 5b | Download as a job in Activity | **Fixed as design** (staged): running, paused, done, Pause / Resume / ✕, "Pause all" | `activity-download-*-staged.png` |
| 5c | Test 5 with 1,000 different calls | **Not fixed.** `BUILTIN_AI.md` still counts 570 of 1,076 as six repeats of 100 cases | `BUILTIN_AI.md` "Spec 22 test 5" |
| 6a | Name in the cloud block | **Partly.** "Mara Lind" becomes "‹person:P1›" (`context-menu-list-preview.png`). In another sheet of the same round "Dr. Aylin Weiss" stands in clear | `preview-hidden-local-only.png`, LAST WORDS line 4 |
| 6b | "since" from the entry's date | **Test only** (`carry_over.rs` t09 asserts the day it was said). No shot has an OPEN line | – |
| 6c | `hidden` inside the block | **Not shown.** The proof file shows a full sheet (414 tokens, FROM, LAST WORDS, LESSONS) with no `hidden` attribute. Test `carry_t01` exists | `preview-hidden-local-only.png` |
| 6d | No Copy on an empty block | **Not shown.** Same file: "Refresh first" and "Copy…" are offered | `preview-hidden-local-only.png` |
| 7a | 475 / 501 ms first reads | **Fixed in the shots** (highest row 209 ms). The builders' own table still has "change log" at 371–517 ms on the debug build. The release p95 was not run again | `recall-log.png`; change list T |
| 7b | First-run `setup-run.png` | **Fixed** ("Add the Claude Code hooks", four connects, "cortex is set up") | `setup-run.png`, `setup-done.png` |
| 7c | Real second proof for the repeats shot | **Fixed** (different files; "(said 5 more times)" selected) | `recall-log-open.png`, `recall-log-open-repeats.png` |
| 7d | Shots of Edit inline, Forget, WILL DISCONNECT | **Fixed** as forms. The result of Save and of Forget is in no shot | `memory-edit.png`, `memory-forget.png`, `setup-disconnect.png` |
| 7e | Fade at the Set-Up sticky head | **Fixed** | `setup-diff.png` |
| 7f | Hooks switch in line | **Fixed** | `setup.png` |

### Other round-3 defects (section 3 of round 3)

| Round-3 defect | Status | Proof |
|---|---|---|
| Lens says atlas 10,630 while the bubble says 4,510; bubbles without label | **Fixed** ("In this time range the largest is atlas, 4,510 entries. 3 groups have nothing in it…") | `ai-banner-stack.png` |
| Message head with and without "No AI" | **Fixed** | `tutorial-step2.png`, `tutorial-step6.png`, `ai-banner-stack.png` |
| Table answer a fragment; table stops at 4 of 10 months | **Fixed** | `tutorial-step2.png` |
| "as wheel" | **Fixed** ("as a wheel") | `undo.mp4` 1–3.4 s |
| The two decisions on every read | **Fixed** (project="none", no DECISIONS on Your AI's reads; test exists) | `recall-log-open-repeats.png` |
| Today = 110 reads of the shot script | **Fixed**, but the list is now seeded reads at :02 / :22 / :42 | `recall-log.png` |
| Lesson with "0 sources" | **Fixed** | `you-lessons.png` |
| Brain stem through the histogram | **Fixed** | `tutorial.png`, `tutorial-done.png` |
| Wheel with the period: small one-colour ring, label far below | **Fixed** (coloured groups, labels at the ring, camera closer) | `undo.mp4` 2.5–3.4 s |
| New-lesson film ends with the banner up | **Fixed** (banner fades out at about 6.6–6.9 s) | `newlesson.mp4` |
| CONVERSATION value centred, under the menu | **Not shown.** The proof file is a browser error page. The value is seen left-aligned behind the dimmed sheet of another shot | `context-menu.png`; `preview-hidden-local-only.png` |
| Trigger words "(applies: …)" in the cloud block | **Fixed** in the shot (no such line); test exists | `context-menu-list-preview.png` |
| "Copy…" outlined vs filled | Not changed | `preview-sheet.png`, `copy-on-staged.png` (round 3's) |
| "Change model" lists one model | **Fixed** (the catalogue, two measured and not offered with reasons, the 32 GB group) | `settings-change-model.png` |
| Step 5 picture thin; the two folders before the merge in no shot | **Not fixed** (a slanted strip in an empty canvas) | `tutorial-step5.png` |
| Recall Log: `recall-log-over.png` | Not retaken; round 3's file | – |
| Frame times p95 ≤ 16.7 ms on a quiet Mac | Owner item; p95 16.8–18.5 ms under load | change list F |
| One long frame when the question is sent (60–580 ms) | **Not fixed** (stated) | change list F |

## 4. New defects and regressions

**Material**

- `phase4-carry/context-menu.png` is Chrome's page "Die Website ist nicht erreichbar – localhost hat die Verbindung abgelehnt". Change list T names it as proof of 14d and says every image was looked at. It was not.
- `phase4-carry/preview-hidden-local-only.png` does not show the local-only case. It shows "Carry over to ChatGPT · 414 TOKENS · BUILT FOR A CLOUD MODEL" with a full block, "Refresh first" and "Copy…". The claims 14b and 14c rest on tests alone.
- No shot or film from the merged `main` (section 2).
- Seven carry shots and four others are round 3's, from a third record.

**Carry over**

- `preview-hidden-local-only.png`, LAST WORDS line 4: "Draft a short note to Dr. Aylin Weiss about the SQLite schema and the device clock." A full name in a block marked as built for a cloud model. Spec 25 §3 line 58 says such a block is built with pseudonyms. "Mara Lind" is replaced in another shot because the seed knows her as a person. A name the record does not know as a person goes out in clear. To be checked and fixed or stated as a limit in the sheet.

**Tutorial**

- From step 4 on the brain is about 37 % darker and stays so to the end. Mean luma of the brain area: 47 in `tutorial.png`, `tutorial-step1-undo.png`, `tutorial-step2-undo.png`, `tutorial-step3.png`; 30 in `tutorial-step4.png`, `-step4-undo`, `-step5-undo`, `-step6`, `-step6-undo`, `tutorial-done.png`. The Undo of step 4 and closing the inspector do not bring it back. The closing state of the tutorial is the dim one.
- `tutorial-step4.png`: LEDGER SEQ "#1517 · version 2" beside HISTORY "v2 · rec_1516". After the Undo "#1518 · version 3" beside "v3 · rec_1517". Two counters one apart, side by side, with no word on why.
- Labels are see-through boxes on bright points; the last sign of "GEMINI CHATS 3" and "TIDEPOOL 7" is hard to read (`tutorial-step2-undo.png`).

**Animations**

- A large faint "cortex" wordmark stands behind the wheel while the period is on, and partly in the hole of the full wheel. `undo.mp4` 2.5–3.4 s and 3.6 s, `undo-calm.mp4` 2.5 s, `undo-off.mp4` 1.0–3.5 s and 5.5 s. It sits off-centre under the data. It was not there in round 3; it came with the closer camera or was hidden by the small ring before.
- `undo.mp4` 0.35 s: the banner fades in across "CLAUDE.AI CHATS 313" for a few frames (stated by the builders).
- Wheel lens text: "How is each space spread over time? Other is the oldest area…" while the groups are projects and sources.

**Your AI**

- `ai-banner-stack.png`: "13 groups by project" – four of the ten labelled groups are sources (Claude.ai, ChatGPT, Gemini, Quick capture), not projects.

**Set-Up**

- `setup-disconnect.png`: opened again after a run, the page says "Set up cortex", "THIS WILL INSTALL:", "An empty, private record on this Mac" and the button "Set Up", while three agents are CONNECTED and one WILL DISCONNECT. Head and button do not fit the state.

**Recall Log & Memory**

- `recall-log.png`: "Today: 14 reads · Claude Code 5 · Your AI 3 · Cursor 3 · Codex CLI 2" adds up to 13. Gemini CLI's read is in the list and not in the line (the line takes the first four clients, with no "+1").
- `memory-forget.png`: "No AI has been given it yet." stands above "GIVEN TO AIs · 28× IN 30 DAYS" for the same project, where the fact "charges – per seat" matches seeded reads about seats. To be checked.
- The seeded read in `recall-log-open.png` carries `recall_id="rcl_0000000000000000000001000"`: invented data, design proof only.

**Built-in AI**

- `activity-download-running-staged.png`: the status line bottom left ends in "· …" (cut), and the "DEMO CORPUS" label is gone in the running and paused shots. The popover lies on the Settings row's "Built-in" label and touches its Pause button.
- `activity-download-paused-staged.png`: "Pause all" is greyed while "Reading for search" is WAITING. "waits until it can run" does not say for what.
- `builtin_catalog.json` and `BUILTIN_AI.md` still say notes "waiting for the critic".

## 5. The built-in AI's notes (spec 22 §6)

**Score: 1 / 10.**

All 30 stored notes hold 0 statements. Every section of every note is empty. The model wrote a right title and "active" each time, then section heads; in 17 of 30 notes it repeated OPEN, LESSONS, DEAD ENDS, TIMELINE, SUMMARY in a loop until the cap of 24. None of the gold's must-mention words ("Postgres", "device clock", "15" …) is in any note. The only words about the content are the `ops` reasons ("New fact about database choice"); they name a topic and not the fact. It took 5.5–44.8 s per case to write nothing. The one point is for valid JSON and the right subject.

Spec 22 §6 lets notes run as "draft quality" from 6 / 10. 1 is far below. So:

- The product's behaviour is right: Settings → Models shows "Notes: No-AI method (built-in model not good enough yet)" (`settings-models.png`, `settings-change-model.png`).
- The catalogue's verdict is not right as written. `builtin_catalog.json` has `"critic": null, "quality": null, "note": "waiting for the critic"`, and `BUILTIN_AI.md` says "waiting" in the results table and "open" under "What is not measured". It should read: critic 1 / 10, No AI.
- "100 % JSON valid" for notes in `BUILTIN_AI.md` is true and misleading without the line "0 statements in 30 notes".
- The run cannot tell a weak model from a weak test: the eval gives no material block, so only quotes can be evidence, and the raw answers are not kept. That is a finding about the eval as much as about the model.

## 6. What is left

### (a) Builders can still fix

1. Carry over proofs: retake `context-menu.png`; take a real local-only sheet (empty block, `hidden="…" hidden_reason="space_not_allowed"`, only "Close"); one sheet with an OPEN line and its "since".
2. Names in a cloud block: "Dr. Aylin Weiss" in clear. Fix it, or say in the sheet which names are not replaced.
3. One sanity set from merged `main`: Your AI answer, one tutorial step with its Undo, one carry sheet, one film, on one record.
4. Tutorial: brain brightness back after step 4; eight lit entries that can be told apart; a step 5 picture that shows two folders become one.
5. Undo films: remove the ghost "cortex" wordmark behind the wheel.
6. Built-in AI: write the notes verdict into the catalogue and `BUILTIN_AI.md` (1 / 10, No AI, 0 statements); test 5 with 1,000 different calls; keep raw answers in the notes eval and give it a material block before the next run.
7. Small: Set-Up head and button when only a disconnect is pending; Recall Log summary that adds up; "13 groups by project"; the Wheel's "space" wording; the Activity status line cut; the 60–580 ms frame when a question is sent; results of Edit and Forget in a shot.

### (b) Only the owner can supply or decide (not counted against the builders)

1. The acceptance video: a known lesson injected and followed in his real Claude Code.
2. Test 10 of spec 22 on an M1 8 GB, and the RAM limit on that device.
3. States behind Touch ID in the signed app: approval per agent, turning copy on, `memory.mode = local`, one real answer of Your AI through the built-in model.
4. Signing; a model download over the network (running, paused, resumed, SHA-256).
5. Frame times on a quiet Mac.
6. Decisions already taken and still his: fixed F1 thresholds, one model for two tiers, none for ≥ 32 GB.

## 7. What cannot be judged from the material

- The acceptance video; Recall < 300 ms p95 as an executed release measurement (round 3's 149 ms was not run again); MCP contract tests; the gate numbers in both change lists (17 and 2 failures "green alone"; one release test stopped and not run).
- Whether any named test passes. Their existence was checked: `a_project_carries_over_only_inside_a_conversation`, `a_fact_is_edited_into_a_new_one_and_forgotten_by_retraction`, `a_keyword_list_is_no_condition`, `carry_t01`, `carry_t09`, `change_model_lists_the_whole_catalogue`, the vitest cases, `aeMip`, `distinctEnds`.
- Frame times and real-time feel (films are frame-stepped on a virtual clock); Esc abort; hover on a source line; hover pausing the lesson banner.
- Your AI with a real model: a streamed generated answer, + world knowledge, the microphone. What "Save as note" and the thumbs write.
- Staged, store-set or refused states as real behaviour: Undoing…, undo failed, error, not set up, budget, local-only, model name, Set-Up running / error / none, all download and Activity states, status line "organising", copy on / copied, the Intel screens.
- Memory: the state after Save (old fact superseded) and after Forget (retracted, not found again by a later run).
- Tutorial: real record untouched; the refreshed note itself.
- Carry over: mode, prompt `continue_from`, resource `cortex://carry/{conv}`, CLI, echo rule, the twelve acceptance tests, DEAD ENDS and OPEN in a sheet, the local-only block on screen, the context menu in the inspector.
- Built-in AI: download only after a click, resume and SHA-256, the helper's socket and sandbox, memory pressure, fall-back in the running app, tests 1–4, 6–9, 11–16 as executed results, anything on an 8 GB Mac.
- States of §4.10 for the new views: offline, very many rows, very long texts, foreign scripts, no permission.
