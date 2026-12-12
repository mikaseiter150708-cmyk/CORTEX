# Phase 4 "Connection to the AI" – round 3 verdict of critic A

Date: 2026-12-06. Judged only from `docs/screenshots/phase4/*.png` (53), `phase4-carry/*.png` (12), `phase4-builtin/*.png` (9), the twelve films in `docs/videos/phase4/` (frames extracted to `/private/tmp/critic4r3/`) and `docs/BUILTIN_AI.md`, against `spec/10_phasen.md` 147–164, `spec/08`, `09`, `22`, `25` and the quality bar of `spec/01`. The two round-3 change lists were used only as a list of claims; each claim was checked against an image or a film. Nothing was run or built. Shots marked staged / store / service refuses count as design proof only.

## Overall: 7.5 / 10 as the material stands – 8 / 10 if the owner waives the items only he can supply

Round 1 was 6, round 2 was 7. The main round-2 blocker is gone: screenshots and films now show one build with one answer ("First mention: 2 March 2026, in your own words" in `ai-answer.png`, `ai-again.png`, `aianswer.mp4`, `-calm`, `-off`). Step 6 of the tutorial and its closing state exist. Set-Up, Recall Log, Carry over and Settings → Models are clean.

Why it is not a plain 8:

1. The phase's own acceptance line is still not in the material: no video of a known lesson injected and followed in Claude Code. That is an owner item (section 4b).
2. Built-in AI: test 10 (M1 8 GB) open, notes not scored, no unstaged answer from the built-in model on screen.
3. Builder defects that remain visible: the tutorial after the Undo of step 2 (camera left turned, brain a round ball, labels on each other, in four shots), step 1 where "the entries light up" cannot be seen, the burnt white branch tips at the start of the undo film (stated as not fixed), the new-lesson film with one frame in ten at ~45 ms.

## 1. Scores

| Area | Round 1 | Round 2 | Round 3 | Round 3 with (b) waived |
|---|---|---|---|---|
| Your AI column & talk-to-it | 6 | 7 | 8 | 8 |
| Set-Up screen | 7 | 7.5 | 8 | 8 |
| Recall Log & Memory Inspector | 7 | 7.5 | 8 (Recall Log 8, Memory 8) | 8 |
| Tutorial | 5 | 6 | 7.5 | 7.5 |
| The four animations | 6.5 | 7 | 7.5 (thinks 8, answers 7.5, new lesson 8, undo 7) | 7.5 |
| Carry over | 6.5 | 7 | 8 | 8 |
| Built-in AI | 5 | 6 | 7 | 7.5 |
| **Overall** | **6** | **7** | **7.5** | **8 (lower edge)** |

## 2. Round-2 defects: fixed / partly / not fixed

### Across the phase

| Round-2 defect | Status | Shown by |
|---|---|---|
| Two builds, never merged | **Fixed.** Stills, tutorial, carry shots and films carry the same Ask, the same sidebar text, the same model dropdown | `ai-answer.png`, `tutorial-step3.png`, `preview-sheet.png`, `aianswer.mp4` |
| Same question, three answers | **Fixed** | `ai-again.png`, `aianswer.mp4`, `aianswer-calm.mp4`, `aianswer-off.mp4` |
| Texts point to LATER pages | **Fixed** ("Settings → Models", "Open Set Up", no "Change budget") | `ai-not-set-up.png`, `ai-budget.png`, `recall-log-empty.png`, `setup-none.png` |
| Help text caught mid-scramble | **Fixed** | `learn.png` |
| DEMO CORPUS label missing on some shots | **Fixed** | all shots of the demo record |
| Acceptance video missing | **Not fixed** (owner item) | – |
| Recall p95 not measured, slow rows | **Partly.** A measurement is reported (149 ms p95 release, 150 calls, on a loaded Mac); it cannot be checked from the material. The proof shot of the "fix" has a new slow row: the opened read at 17:03 took **501 ms**, after the 17:00 read the change list names as proof (15 ms) | `recall-log-open.png` (501), `recall-log.png` (475) |

### Your AI column & talk-to-it

