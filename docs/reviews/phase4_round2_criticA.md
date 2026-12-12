# Phase 4 "Connection to the AI" – round 2 verdict of critic A

Date: 2026-12-06. Judged only from `docs/screenshots/phase4/*.png` (52), `phase4-carry/*.png` (11), `phase4-builtin/*.png` (9), the twelve films in `docs/videos/phase4/` (frames extracted to `/private/tmp/critic4r2/`) and `docs/BUILTIN_AI.md`, against `spec/10_phasen.md` 147–164, `spec/08`, `09`, `22`, `25` and the quality bar of `spec/01`. The two change lists were used only as a list of claims; every claim was checked against an image or a film. Nothing was run or built. Shots marked "staged" or "store" count as design proof only.

## Overall: 7 / 10 – still not shippable as the phase result (8 needed)

Round 1 was 6. Real progress: the Your AI answers on the `p4/rework` shots are now right and consistent, Set-Up is clean, the Recall Log tells the truth in GAVE, the tutorial runs five of six steps, Carry over is a clean sheet, the built-in AI has screens and Ask passes its eval.

What keeps it under 8:

1. **The material shows two builds that were never put together.** Everything shot from `p4/rework2` (all tutorial shots, all carry shots, all twelve films) still has the round-1 Your AI: "I couldn't find this in your record" above matching entries, the raw passage dump, the truncated action line, "First mention: 1 March 2026" taken from an Assistant line. Everything shot from `p4/rework` still has the sidebar text "Folders arrive in a later phase." and no fixed tutorial. No single screenshot shows both sets of fixes. The phase result is one app; that app is not in the material.
2. The same question still has three answers inside the material: `ai-answer.png` "2 March 2026, in your own words"; `aianswer.mp4` and `aianswer-off.mp4` "First mention: 1 March 2026" (the 1 March passages are "Assistant:" lines); `aianswer-calm.mp4` no first-mention line at all.
3. Tutorial step 6 does not exist, the closing state is not reachable; the checklist item "Tutorial-Modus 1–6" is not met.
4. Built-in AI misses its own acceptance line (RAM 361 MB > 350 MB, test 5 lowered from 1,000 to 500 calls, test 10 open, notes unscored) and its Settings screen is unfinished.
5. The phase's acceptance proof (a lesson injected and followed in Claude Code, on video) is still not in the material, and the one visible timing source speaks against "Recall < 300 ms p95": `recall-log.png` shows 428, 435, 498, 515, 331 ms among 25 rows of today.

## 1. Scores

| Area | Round 1 | Round 2 |
|---|---|---|
| Your AI column & talk-to-it | 6 | 7 |
| Set-Up screen | 7 | 7.5 |
| Recall Log & Memory Inspector | 7 | 7.5 (Recall Log 7.5, Memory Inspector 8) |
| Tutorial | 5 | 6 |
| The four animations | 6.5 | 7 (thinks 7, answers 6, new lesson 8, undo 7) |
| Carry over | 6.5 | 7 |
| Built-in AI | 5 | 6 |
| **Overall** | **6** | **7** |

## 2. Round-1 defects: fixed / partly / not fixed

### Your AI column & talk-to-it

