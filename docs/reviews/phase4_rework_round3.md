# Phase 4 rework, round 3 — Your AI, tutorial, Set-Up, Recall Log & Memory Inspector

Answer to critic A's round-2 verdict (`phase4_round2_criticA.md`, 7/10) for these areas. One line per
round-2 defect: defect → what changed → what proves it. Animations, carry over and the built-in AI's
screens are another package (not touched here: `docs/videos/`, `phase4-carry/`, `phase4-builtin/`).

**One build.** Every screenshot in `docs/screenshots/phase4/` was taken again from this branch
(`p4/round3`, which starts from `main` with both round-1 branches merged): the debug service
(`--features dev-identity`) on an **invented record** (`target/p4home`: the demo corpus of 50,000
entries plus the invented memory of `p4ui_api::seed`; agents found in an invented home
`target/p4agents`), the page from Vite on port 5243 in headless Chrome (`scripts/p4_shots.mjs`). No
window came to the front, every page opens with `motion=full` (no saved view setting changes), no
network, no AI was called. Before every shot the page's text must stand still for 600 ms
(`settle()` in the script), so no help text or banner is caught in the middle of its scramble.

Shots marked *(store)* set one state in the page's store, *(service refuses)* replace one service
answer with the error it gives; they are design proof only. All others are the real app.
**`recall-log-empty.png` is a real empty record now** (`target/p4empty`, no corpus, no reads).

## Your AI column & talk-to-it

| Round-2 defect | What changed | Proof |
|---|---|---|
| Two builds; films/tutorial with the round-1 Ask | Both branches are merged; all shots of these areas are from this one build | every PNG of this list |
| Actions tab cuts the line ("31 May 2…") | The Actions tab's line wraps like the chat's; the count is never cut | `ai-actions.png` |
| "Show me …" answers "Closest passages: [1]…[5]." with no sentence | New `POST /api/viz/show` (`recall/show.rs`): one sentence from the same hits the canvas lit, in the period the window shows: "1,477 entries about “merge queue” between 1 March 2026 and 31 May 2026. The first is from 1 March 2026, by the assistant [1], the last from 29 May 2026, in your words [5]. Between them: [2] [3] [4]." No model is asked. | `p4ui_api` test `show_says_count_span_first_and_last_with_sources_in_date_order_inside_the_period`; `ai-show-hits.png` |
| Sources not in date order (5, 8, 6, 2, 14 Mar) | The show answer picks the first, the last and three spread between them, in date order; SOURCES lists every answer's sources in their numbers' order | same test; vitest `keeps the mark after a chip on its line, and lists the sources in their numbers`; `ai-show-hits.png` |
| Sources outside the stated range (`ai-banner-stack.png`: Jun and Nov under "the same time range") | The show answer reads the range the window keeps (`window.ts` `range`), so every source lies inside it; with nothing in the period it says so and how often the topic comes up outside it ("Nothing about … between … Outside that period it comes up in 15 entries, the first on 3 June 2026 [1].") | same test (summer: nothing, the outside count); `ai-banner-stack.png` (sources 1 Mar – 29 May 2026 under "the same time range" of last spring) |
| Source rows one cut line; the topic not in view | Excerpts of ≤ 90 characters around the topic (`ask::SOURCE_EXCERPT`, `show::EXCERPT`), two lines per row (line clamp) | `ai-answer.png`, `ai-hover.png`, `ai-show-hits.png` |
| Mono word "claimed", unexplained and not everywhere | Dropped. Every source row carries the seal of 08 §3.18 instead — hollow ring "Unverified date · claimed … by the import", full disc "Verified · sealed …" — the same marks as the legend bottom left, from the citation itself, so the same everywhere | vitest (seal names); `ai-answer.png`, tutorial step 6 (full discs for live entries) |
| Hover row without "Save as note"; ✓ ✕ read as close/delete | Copy · Save as note · Helpful · Not helpful (thumbs up / down, 12 px strokes). Save as note writes the answer and its sources into the record as the AI's words (`POST /api/add`, `as_machine`, kind `answer`), never as the person's | vitest `has Copy, Save as note and thumbs on an answer`; `ai-hover.png` |
| A lone "." after the chips | The mark after a chip stays on its line with it (nowrap pair) | vitest (glued "1."); `ai-hover.png`, `ai-show-hits.png` |
| Model name cut ("claude-so…") | "+ world knowledge" moved to the tab row; the dropdown has the head's width | `ai-model.png` *(store: no model may be called)* |
| Budget: "Try again" offered; disabled input looks enabled | No "Try again" for a used-up budget; the field is dashed and dimmed with "Waiting for next month’s budget"; no "Change budget" (Budgets & costs is LATER) | vitest `says why it could not answer` (no Try again, field disabled) and `offers Try again for an error that may pass`; `ai-budget.png` *(service refuses)* |
| Banner cuts the word that matters ("render qu…") | The banner takes its text's width up to 640 px (it was limited to half of Zone C by its centring); beside the tutorial's step list it is centred in the free part | `ai-show.png`, `tutorial-step6.png` |