| Round-2 defect | Status | Shown by |
|---|---|---|
| Actions tab cuts the line | **Fixed** | `ai-actions.png` |
| "Show me…" without a sentence, sources out of order | **Fixed** ("1,477 entries about “merge queue” between … The first is from … the last from …", sources 1 Mar → 29 May) | `ai-show-hits.png` |
| Sources outside the stated range | **Fixed** (1 Mar – 29 May under "the same time range") | `ai-banner-stack.png` |
| Source rows one cut line | **Fixed** (two lines around the topic) | `ai-answer.png` |
| "claimed" unexplained | **Fixed** (seal ring/disc as in the legend) | `ai-answer.png`, `tutorial-step6.png` |
| Hover row without Save as note; ✓ ✕ | **Fixed** (copy, bookmark, thumbs) | `ai-hover.png` |
| Lone "." line, model name cut | **Fixed** | `ai-hover.png`, `ai-model.png` (store) |
| Budget: Try again, input looks enabled | **Fixed** (service refuses) | `ai-budget.png` |
| Banner cuts the word that matters | **Fixed** | `ai-show.png` |
| No answer written by a real model | **Not fixed** (owner item: Touch ID gate) | every shot says "No AI"; `ai-model.png` is staged |

### Set-Up

| Round-2 defect | Status | Shown by |
|---|---|---|
| No retry after a skipped agent, row stays WILL CONNECT | **Fixed** (NOT CONNECTED, "Try “Connect Codex CLI” again"; service refuses) | `setup-error.png` |
| Head "THIS WILL INSTALL:" after the run | **Fixed** ("INSTALLED:", title "cortex is set up") | `setup-narrow.png` |
| Chrome extension greyed without a word | **Fixed** | `setup.png` |
| First scrolled row cut at the sticky head, no fade | **Not fixed** | `setup-diff.png` ("The cortex command" cut in half) |
| WILL DISCONNECT not shown | **Not fixed** | – |
| Touch ID per agent not shown | **Not fixed** (owner item) | – |

### Recall Log & Memory Inspector

| Round-2 defect | Status | Shown by |
|---|---|---|
| `recall-log-empty.png` not empty | **Fixed** ("Today: 0 reads", "Open Set Up") | `recall-log-empty.png` |
| Lessons shot while loading | **Fixed** (two lessons, 8× and 63×) | `you-lessons.png` |
| Same sentence twelve times in a block | **Fixed** ("(said 5 more times)", "(said 13 more times)") | `recall-log-open.png` |
| Edit on a SUPERSEDED fact | **Fixed** | `memory-all.png` |
| Edit inline and Forget modal not shown | **Not fixed** | – |

### Tutorial

| Round-2 defect | Status | Shown by |
|---|---|---|
| Step 6 not built, closing state unreachable | **Fixed** (six squares, "You’ve tried everything. Undo works on all of it.", note refreshed with four sources, Undo) | `tutorial-step6.png`, `tutorial-step6-undo.png`, `tutorial-done.png` |
| Demo record not reset | **Fixed** as far as seen (history 2 versions) | `tutorial-step4.png` |
| Step 1 "couldn't find" under the thesis banner | **Partly.** The text is right ("8 entries about “thesis” …", "8 lit"). On the canvas nothing lights up: the brain is dimmed to near black and no lit point can be found | `tutorial-step1.png` |
| Step 3 no referent, no "first" | **Fixed** | `tutorial-step3.png` |
| Step 5 canvas the same, folders unnamed | **Fixed** in text and labels ("Memory and Machines" into "Thesis", THESIS 19). The picture is thin: a slanted strip in a mostly empty canvas, and the two rows before the merge are in no shot | `tutorial-step5.png` |
| No "Undone." in undo shots | **Fixed** | all five undo shots |
| Brain not back in its form after Undo of step 2, labels on each other | **Not fixed.** After the Undo the camera stays turned (view cube "L / P" or "P"): the brain is a round ball, "CHATGPT CHATS 7", "SUNDIAL 2" and "THESIS: MEMORY AND MACHINES 4" lie on each other. It stays like that through steps 3 and 4. Only "QUICK CAPTURE CHATS" twice is gone | `tutorial-step2-undo.png`, `tutorial-step3.png`, `tutorial-step4.png`, `tutorial-step4-undo.png` |
| RECORD id changes after Undo of step 4 | **Not fixed** (rec_1516 → rec_1517, history 3 versions) | `tutorial-step4.png`, `tutorial-step4-undo.png` |
| Action line "Opened: Folders merged …" | **Not fixed.** "Opened:" still stands before things that are not opened: "Opened: Entry corrected · …", "Opened: Note … refreshed" | `tutorial-step5.png`, `tutorial-step6.png` |
| Chat not at its end | **Fixed** | step shots |
| Real record untouched | Cannot be seen | – |