| # | Round-1 defect | Status | Shown by |
|---|---|---|---|
| 1 | Same question, two opposite answers | **Partly.** Fixed on the rework shots (`ai-again.png`: the question twice, same answer). Not fixed in the films and tutorial: `aianswer.mp4` "1 March 2026", `aianswer-calm.mp4` no first mention, `ai-answer.png` "2 March 2026" | `ai-again.png`, `aianswer*.mp4` |
| 2 | "First mention" from Assistant lines, not in date order | **Partly.** `ai-answer.png`: 2 March, "in your own words", source [1] is "You". The opened block in `recall-log-open.png` confirms 2 March records by the person. `aianswer.mp4` still names 1 March with "[3] 2026-03-01 · Assistant" | `ai-answer.png`, `aianswer.mp4` |
| 3 | Banner contradicts the answer; topic not applied | **Fixed** on rework: "Your AI is showing last spring; nothing about render qu…", counter "16,280 entries in this time range · 1,477 lit", action line with both numbers. **Not fixed** in `tutorial-step1.png`: banner "Your AI is showing your thesis, last spring" above "I couldn't find this in your record", entry [3] contains "send the thesis" | `ai-show.png`, `ai-show-hits.png`, `tutorial-step1.png` |
| 4 | Answer is a raw dump | **Partly.** Rework: one or two lines with chips, passages in SOURCES. Films and tutorial steps 1 and 3: the dump is still there and runs under the input field (`aianswer.mp4` from ~4 s, `tutorial-step3.png`) | `ai-answer.png`, `aianswer.mp4` |
| 5 | Action line truncated | **Partly.** Chat tab wraps and keeps the count (`ai-show.png`). The Actions tab still cuts it: "Anatomy · 1 Mar 2026 – 31 May 2…" (`ai-actions.png`, the very file round 1 named). `tutorial-step1.png` still "31 May …" | `ai-actions.png` |
| 6 | Narrow window: column over the brain, labels cut | **Fixed.** Brain moves into the free part and fits, lens folds to its head | `ai-narrow.png` |
| 7 | Missing states | **Fixed as design proof** (most are store/staged): `+2` stack, Undoing…, undo failed, error, not set up, budget, local-only, hover actions, model name. Hover actions lack "Save as note" (§3.15). No answer written by a real model is shown anywhere | `ai-banner-stack.png` … `ai-model.png` |

### Set-Up

| # | Round-1 defect | Status | Shown by |
|---|---|---|---|
| 1 | Connected shown with toggle off, no disconnect | **Fixed** (on = connected, WILL CONNECT / CONNECTED). WILL DISCONNECT itself is not shown | `setup.png`, `setup-run.png` |
| 2 | Duplicate Connect button | **Fixed** | `setup.png` |
| 3 | Content under the title bar, wordmark cut | **Fixed** (sticky head). The first scrolled row is cut in half at the head's edge without a fade | `setup-run.png`, `setup-diff.png` |
| 4 | Diff lines cut | **Fixed** (wraps) | `setup-diff.png` |
| 5 | Green status colour | **Fixed** | `setup-run.png`, `setup-error.png` |
| 6 | Missing states | **Partly.** Running (store), error, none found shown. Touch ID per agent not shown | `setup-running.png`, `setup-error.png`, `setup-none.png` |

### Recall Log & Memory Inspector

| # | Round-1 defect | Status | Shown by |
|---|---|---|---|
| 1 | GAVE "0 L · 0 N" above a full block | **Fixed** ("30 C", "1 L · 2 C", tooltip "Gave 30 context passages.") | `recall-log.png`, `recall-log-gave.png` |
| 2 | 30-day list without dates | **Fixed** (day dividers) | `recall-log-30d.png` |
| 3 | Fixture data unmarked; lesson counters disagree | **Partly.** DEMO CORPUS label is there (rework shots only; `learn.png`, tutorial and carry shots of the same demo record have none). The lesson counters are **not proven**: `you-lessons.png` shows the Lessons page while it loads – a loading line and no lesson | `recall-log.png`, `you-lessons.png` |
| 4 | Block cut mid-sentence | **Fixed** (whole block to `</cortex_memory>`) | `recall-log-open.png` |
| 5 | Missing states | **Partly.** Tooltips, client filter, search, narrow shown. **`recall-log-empty.png` is not an empty state**: it shows "Today: 89 reads" and the full list | `recall-log-empty.png` |
| MI | FACTS count, chevron, Edit on retracted | **Fixed** ("Facts · 2 of 5", chevron, no Edit on RETRACTED). "Nothing known" shown; Edit inline and the Forget modal still not shown | `memory.png`, `memory-all.png`, `memory-empty.png` |

### Tutorial