## Tutorial (08 §5.17, test 46)

| Round-2 defect | What changed | Proof |
|---|---|---|
| Step 6 not built (`refresh_stale_notes` skipped every note) | `refresh_stale_notes` runs the note writer of 05 §12: after the yes (a free estimate, confirmed by the person's own sentence), every stale note with a subject is rebuilt by the **No-AI note** of §12.8 ("No AI: extraktive Note") at once — the built-in model's notes task is "waiting", so No AI — or, when the built-in model's notes quality is not No AI, a `write_notes` job is queued for the worker under its gates. Each refreshed note answers with its version and the entries it came from; the refresh is one action with **Undo** (`store::revert`: what the run added is retired, what it retired stands again, the earlier body comes back as a new version, the note is stale again). Nothing calls an external AI. | `setup_api` test `t08_46_tutorial_steps_change_only_the_demo_record` (refresh, sources, banner, undo → version + 1, stale); `tutorial-step6.png`, `tutorial-step6-undo.png` |
| Closing state not reachable | All six squares filled and "You’ve tried everything. Undo works on all of it." with "Leave the tutorial" as the primary button | `tutorial-step6.png`, `tutorial-done.png` |
| Demo record not reset (six versions under step 4's entry) | Every start builds the demo record afresh (`tutorial.rs`: the old one is retired, not freed — a page or job may still hold its `&Db`); a second run finds one version, no action of the first run, the note stale again | test 46 (second start); `tutorial-step4.png` (history: 2 versions) |
| Step 1 "I couldn't find this" under "showing your thesis" | Step 1 is a "show me": the new show answer; the demo record has the person's thesis notes of last spring (8 entries, imported with their dates) | `tutorial-step1.png` ("8 entries about “thesis” between 1 March 2026 and 31 May 2026 …", 8 lit) |
| Step 3: "this idea" without referent, no "first" | "this idea" / "this" is read as the topic the person last asked to see, and the answer says so ("“this idea” is your thesis, from what you last asked to see."), then "First mention: 4 March 2026, in your own words [1]" with the rest in date order | vitest `reads "this idea" as the topic last asked to see`; `tutorial-step3.png` |
| Step 5: canvas the same before/after; folders not named | The merge happens in the Brain's Folders form: the canvas snapshot now carries each record's folder and the folders' names (`viz.rs`), the Folders form has one row per folder, the merge turns the rows "Thesis" (9) and "Memory and Machines" (10) into one row "Thesis 19" beside "Not in a folder"; the banner, the chat and the action line name both folders; Undo moves the entries back and returns to the form before (Anatomy) | `p4ui_api` test `the_canvas_snapshot_carries_folders_and_a_merge`; `tutorial-step5.png`, `tutorial-step5-undo.png` |
| No "Undone." in any undo shot | Each undo shot is taken while the banner says "Undone." | `tutorial-step{1,2,4,5,6}-undo.png` |
| Brain not back in its form after Undo; labels on each other; "QUICK CAPTURE CHATS" twice | The undo shots wait for the backward morph; the tutorial's own entries use the demo corpus's quick-capture source (one "Quick capture" group, not two); labels never sit under a panel over the canvas (the step list) | `tutorial-step2-undo.png`, `tutorial-step5-undo.png` |
| Chat not at its end | Each step shot scrolls the chat to its end first | `tutorial-step{1,2,3,5,6}.png` |
| Help text caught mid-scramble (`learn.png`) | Every shot waits until the page's text stands still | `learn.png` |

## Set-Up (08 §5.32, 07 §8.9)

| Round-2 defect | What changed | Proof |
|---|---|---|
| No retry for a skipped step; row stays "WILL CONNECT" | After the run: "Try “Connect Codex CLI” again" beside "Bring in your sources" (only the failed optional steps run again); the agent's word says NOT CONNECTED | vitest `goes on past an optional step that fails` (retry clears it), model test `offers the optional steps that failed again`; `setup-error.png` *(service refuses)* |
| Head still "THIS WILL INSTALL:" after the run | "Installed:" and the title "cortex is set up" once the run is over (not when a required step failed) | same vitest; `setup-run.png` |
| Pointers to LATER pages ("Settings → AI agents") | "No AI agents found on this Mac. Install one, then open Set Up again (You → Recall Log) to connect it." | `setup-none.png` *(store)* |
| "Chrome extension" greyed without a word | It says "Comes in a later version. Nothing is installed for it now."; its switch is off and nothing is planned for it (the step "pair it from the extension" was not real) | model test; `setup.png` |

## Recall Log & Memory Inspector

| Round-2 defect | What changed | Proof |
|---|---|---|
| `recall-log-empty.png` not empty | Shot on a fresh empty record; the text sends the person to Set Up, which exists ("Connect one in Set Up." + "Open Set Up") | vitest `says so when no AI has read the record yet`; `recall-log-empty.png` |
| Lessons page shot while loading | The shot waits for the lessons and their counters | `you-lessons.png` |
| The same sentence twelve times in a block | The packer hands a passage over once when its words are those of one already packed (Jaccard ≥ 0.8); the kept line says "(said 11 more times)", the delivered items hold it once | `recall.rs` test `near_duplicate_passages_are_packed_once`, `pack.rs` `near_same_passages_share_most_of_their_words`; `recall-log-open.png` |
| Edit on a SUPERSEDED fact | Edit only on facts that hold (active, disputed) | vitest `editable`; `memory-all.png` |
| Five reads of today over 300 ms; no measured p95 | Measured, below: p95 under 300 ms in release and in debug. One cause of slow single reads found and fixed: the tutorial's switch of records empties the caches, so the next read built the index and loaded the encoder (475 ms in `recall-log.png` at 16:52, the first Ask after leaving the tutorial, debug build). The service now builds them right after each switch in the background (`recall_api::warm`); the first Ask after the next switch (17:00) took 15 ms. | `crates/cortex-core/tests/recall_p95.rs`; `recall-log.png` (16:52 before, 17:00 after) |

### Recall p95

`recall_p95.rs` (new, `#[ignore]`, run in release on the 50,000-entry demo record; the 50 queries of
`scripts/recall_bench.py`, three rounds, the results cache emptied before every call so nothing is
answered from a cache; the in-memory index warm as in a running service):

| Build | Load average | Path | n | p50 | p95 | max |
|---|---|---|---|---|---|---|
| release | ~16 (two other agents building) | `recall` (client claude-code) | 150 | 8 ms | **149 ms** | 526 ms (the first call, index cold) |
| release | ~16 | Ask behind Your AI (No AI) | 150 | 3 ms | **28 ms** | 73 ms |
| debug (`dev-identity`), the service of the shots | ~24 | `POST /api/recall` (`scripts/recall_bench.py latency`) | 50 | 32 ms | 101 ms | 189 ms |
| debug, same | ~24 | `POST /api/ask` (Your AI) | 50 | 33 ms | 93 ms | 104 ms |

p95 is under 300 ms in every row, also in the debug build under load. The round-2 rows of 331–515 ms
were reads of a debug service while the Mac was loaded (load 20–24) and its caches cold; no code
path over 300 ms was found, so nothing was changed for speed. The p95 is measured on a busy Mac; the
release numbers are the product's.

## Across the phase

| Round-2 defect | What changed | Proof |
|---|---|---|
| Texts send the person to LATER pages | "Choose one in Settings → Models" (exists) instead of "AI providers"; "Set up an AI" opens Settings → Models; no "Change budget"; Recall Log → "Open Set Up"; Set-Up none-found → Set Up; Today "Needs an AI" → Models; What can leave this Mac: "Set Up (You → Recall Log)", "Settings → Models (AI accounts come in a later version)", time stamps "comes in a later version" | vitest (failReason, Recall Log); `ai-not-set-up.png` |
| Help text captured mid-scramble | `settle()` before every shot | all shots |
| DEMO CORPUS on every shot of the demo record | All shots of the demo record carry DEMO CORPUS (tutorial: "TUTORIAL · DEMO CORPUS" too); the empty record's shot has none, as it holds no demo data | all shots |

## File list (`docs/screenshots/phase4/`, all 53 taken again from this build)

Real state unless marked. *(store)*: one state set in the page's store; *(service refuses)*: one
service answer replaced by the error it gives; both are design proof only.

- Your AI: `ai-empty`, `ai-answer`, `ai-again` (the question twice, the script fails if the answers
  differ), `ai-show` (nothing in the period, said truthfully), `ai-show-hits`, `ai-actions`,
  `ai-narrow` (1024 × 768), `ai-banner-stack`, `ai-undoing` *(store)*, `ai-undone`, `ai-undo-failed`
  *(store)*, `ai-error` *(service refuses)*, `ai-not-set-up` *(service refuses)*, `ai-budget` *(service
  refuses)*, `ai-local-only` *(store)*, `ai-hover`, `ai-model` *(store: no model may be called)*
- Tutorial (demo record built afresh at the start): `learn`, `tutorial`, `tutorial-step1` … `-step6`,
  `tutorial-step{1,2,4,5,6}-undo` (each with "Undone."), `tutorial-done` — all real
- Recall Log: `recall-log`, `recall-log-open`, `recall-log-open-repeats` (new: "(said 13 more times)"),
  `recall-log-30d`, `recall-log-narrow`, `recall-log-over`, `recall-log-gave`, `recall-log-client`,
  `recall-log-search`, `recall-log-empty` (a fresh empty record, real)
- Memory Inspector and Lessons: `memory`, `memory-all`, `memory-empty`, `memory-narrow`, `you-lessons`
- Set-Up (invented home `target/p4agents`, made fresh before the run): `setup`, `setup-diff`,
  `setup-running` *(store)*, `setup-error` *(service refuses: one agent's config write)*, `setup-run`,
  `setup-none` *(store)*, `setup-narrow`

## Not done / open

- The Touch ID panel per agent is a native panel of the shell; a browser shot cannot show it.
- "One answer from a real model, unstaged" (built-in AI) is the built-in AI package's; `ai-model.png` stays staged.
- Label collisions inside the Brain's anatomy are the canvas package's; this round only keeps labels out from under the step list.

## Gate

Run 2026-12-06 on this branch while two other agents compiled (load average 12–24):

- `cargo fmt --all --check` ok; `cargo clippy --workspace --all-targets -- -D warnings` ok, and with
  `--features cortex/dev-identity,cortex-app/dev-identity` ok.
- `cargo test --workspace --features cortex/dev-identity,cortex-app/dev-identity --no-fail-fast`:
  1,255 passed, 10 failed, 13 ignored. Each failure checked:
  - `answers_b_api::fixture` — the committed canvas snapshot of the ANSWERS fixture lacked the new
    `folders` dictionary; written again (`CORTEX_WRITE_FIXTURES=1`, `app/src/canvas/answers/fixture/snapshot.bin`),
    then green; the app's answers tests 60/60.
  - three `hooks_api` wall-clock tests (the known D-056/D-067 load issue) — green alone (16/16 with the fixture test).
  - four `cortex-llm` helper tests (socket `WouldBlock` under load) — green alone (5/5).
  - `audit_script` — needs `node` on PATH; green with it.
  - `directions_view::an_empty_record_has_no_directions_and_no_dead_ends` — fails on this branch's
    base (`main` at the merge of spec 24 expects no `due` count); `main` has fixed the test since. Not
    touched here.
- `cargo test -p cortex --bin cortex --features cortex/dev-identity -- setup_api mcp_host`: 9 of 9.
- `app/`: `npx tsc --noEmit` ok, `npx eslint .` ok, `npx vitest run`: 67 files, 620 tests green.
- Release benchmark `recall_p95` (above): green.
