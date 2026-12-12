# Phase 4 "Connection to the AI" – verdict of critic A

Date: 2026-12-06. Judged only from `docs/screenshots/phase4/*.png` (20), `docs/screenshots/phase4-carry/*.png` (4), the four videos in `docs/videos/phase4/` (frames extracted to `/private/tmp/critic4/`), `docs/BUILTIN_AI.md` ("Full run of the catalogue's model" and the sections around it), against `spec/10_phasen.md` 147–164, `spec/08`, `spec/09`, `spec/22`, `spec/25` and the quality bar in `spec/01` §4.4/§4.10/§4.12. Nothing was run or built.

## Overall: 6 / 10 – not shippable as the phase result (fail; 8 needed)

The shell is clean and close to the spec in look. It fails on what the phase is about: the answers Your AI gives are wrong or contradict the window, the Recall Log's GAVE column contradicts the delivered block, the tutorial is proven only in its start state, the built-in AI misses its own acceptance line, and the phase's main acceptance proof (a lesson injected and followed in Claude Code, on video) is not in the material.

## Scores per area

| Area | Score |
|---|---|
| Your AI column & talk-to-it | 6 |
| Set-Up screen | 7 |
| Recall Log & Memory Inspector | 7 (Recall Log 6.5, Memory Inspector 8) |
| Tutorial | 5 |
| The four animations | 6.5 (thinks 7, answers 6.5, new lesson 7, undo 6) |
| Carry over | 6.5 |
| Built-in AI | 5 |
| **Overall** | **6** |

## Defects and what lifts each area to 8

### Your AI column & talk-to-it – 6

Layout, header, tabs, empty state texts, input, banner with remaining-time line, action line with Undo, SOURCES list and the "Answered only from your record" footnote match §5.9/§3.11/§3.15.

1. **Same question, two opposite answers.** `ai-answer.png`: "When did I first write about the merge queue" → "First mention: 1 March 2026". `ai-narrow.png` and `aianswer.mp4`: the same question → "I couldn't find this in your record. Closest entries:" followed by three entries that literally contain "merge queue".
2. **The "first mention" is not the user's.** `ai-answer.png` asks when *I* first wrote; the answer says 1 March, but the 1 March passages are "Assistant:" lines. The user's own first is [1] 2026-03-05. The list is also not in date order (03-05, 03-08, 03-01).
3. **Banner contradicts the answer.** `ai-show.png`, `ai-actions.png`, `undo.mp4`: banner "Your AI is showing your render queue, last spring" while the message says "I couldn't find this in your record" and the one "closest entry" is about deleted files. The canvas shows all 16,280 entries of the time range; only the period was applied, not the topic.
4. **Answer is a raw dump.** `ai-answer.png`: five long verbatim passages (assistant text of 10+ lines each) fill the column; no answer sentence with chips as in §3.15.
5. Action line truncated: "Opened: Anatomy · 1 Mar 2026 – 31 May …" (`ai-show.png`, `ai-actions.png`); the entry count the spec shows is cut off.
6. `ai-narrow.png`: the column covers half of the brain (the canvas does not re-project, §4.2), label cut to "CHA", SOURCES list cut by the input.
7. Not shown: `+2` banner stack, "Undoing…", undo failed, error, not set up, budget, local-only hint, per-message hover actions, any state with a real model in the dropdown (every image is "No AI"; no model name in the message header).

To 8: one deterministic answer per question; "first" computed from human records in date order; never "couldn't find" above matching entries; the banner names only what the filter really applied (or apply the topic filter); a short answer sentence with chips and passages folded into SOURCES; action line wraps or keeps the count; narrow layout re-projects the canvas; state screenshots for the list in point 7.

### Set-Up screen – 7

`setup.png`, `setup-diff.png`, `setup-run.png`, `setup-narrow.png`: wordmark, title, "This will install:" rows, optional toggles, AI AGENTS FOUND with path and toggle, Set Up, Show what changes, per-config diff, Copy config, progress rows with ✓. Honest development notice.