| # | Round-1 defect | Status | Shown by |
|---|---|---|---|
| 1 | Only the start state | **Partly.** Steps 1–5 with filled squares and results; step 6 and the closing line "You've tried everything…" not there. `tutorial-done.png` is the same picture as `tutorial-step6.png`: five squares and an error | `tutorial-step1…6.png`, `tutorial-done.png` |
| 2 | Steps 2 and 5 against "LATER" labels; 4 and 6 unproven | **Partly.** Step 2 opens the table builder with Month × Project; step 4 corrects in place with history; step 5 says merged; **step 6 not built** ("the note writer is not connected to Your AI yet") | `tutorial-step2.png`, `-step4.png`, `-step5.png`, `-step6.png` |
| 3 | Canvas not centred beside the panel | **Fixed** | `tutorial.png` |
| 4 | "Start the tutorial" detached | **Fixed** | `learn.png` |
| 5 | Real record untouched | **Cannot be seen** (a test is named, no image) | – |

### Animations

| # | Round-1 defect | Status | Shown by |
|---|---|---|---|
| – | 30 fps, boot at the start, no Calm/Off, no frame times | **Fixed** as files: 60 fps, no boot, Calm and Off for all four. The frame times given are not a pass: p95 43 ms and 46 ms, 10 % missed frames in two films, 514 ms on the first frame of the flash | all twelve films, change list table |
| T1 | Quote/counter on labels | **Fixed** | `aithink.mp4` 1–3 s |
| T2 | Brain dimmed to black | **Fixed** (cortex stays readable; the nerve branches still almost vanish) | `aithink.mp4` 2 s |
| T3 | No visible spark chain | **Not fixed.** All hits sit as two or three dots at one branch tip; the "chain" is a hop inside ~30 px. Counter says "reading 200 entries", three points light | `aithink.mp4` 1.5–3 s |
| T4 | Film ends before normal | **Fixed** | `aithink.mp4` from 5 s |
| A1 | Lines are long hard diagonals through the quote | **Partly.** They now wait for the quote. They are still four to five canvas-wide diagonals from the column to the bottom-left branch tips and off the bottom edge, through the brain and its labels | `aianswer.mp4` 5–6.5 s |
| A2 | Quote still up while the answer streams | **Not fixed** (stated open by the builders) | `aianswer.mp4` 2–5 s |
| A3 | Quote cut to "about the merge…" | **Not fixed** | `aianswer.mp4` |
| A4 | It animates the wrong answer | **Not fixed** ("First mention: 1 March 2026" + dump) | `aianswer.mp4` |
| L1 | Two rings | **Fixed** (one pink ring) | `newlesson.mp4` 0.3 s |
| L2 | Thin bolt, no branches | **Fixed** (glow, one side branch visible) | `newlesson.mp4` 0.2–0.35 s |
| L3 | Node under a label | **Fixed** (labels step back) | `newlesson.mp4` |
| L4 | No scramble on the banner | **Cannot be told** at the frames available; banner appears within two frames | `newlesson.mp4` |
| U1 | Forward change hidden | **Fixed** (in plain sight) | `undo.mp4` 0.3–1.8 s |
| U2 | Undo not the same path; blown-out blob | **Partly.** The blob is gone. Forward: branch tips flare, streaks leave through the bottom, about half a second of nearly empty canvas, clusters. Backward: clusters dissolve into a soft cloud and the brain fades in. Not the same sequence backwards. The blown-out frame moved to the forward step: the branch tips burn out to thick white at ~0.45 s | `undo.mp4` 0.45 s, 0.6 s, 0.85 s, 3.3–4.3 s |
| U3 | "Undone." at once, no "Undoing…" | **Partly.** "Undoing…" with disabled Undo shows for ~0.5 s. "Undone." then shows for ~0.2 s (spec: 2 s) and is gone while the brain is still re-forming and its labels are not back | `undo.mp4` 3.3–4.2 s |

### Carry over