### Animations

| Round-2 defect | Status | Shown by |
|---|---|---|
| Thinks: crown under the title bar, labels on the Find row | **Fixed** | `aithink.mp4` 0.75–2.5 s |
| Thinks: no visible chain | **Fixed** to a fair degree: hits on left and right branches, pulses travel between them, thin lines to the centre | `aithink.mp4` 1–2.5 s |
| Thinks: scramble ~1 s | **Fixed** (resolved at 0.5 s) | `aithink.mp4` |
| Thinks: searchlight a column | **Fixed** (wedge) | `aithink.mp4` 1.75 s |
| Answers: quote up while the answer streams, quote cut | **Fixed** (no quote for a typed question) | `aianswer.mp4` |
| Answers: four to five canvas-wide diagonals | **Partly.** One line at a time, faint in the middle. It is still a straight line across the whole canvas, and all three end at the same branch tip bottom left | `aianswer.mp4` 1.2–3.5 s |
| Answers: wrong answer animated | **Fixed** | `aianswer.mp4` |
| New lesson: 514 ms frame | **Fixed** by the builders' numbers (max 49–57 ms). Their own table: p95 ~45 ms, ~10 % missed frames, cause not found | change list table |
| New lesson: banner scramble not visible | **Fixed** | `newlesson.mp4` 0.4–0.7 s |
| Undo: backward not the forward played back | **Fixed** in structure (form, then period; back: period, then form) | `undo.mp4` |
| Undo: "Undone." 0.2 s, before the motion ended | **Fixed** ("Undoing…" during the motion, "Undone." about 2 s after it) | `undo.mp4` 3.5–7.75 s |
| Undo: burnt-out branch tips, empty half second | **Not fixed** (stated). At 0.3–0.5 s the main branches vanish in one frame and the tips stand as thick white "Λ" marks; 0.6–0.8 s is nearly empty | `undo.mp4` |
| Calm like Full, scrambling text in Calm | **Fixed** | `undo-calm.mp4`, `aithink-calm.mp4` |
| Frame times p95 ≤ 16.7 ms on a quiet machine | **Partly.** 17.4–18.6 ms on a loaded Mac for three films, new lesson 45 ms. No quiet-machine run | change list table |

### Carry over

| Round-2 defect | Status | Shown by |
|---|---|---|
| Title cut inside a word | **Fixed** | `preview-refresh-first.png`, `choose-list.png` |
| LAST WORDS later than "last message", same second | **Fixed** | `preview-sheet.png` |
| DEAD ENDS repeats itself | Cannot be seen (no DEAD ENDS section in any shot; a test is named) | – |
| Internal job names | **Fixed** | `preview-refresh-estimate.png` |
| Browser checkbox, cut cells | **Fixed** (the switch sits at the fold of the shot, half cut by the bottom edge) | `settings-carry-copy.png` |
| Menu only on the chooser's rows | **Fixed** (search results list) | `context-menu-list.png`, `context-menu-list-preview.png` |
| Two names, one file | **Fixed** here; the same thing is new in another folder (section 3) | – |
| `local_only` → `hidden` not shown | **Partly.** Empty block and "26 entries are left out: their space may not go to a cloud model." The block as shown carries no `hidden` mark; the count stands only beside it | `preview-hidden-local-only.png` |

### Built-in AI