1. Toggle semantics are inverted after connecting: `setup-narrow.png` shows every agent "CONNECTED" with its toggle **off** and "Connect" dimmed; `setup.png` Codex CLI likewise. A reader sees "connected, switched off". No way to disconnect is visible.
2. Each agent row has both a "Connect" button and a toggle (two controls for one thing; the spec has the toggle only).
3. `setup-run.png`: scrolled content slides under the title bar; the wordmark is half cut at the top edge.
4. `setup-diff.png`: long diff lines are cut at the right edge with no sign of horizontal scroll; the path header line is cut as well.
5. Green "CONNECTED" and green ✓ are status colour outside the data palette (§1 "colour only from data"); the spec's progress has a loading line and ✓, no colour.
6. Not shown: progress while running (loading line), an error row, no agents found, Touch ID approval per agent.

To 8: connected = toggle on (off disconnects), drop the duplicate Connect button, fix the scroll clip, make the diff scrollable/wrapped, neutral status colour, add running/error/none-found states.

### Recall Log & Memory Inspector – 7

**Recall Log (6.5)** – `recall-log.png`, `-open.png`, `-30d.png`, `-narrow.png`: columns, filters, summary line, over-budget ms in white, helpful toggles, opened `<cortex_memory>` block with source chips and Copy all match §5.8.

1. **GAVE contradicts the block.** Every "Your AI" row says "0 L · 0 N" with up to 1,949 tokens; `recall-log-open.png` shows that row delivered ten-plus CONTEXT passages. The column says "nothing given" for a full block.
2. `recall-log-30d.png`: rows of earlier days show only HH:mm (23:45 follows 00:00) – no date or day divider in a 30-day list.
3. The older rows are visibly fixture data: every one "2 L · 1 N · 1 D", the same five queries repeating with identical ms (171, 143, 96, 212). No status-line marker "DEMO CORPUS" (§4.10) in any screenshot. Against that, `you-lessons.png` shows both lessons with "0× · 0×" and "0 sources" – the log says lessons were given 30+ times, the lessons say never.
4. The opened block is cut at a fixed height in mid-sentence, the closing tag is not reachable in the image.
5. Not shown: empty state, tooltip of GAVE / "Over budget", client filter open, search in use.

**Memory Inspector (8)** – `memory.png`, `memory-all.png`, `memory-empty.png`, `memory-narrow.png`: sentence, entity field, facts with validity, ACTIVE / DISPUTED / RETRACTED / SUPERSEDED, validity bars on one axis, sections, "GIVEN TO AIs · 36× in 30 days", Open Recall Log, empty text. Small: "FACTS · 5" while Active lists 2; the entity field has no dropdown chevron; a retracted fact still offers Edit; "nothing known" state and inline Edit / Forget modal not shown.

To 8: GAVE counts what the block contains (add context passages or a "C" count), dates in multi-day ranges, demo marker in the status line and consistent lesson counters, scrollable block, the missing states.

### Tutorial – 5

`learn.png` (Learn page: tabs, six sentences with their explanations, texts exact) and `tutorial.png` (boxed "TUTORIAL · DEMO CORPUS", step list left, Brain and Your AI open, "Try it", "Leave the tutorial").

1. Only the untouched start state exists. No step is shown done (filled square), no step is shown running, the closing line "You've tried everything. Undo works on all of it." is not shown.
2. Steps 2 and 5 cannot be believed from the material: the sidebar in the same screenshots marks **Numbers "LATER"** and **Folders "arrive in a later phase"**, yet step 2 opens the table builder and step 5 merges two folders. Steps 4 and 6 (correct an entry, refresh notes) have no evidence either.
3. `tutorial.png`: the left nerve branches are cut by the tutorial panel; the brain is not re-centred in the remaining canvas.
4. "Start the tutorial" in `learn.png` sits far right at x≈2,120 while the content column ends at ≈1,320 – detached.
5. No proof that the real record stays untouched (ledger length, test 46).