| # | Round-1 defect | Status | Shown by |
|---|---|---|---|
| 1 | Broken context-menu frame | **Fixed** | `context-menu.png` |
| 2 | Memory file and project instructions in the list | **Fixed** | `choose-list.png` |
| 3 | Hint box touches header; Refresh first for an MCP source; not-processed sheet missing | **Fixed** (all three) | `preview-sheet.png`, `preview-refresh-first.png` |
| 4 | Entry points and copy states not shown | **Partly.** Copy on and "Copied · hidden from clipboard managers" (staged), the Settings switch, Talk to it shown. "List" context menu is shown only on a row of the chooser dialog itself, not on a conversation list of the app. Lifeline: not built. `local_only` → empty block with `hidden` not shown. `choose-list.png` and `talk-carry.png` are the same file (same checksum), so one proof under two names | `copy-on-staged.png`, `settings-carry-copy.png`, `context-menu-list.png` |

### Built-in AI

| # | Round-1 defect | Status | Shown by |
|---|---|---|---|
| 1 | "All 16 tests green" not true | **Not fixed.** Test 5: 506 answers valid, the test now "holds the line at … at least 500" instead of 1,000. Test 10 (60 fps on the M1 8 GB) open. Notes critic open | `BUILTIN_AI.md` "What is not measured" |
| 2 | Ask is No AI | **Fixed in the measurement:** F1 1.000, JSON 100 %, 4.3 s per case on 40 cases, and wired to the window's Ask per the document. Limit stated by the builders: single-fact questions only, answers capped at two sentences / 400 characters. Not seen on screen: every Your AI shot says "No AI" | `BUILTIN_AI.md` results table |
| 3 | RAM over 350 MB | **Partly.** Cause found, 375–392 → 360–365 MB. Still **361 MB peak** in the tasks the product runs; the document says "the product does not yet stay within + 350 MB" | `BUILTIN_AI.md` "The helper's peak in real steps" |
| 4 | Slow, long waits | **Not changed** (26.1 tokens/s; classify 13.5 s, facts 18.9 s per case; the load rule often not met) | `BUILTIN_AI.md` |
| 5 | Fixed thresholds instead of 85 % of a reference | **Not changed** (owner's decision, stated) | `BUILTIN_AI.md` "Thresholds" |
| 6 | One model for two tiers, none for ≥ 32 GB, no MLX | **Not changed** | `BUILTIN_AI.md` |
| 7 | No screenshot of any surface | **Fixed** as far as they exist: onboarding, Settings → Models, change list, download running/paused (staged), status line (staged), licences, Intel notice. No Activity page (not built) | `phase4-builtin/*.png` |

## 3. New defects

**Across the phase**

- Two branches, no merged build (see top). Sidebar in the rework shots: "FOLDERS LATER · Folders arrive in a later phase."; in the rework2 shots: "Your folders show in the Brain as Folders (7). This list comes later." Model dropdown with chevron in one set, without in the other; "YOUR AI · No AI · 13:35" in one, "YOUR AI · 14:55" in the other.
- Texts send the person to pages that the Settings list marks LATER: "Settings → AI agents" (`setup-none.png`, Recall Log empty text), "Settings → AI providers" (`ai-not-set-up.png`), "Change budget" (`ai-budget.png`); `settings-carry-copy.png` shows AI agents, AI providers & keys, Budgets & costs, Permissions all LATER.
- `learn.png`: the sidebar sentence is caught mid-scramble ("This Bi9G +L2=Q EV&J0<") – a help text that scrambles.

**Your AI**

- "Show me everything about X from last spring" answers only "Closest passages in your record: [1] [2] [3] [4] [5]." – no sentence; its sources are not in date order (5, 8, 6, 2, 14 Mar in `ai-show-hits.png`).
- `ai-banner-stack.png`: action line "Opened: Clusters · the same time range · 16,280 entries · 1,498 about “sqlite schema”", but its sources are dated 10 Jun and 25 Nov 2026 – outside the range it says it kept.
- Sources are one cut line each ("I think the device clock is too slow when th…"), so for source [1] of `ai-answer.png` the reader cannot see the topic it is cited for; the promised excerpt around the topic is not visible.
- The mono word "claimed" stands behind every source date with no explanation, and it is there in `ai-show-hits.png` and missing for the same sources in `ai-undoing.png` / `ai-undone.png`.
- Hover actions: Helpful / Not helpful are a bare ✓ and ✕; ✕ reads as close or delete. `ai-model.png`: a lone "." on its own line after the chips; the model name is cut to "claude-so…" in the dropdown.
- `ai-budget.png`: "Try again" is offered for a used-up budget; the disabled input looks like the enabled one.
- Banner: the one word that matters is cut ("nothing about render qu…") while the banner is well under its 640 px.

**Set-Up**

- After a skipped agent (`setup-error.png`) the only button is "Bring in your sources"; no retry for the failed step, the row stays "WILL CONNECT".
- After the run the list is still headed "THIS WILL INSTALL:"; "Chrome extension" is greyed with no word why.

**Recall Log**

- Five of the 25 visible reads of today are over 300 ms (see top).
- The opened block gives the same sentence twelve times ("Write the merge queue part now. I'll review the merge queue tonight.") among its 30 passages: no removal of near-duplicates in what an AI is handed.
- Memory Inspector: Edit is offered on a SUPERSEDED fact.

**Tutorial**

- Step 1 (`tutorial-step1.png`): "I couldn't find this" under the banner that says it is showing the thesis; nothing "lights up" (no lit count), action line cut.
- Step 3 (`tutorial-step3.png`): the question is "When did I first raise this idea?"; the answer is "Closest passages in your record:" with five passages dated Nov, Oct, Sep, Jun, Nov – no "when", no "first", no order, and "this idea" has no referent. The square is filled all the same.
- Step 4 (`tutorial-step4.png`): the entry's history has six versions, among them "3 chars" twice – leftovers of earlier runs; the demo record is not reset per tutorial run. After Undo the field RECORD changes from rec_1506 to rec_1507 for the same entry. No "Undone." banner in any undo shot.
- Step 5 (`tutorial-step5.png` vs `-step5-undo.png`): the canvas is the same before and after; the banner says "merged the two folders" without naming them; the action line reads "Opened: Folders merged · nothing was filed again".
- After the Undo of step 2 the brain no longer has its anatomy form (a round blob, no branches), labels sit on each other ("QUILL 1" on "SUNDIAL 2", "CHATGPT CHATS 9" on "QUICK CAPTURE CHATS 8"), "QUICK CAPTURE CHATS" appears twice.
- In step shots the chat is not at its end (`tutorial-step5.png` shows step 3's answer).

**Animations**

- `aithink.mp4` ~2 s: the lean pushes the brain up until its crown is cut by the title bar; "GEMINI CHATS 155" and the counter "50,056 entries" lie on the Find field's row. The change list says this was limited; the film shows otherwise.
- The quote's scramble runs about one second (still scrambled at 1.0 s), spec 420 ms. The searchlight is a straight-sided column, not a wedge.
- `newlesson`: a 514 ms frame at the start of the flash (builders' own number).
- `undo-calm.mp4` is hard to tell from `undo.mp4` (same streaks, same length); Calm frames still show scrambling lens text.

**Carry over**

- `preview-refresh-first.png`: the title in FROM is cut inside a word with no ellipsis ("…so the deliverable stays simpl").
- `preview-sheet.png`: FROM says "last message 14:45:25", the three LAST WORDS are all stamped 14:46:26 – later than the last message, and all the same second. DEAD ENDS line repeats itself ("It did not work: iOS evicted the storage after a few days. → iOS evicted the storage after a few days").
- `preview-refresh-estimate.png` shows internal job names to the person ("classify, detect_lessons, merge_lessons, extract_prefs_decisions, extract_directions").
- `settings-carry-copy.png`: "Carry over: allow copy" is a rounded browser checkbox, not the house switch; the table above cuts its cells ("Settings → What can lea…") with a third of the page empty.

**Built-in AI screens**

- `settings-models.png`: "version 3.5Speed" – the label Speed is glued to the version; the speed reads "not measured on this Mac yet" although the document measured 26.1 tokens/s on this Mac. The panel is a run-on line plus one wrapped sentence for six tasks; "Built-in | Ollama" is one boxed word and one loose word; "Remove model" sits off the button's baseline; the licence links are browser-purple underlined links (colour outside the data palette).
- "Notes: No-AI method (waiting for the critic)" – internal process wording in the product; the spec's text is "(built-in model not good enough yet)".
- `download-running-staged.png`: no progress bar, "Pause" is loose text at the end of the line; `download-paused-staged.png`: no Resume. "No-AI method (no model chosen yet)" six times in one sentence.
- `settings-about-licences.png`: cells cut with half the row empty; "Licenses" and "LICENCE" on one page.

## 4. What lifts each area to 8

- **Your AI (7 → 8):** one merged build, and every shot and film retaken from it. Actions tab wraps like the chat. A sentence for "show me…" (count, span, first and last date), sources in date order, sources inside the stated range or the range stated truthfully. Source rows show the excerpt with the topic (two lines). "claimed" explained or dropped, and shown the same everywhere. Save as note in the hover row, thumbs instead of ✓ ✕. One answer from a real model, unstaged.
- **Set-Up (7.5 → 8):** retry on a skipped step and an honest end state; head text changes after the run; no pointer to a LATER page; the Touch ID panel as a screen capture of the shell.
- **Recall Log & Memory (7.5 → 8):** a true empty-state shot; a Lessons shot with the two lessons and their "used N×"; near-duplicate passages collapsed in the block; a measured p95 in the material, or the slow rows explained.
- **Tutorial (6 → 8):** step 6 built and the closing state shown, or the item unchecked. Steps 1 and 3 on the fixed Ask, step 3 with a referent and a real "first". Step 5 in the Folders form with the merge visible and the two folders named. Demo record reset at each start. "Undone." visible. The brain back in its form after each Undo, labels not on each other.
- **Animations (7 → 8):** thinks – no crown cut, hits spread over the cortex so the chain is seen, scramble at 420 ms. Answers – quote gone before the first word streams (or no quote for a question typed in the column), lines short-lived and at most one or two at a time, the right answer. Undo – no burnt-out tips, no empty half second, backward as the forward played back, "Undone." 2 s and only after the motion. Frame times from a quiet machine with p95 ≤ 16.7 ms.
- **Carry over (7 → 8):** title cut at a word with "…", consistent times, no doubled dead-end text, plain words in the estimate, house switch in Settings, the menu on a real conversation list, the `local_only` → `hidden` sheet shown.
- **Built-in AI (6 → 8):** peak ≤ 350 MB in real steps (or the spec changed by the owner), test 5 over 1,000 calls, test 10 measured or waived by the owner in writing, notes scored. Settings → Models laid out with the house components (segment, rows per task, progress bar, Pause/Resume buttons, neutral links), the measured speed shown, no "critic" wording. One unstaged shot of Your AI answering through the built-in model with its name in the message head.

## 5. What cannot be judged from the material

- The acceptance video (a known lesson injected and followed in Claude Code).
- Recall < 300 ms p95 as a measurement; MCP contract tests; recall engine internals; MCP server, hooks in action, the `cortex` CLI; Touch ID approval per agent and rights per space.
- Whether the two branches work together at all.
- Your AI with a real model: streaming of a generated answer, + world knowledge, the microphone, input history.
- Staged or store-set states as real behaviour: Undoing…, undo failed, not set up, budget, local-only, model name, Set-Up running, download running/paused, status line "organising", copy on / copied, concealed pasteboard type.
- Tutorial: real record untouched (test 46); step 6; closing state.
- Animations: frame times on a quiet machine and on the M1; Esc abort; hover re-draw of a source line; edge arrow; banner scramble; real-time feel (the films are frame-stepped on a virtual clock).
- Carry over: mode, prompt `continue_from`, resource `cortex://carry/{conv}`, CLI, echo rule, the twelve acceptance tests, the `hidden` block.
- Built-in AI: download after a click only, resume and SHA-256, the helper's socket and sandbox, exit under memory pressure, fall-back to No AI in the running app, tests 1–4, 6–9, 11–16 as executed results, behaviour on an 8 GB Mac.
- States of §4.10 for the new views: offline, very many rows, very long texts, foreign scripts, no permission.