| Round-2 defect | Status | Shown by |
|---|---|---|
| RAM 361 MB > 350 MB | **Fixed** by the document: 334 MB peak, 331 MB over 600 cases. Margin 16 MB, measured on the M2 Pro only | `BUILTIN_AI.md` "The helper's peak, round 3" |
| Test 5 held at 500 calls | **Fixed** by the letter: 1,076 calls, all valid. 570 of them are the same 100 preference and Ask cases run six times | `BUILTIN_AI.md` "Spec 22 test 5" |
| Test 10 (M1 8 GB, 60 fps) | **Not fixed** (owner item) | `BUILTIN_AI.md` "What is not measured" |
| Notes not scored | **Not fixed** | same |
| Slow (13.5 s classify, 18.9 s facts per case) | Not changed | results table |
| Fixed thresholds, one model for two tiers, none for ≥ 32 GB | Not changed (owner's decision, stated) | – |
| Settings → Models unfinished (run-on line, glued label, speed, purple links, "critic" wording) | **Fixed** | `settings-models.png` |
| Download: no bar, no Resume, sentence six times | **Fixed** (staged) | `download-running-staged.png`, `download-paused-staged.png` |
| Licences page | **Fixed** | `settings-about-licences.png` |
| No Activity page for the download job | **Not fixed** (spec 22 §1 puts the download in Activity) | – |
| One unstaged shot of Your AI answering through the built-in model | **Not fixed** (owner item: Touch ID in the signed app) | – |

## 3. New defects

**Material**

- `recall-log-open.png` and `recall-log-open-repeats.png` are the same file (same checksum); the change list lists the second as a new proof.
- `setup-run.png` is a second run, not the first: "Add the Claude Code hooks – already there", and the step list holds one agent ("Connect Codex CLI") while four show CONNECTED. The end state of a clean first run is in no shot.

**Your AI**

- `aianswer.mp4` ~1.0 s: SOURCES · 5 stands complete while the sentence that cites them is still at "First mention: 2 March 2026, in".
- `ai-banner-stack.png`: the lens says "The largest is atlas, 10,630 entries" while the period is on and the bubble reads ATLAS 4,510. Four bubbles have no label.
- Message head: "YOUR AI · No AI · 16:42" on some answers, "YOUR AI · 16:42" on others in the same chat (`tutorial-step6.png`).
- `tutorial-step2.png`: the answer is the fragment "projects by month"; the table in the column stops at four of ten months with no sign of more.
- Banner wording "Your AI is showing last spring as wheel" (`undo.mp4`).

**Set-Up**

- The switch of "Claude Code hooks" stands left of "Show change", every other switch at the right edge (`setup.png`).

**Recall Log**

- Every read carries the same two decisions (pricing, Tauri), also "what is the capital of Mongolia" (2 Dc, 130 tokens). Whether spec 05 wants that cannot be told here; on screen it looks like filler.
- Today's list is 110 reads of the shot script, the same question eight times; the agents' reads are ten rows.
- `you-lessons.png`: a lesson with "0 sources".

**Tutorial**

- `tutorial-step2.png`: in the table builder the step list and the "TUTORIAL · DEMO CORPUS" label are gone; nothing says how to get back to step 3.
- "Leave the tutorial" in the closing state is an outlined button, not the filled primary (`tutorial-done.png`).
- The brain stem runs through the time histogram bottom right (`tutorial.png`, `tutorial-done.png`).

**Animations**

- The banner lies on canvas labels ("…✕ CODE CHATS 2" in `undo.mp4` at "Undone."; "CLAUDE.AI CHATS 313" under the lesson banner in `newlesson.mp4`).
- `aianswer.mp4`: "CODEX_CLI CHATS 2" lies on "CLINIC 1".
- `undo.mp4`: with the period on, the wheel is a ring of about a fifth of the canvas width in one colour; its label "NOT IN A SPACE" floats well below it.
- `newlesson.mp4` ends at 3.1 s with the banner up; its 6 s life and leaving are not shown.

**Carry over**

- `context-menu-list-preview.png`: a block "BUILT FOR A CLOUD MODEL" holds "(applies: together, varga, ines)" – a person's name from the record in a block spec 25 §5 says is built with pseudonyms. To be checked. The trigger words themselves ("together, looked") are noise for the reading AI.
- OPEN lines say "(since 2026-12-06)" for conversations of 25 Nov and 4 Sep: the day of processing, not the day it was said.
- `preview-hidden-local-only.png`: "Copy…" and "Refresh first" are offered for an empty block.
- `context-menu.png`: the CONVERSATION value in the inspector is centred and sits under the menu.
- "Copy…" where copying is off is an outlined button; the filled one appears only once it is on (`preview-sheet.png` vs `copy-on-staged.png`). Acceptable, but two looks for the same place.

**Built-in AI**

- `settings-change-model.png`: "Change model" opens a list of one model, the one in use.

## 4. What is left, and whose it is

### (a) Builders can still fix

1. Tutorial: restore the camera with the form after the Undo of step 2 (no ball, no labels on each other); make the eight entries of step 1 visibly light up; keep the step list and the tutorial label in the table builder; keep the record id over an Undo of step 4, or do not show it as a new record; "Opened:" only for things opened; filled "Leave the tutorial".
2. Undo film: the morph start out of Anatomy (branches vanish in one frame, white tips, empty stretch).
3. New-lesson film: the ~45 ms frames (also in Calm and Off, so not the bolt).
4. Answer film: sources after the sentence; shorter or bowed lines; labels off each other and out from under the banner.
5. Built-in AI: score the 30 notes with a critic; show the download as a job in Activity; test 5 with 1,000 different calls instead of six repeats.
6. Carry over: check the name in the cloud block; "since" from the entry's date; `hidden` inside the block; no Copy on an empty block.
7. Recall Log: explain or remove the 475 / 501 ms first reads (the stated fix did not hold at 17:03); a first-run `setup-run.png`; real second proof for the repeats shot; shots of Edit inline, Forget, WILL DISCONNECT; fade at the Set-Up sticky head; the hooks switch in line.

### (b) Only the owner can supply or decide

1. The acceptance video: a known lesson injected and followed in his real Claude Code.
2. Test 10 of spec 22 on an M1 8 GB (or a written waiver), and the RAM limit on that device.
3. States behind Touch ID in the signed app: approval per agent, turning copy on, `memory.mode = local` and with it one real answer of Your AI through the built-in model.
4. Signing; a model download over the network (running, paused, resumed, SHA-256).
5. Decisions already taken and still his: fixed F1 thresholds without a paid reference run, one model for two tiers, none for ≥ 32 GB.
6. Frame times on a quiet Mac (the builders measured under load 9–30 from other agents).

**Score if (b) is waived and only (a) counts: 8 / 10, at the lower edge.** Five areas stand at 8, tutorial and animations at 7.5, built-in AI at 7.5. Items 1–3 of (a) are the ones a first user would see; with them fixed the 8 is firm. Without the waiver the phase stays at 7.5, because its acceptance line is not met by anything in the material.

## 5. What cannot be judged from the material

- The acceptance video; Recall < 300 ms p95 as an executed measurement (only reported numbers and Recall Log rows); MCP contract tests; recall engine internals; MCP server, hooks in action, the `cortex` CLI; Touch ID per agent and rights per space.
- Your AI with a real model: streaming of a generated answer, + world knowledge, the microphone, input history. What "Save as note" and the thumbs write.
- Staged or store-set states as real behaviour: Undoing…, undo failed, error, not set up, budget, local-only, model name, Set-Up running / error / none, download running / paused, status line "organising", copy on / copied, concealed pasteboard type, the Intel screens.
- Tutorial: real record untouched (test 46); the refreshed note itself (only the chat speaks of it); the state of the two folders before the merge.
- Animations: real-time feel (films are frame-stepped on a virtual clock); frame times on a quiet Mac and on the M1; Esc abort; hover re-draw of a source line; edge arrow; the lesson banner's 6 s and its leaving.
- Carry over: mode, prompt `continue_from`, resource `cortex://carry/{conv}`, CLI, echo rule, the twelve acceptance tests, byte equality of sheet, log and clipboard, DEAD ENDS in a sheet, the Lifeline entry point.
- Built-in AI: download only after a click, resume and SHA-256, the helper's socket and sandbox, exit under memory pressure, fall-back to No AI in the running app, tests 1–4, 6–9, 11–16 as executed results, anything on an 8 GB Mac.
- The gate numbers in the change lists (tests passed, failures "green alone").
- States of §4.10 for the new views: offline, very many rows, very long texts, foreign scripts, no permission.