To 8: one screenshot or a video per step 1–6 with the result and its Undo, the done state, the closing state, the ledger-length proof; canvas centred beside the panel. If 2 and 5 are not possible yet, the checklist item is not done.

### The four animations – 6.5

All four videos are 1440 × 900 at **30 fps** (the critic protocol asks for 60 fps), `aithink.mp4` and `newlesson.mp4` spend their first ~2.5 s on boot. No Calm / Off variants and no frame times in the material (§4.4).

- **AI thinks (7)** – `aithink.mp4`: big quote with scramble and tracking, counter "reading 0 → 200 entries", cone searchlight on the hit cluster, hits glow, thin lines to the point under the quote, quote fades. Defects: the counter and the second quote line sit on top of the labels "CLAUDE CODE 10,429" / "CLAUDE.AI 10,395" (frame at ~4.7 s) – mono text over boxed labels, hard to read; the whole brain is dimmed to near black for the full duration, far beyond the "α 0.35 radial" of §9.16, so "the view keeps running" is not true to the eye; the sparks along link paths are a handful of dots, not a visible firing chain; the video ends before the brain is back to normal.
- **AI answers (6.5)** – `aianswer.mp4`: text streams with cursor, chips appear, lines run from the chip to the point, an edge arrow when the point is outside, scene recovers at the end. Defects: the lines are long hard diagonals across the whole canvas and through the big quote; the big quote of the question is still on screen while the answer streams (thinking and answering overlap); the quote is cut to "about the merge…"; the content it animates is the wrong "I couldn't find this" answer.
- **New lesson (7)** – `newlesson.mp4`: pink jagged bolt with flicker from the origin to the lesson node, expanding ring, NEW LESSON banner in pink with Open / Undo. Defects: two rings (a large grey one and a small pink one) where §9.10 has one pink ring; the bolt is a thin line without the strong bloom or visible side branches; the node's ignition is hidden under the label "CLAUDE.AI CHATS 313"; no text scramble on the banner visible.
- **Undo backwards (6)** – `undo.mp4`: the forward change (Anatomy → Clusters plus period) happens in the dark behind the big quote, so there is hardly a visible forward path to rewind. The undo then goes clusters → blown-out white-pink blob → a birth-like reassembly: a different path, not the same sequence backwards (§8.4), and the blob frame is overexposed. The banner reads "Undone." at once while the motion still runs; "Undoing…" is not seen. Good: counts roll back, the action line in the chat is struck through.

To 8: 60 fps captures of the animation only; quote and counter clear of labels; dimming at the spec's strength; a visible spark chain; answer lines only after the quote has gone, at α 0.6 and short-lived; one pink ring, bloom on the bolt, node visible; forward morph visible, undo as its true mirror at 1.25×, "Undoing…" → "Undone."; Calm / Off clips and frame times.

### Carry over – 6.5

`choose-list.png`, `preview-sheet.png`, `copy-explain.png`: explicit choice of five ("Nothing is chosen for you. Sub-agents and "Not mine" are left out."), black sheet with 1-px lines, mono labels FROM / LAST WORDS, refs as chips, "231 TOKENS · BUILT FOR A CLOUD MODEL", `wrap_up_session` hint for an MCP source, Refresh first / Cancel / Copy…, "Copying is off … Turn on" with the hidden-type explanation. This is the right design.

1. `context-menu.png` is a broken frame: canvas counter "00 entries" beside "53 originals", a stray empty rectangle outline in the middle of the canvas (still visible under the modal in the other three), the particle wordmark "cortex" over the brain, the menu covering the conversation name it belongs to, a clipped red button at the bottom right.
2. `choose-list.png` lists "MEMORY" and "Tidepool · project instructions" as conversations – a memory file and project instructions are not chats with a last human message.
3. `preview-sheet.png`: the hint box touches the header line (no gap); "Refresh first" is offered although §4 says the `wrap_up_session` proposal comes *instead* for an MCP source; the sheet for a "not processed" conversation with the marker line is not shown.
4. Not shown: Copy enabled as Primary and the copied confirmation, the setting in Settings, Talk-to-it ("carry this over to Claude") in the chat, context menu in list and lifeline, the `hidden` block for a local-only space, OPEN / DECISIONS sections with content. Mode, prompt, resource, CLI, echo rule and tests 1–12 cannot be seen at all.

To 8: a clean context-menu screenshot, only real conversations in the list, the not-processed marker and the copy-on state shown, Refresh/wrap-up per the spec, the missing entry points.

### Built-in AI – 5

From `docs/BUILTIN_AI.md` only; there is **no screenshot** of any built-in AI surface.

1. The acceptance line says "all 16 tests green". The document itself says: test 5 (`t22_05`, 1,000 JSON calls) is `#[ignore]`d with 8 of 514 answers invalid; test 10 (60 fps on the M1 8 GB) is open, the device was not available; the notes critic score is open.
2. **Ask is No AI**: F1 0.530, JSON 83.3 %. Notes are "waiting". So the two tasks a person sees directly (asking, notes) do not run on the built-in model; only sorting, facts, lessons, preferences do (0.984 / 0.821 / 0.964 / 0.864 – good, and honestly reported).
3. RAM: the eval runs peaked at 379–392 MB beyond the model file against the 350 MB limit; "why the eval runs are higher is open". ramcheck's 330 MB passes.
4. Speed 26.1 tokens/s = 20.6 words/s, 11–26 s per case; a 530-case run took 267 min. The reference Mac often did not meet the load rule, so the AI waits for long stretches.
5. §6's threshold (85 % of a reference model) was replaced by fixed absolute numbers; no reference run. Stated openly, but it is a departure from the spec.
6. One model for small and medium tier, none for ≥ 32 GB, MLX not measured.
7. Onboarding choice with "Recommended" and "Download now / Later", Settings → Local engine (model, size, licence, speed, quality line per task, Change / Remove), download job in Activity, status line "Built-in AI · organising …", the "No-AI method (built-in model not good enough yet)" line, Intel notice: none of it is shown.

To 8: Ask prompt fixed until JSON ≥ 99 % and F1 ≥ 0.80 (or the UI line shown in a screenshot), `t22_05` un-ignored and green over 1,000 calls, notes scored, the 350 MB overrun explained or fixed, test 10 measured or formally waived by the owner, screenshots of onboarding, Settings and the download job.

## Checklist items that cannot be judged from the material

- **Acceptance video** "in Claude Code a known lesson is injected automatically and followed" – not among the videos.
- **Recall < 300 ms p95** – no measurement in the material (the log shows single rows of 318 and 325 ms).
- Recall engine internals (hybrid search, RRF, re-ranking, packer), **MCP server** stdio + HTTP with tools/resources/prompts and its contract tests, **Touch ID approval per agent / rights per space**, **Claude Code hooks** in action (only the config diff is visible), the **`cortex` CLI**.
- Set-Up: the run in progress, errors, real configs (the screenshots are an invented home, as stated on screen).
- Talk-to-it beyond "show … from last spring": table, correction, folder merge, notes refresh; banner stack; undo failed.
- Tutorial steps 2–6, done and closing states, untouched real record.
- Animations: Calm and Off variants, frame times, `cortex demo <name>` trigger, Esc abort, edge strike of the lesson bolt, hover re-draw of a source line.
- Carry over: mode, prompt `continue_from`, resource `cortex://carry/{conv}`, CLI `cortex carry`, Talk-to-it entry, copy as concealed pasteboard type, echo rule (04 §7.2), all twelve acceptance tests.
- Built-in AI: every UI part (onboarding, Settings, Activity job, status line, Intel notice, licences), download (click only, resume, SHA-256), `cortex-llm` socket/sandbox, memory-pressure exit, tests 1–4, 7–9, 11–16 as executed results.
- States demanded by §4.10 for the new views: loading, error, offline, very many rows, very long texts, foreign scripts, no permission.
