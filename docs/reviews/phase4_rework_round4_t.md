# Phase 4 rework, round 4 (agent T) — tutorial, talk-to-it, Set-Up, Recall Log, Memory, carry over

Answer to critic A's round-3 verdict (`phase4_round3_criticA.md`, 7.5/10), items 1–14 of agent T in
the round-4 brief. Films and the built-in AI are agent F's (`phase4_rework_round4_f.md`).

**How the material was made.** Branch `p4/round4-tutorial` (from `main` ac5d2ea, `main` 5de855d merged
in). A debug service (`--features dev-identity`) on invented records under `target/p4t/` of this
worktree: `h` = the demo corpus (50,000 entries) + the invented memory of `p4ui_api::seed`, `e` = an
empty record; agents found in invented homes `target/p4t/ha` and `target/p4t/ea` (fixture copies,
made fresh before each Set-Up run). Each record has its own test profile (user `demo`, password made at
random and kept only in the invented home) with the sign-in at start off. The page from Vite on port
5251 (`app/vite.p8demo.config.ts`), headless Chrome, `scripts/p4_shots.mjs` and
`scripts/p4_round3b_shots.mjs`, `settle()` before every shot. No window came to the front, no saved
view setting changed, no network, no AI was called. Every image named below was looked at after it was
taken.

Shots marked *(store)* set one state in the page's store, *(service refuses)* replace one answer with
the error the service gives: design proof only (unchanged from round 3: `ai-undoing`, `ai-undo-failed`,
`ai-local-only`, `ai-model`, `setup-running`, `setup-none`; `ai-error`, `ai-not-set-up`, `ai-budget`,
`setup-error`). Everything else is the real app.

## Critic item → what changed → proof

| # | Critic item | What changed | Proof |
|---|---|---|---|
| 1 | After the Undo of step 2 the camera stays turned (ball, labels on each other), through steps 3–4 | Cause: the Anatomy's idle turning (09 §2.4, 2°/s) ran on during the tutorial. The tutorial now holds the Anatomy still, and every window action keeps the camera it found: its Undo turns the view back with the form (the table builder's Undo too) | `tutorial-step2-undo.png` (view cube L, the brain in its form, labels apart), `tutorial-step3.png`, `tutorial-step4.png`, `tutorial-step4-undo.png` |
| 2 | Step 1: the eight entries do not visibly light up | Cause: the eight thesis entries lie at the end of the stem, below the canvas. A "show me" with ≤ 40 hits now rings each lit entry (14 px hairline) with a tag "8 LIT"; when some are out of view the camera widens just enough to take them in; Undo turns it back | `tutorial-step1.png` (ring cluster and "8 LIT" at the stem's end), `tutorial-step1-undo.png` |
| 3 | Table builder: step list and label gone, no way back to step 3; answer "projects by month"; table stops at 4 of 10 months | The step list with "TUTORIAL · DEMO CORPUS" stands beside the table builder, step 3 open with "Try it" (which goes back to the Brain) and a line "go back now". The answer: "Projects by month: 1,515 entries in 9 rows over 10 months, from March 2026 to December 2026. Below are the first 4; all 10 are in the table builder, open in Numbers." Under the table: "+6 more columns (2026-07 to 2026-12) in the table builder" | `tutorial-step2.png`; vitest `the table answer` |
| 4 | Undo of step 4: rec_1516 → rec_1517 | The inspector's RECORD names the entry's first version, the same over corrections and their Undo; HISTORY names each version's own number (`v3 · rec_1517 · … · current`). The service sends `short` per version | `tutorial-step4.png` and `tutorial-step4-undo.png` (both RECORD `rec_1501`) |
| 5 | "Opened:" before things that are not opened | Each action has its verb: Opened (a view, the table builder), Corrected, Merged, Refreshed | `tutorial-done.png` ("Corrected: …", "Merged: “Memory and Machines” into “Thesis” …", "Refreshed: note …"), `tutorial-step2.png` ("Opened: Table builder …") |
| 6 | "Leave the tutorial" in the closing state not the filled primary | Filled primary (active background) when all six are done | `tutorial-done.png` |
| 7 | The brain stem runs through the time histogram | The histogram stands on a plate of the background colour that fades at its edges; canvas labels keep clear of it | `tutorial.png`, `tutorial-done.png`, `tutorial-step2-undo.png` |
| 8 | Message head: "No AI" on some answers, none on others | One rule: every finished answer names the model that wrote it, or "No AI" — tables, actions, shows and errors alike | `tutorial-step2.png`, `tutorial-done.png`, `ai-banner-stack.png` |
| 9 | `ai-banner-stack.png`: lens says atlas 10,630 while the bubble says 4,510; bubbles without label | Clusters and Spheres answer inside a time window with the window's counts and say why circles are empty: "13 groups by project, as there are no spaces yet. In this time range the largest is atlas, 4,510 entries. 3 groups have nothing in it; their circles stay empty and unlabelled." | `ai-banner-stack.png`; vitest `the lens answer inside a time window` |
| 10 | "showing last spring as wheel" | "as a wheel" (`demos.ts`; the undo film is agent F's to record again) | code; F's `undo.mp4` |
| 11a | Set-Up: first scrolled row cut hard under the sticky head | A 24 px fade under the head | `setup-diff.png` ("The cortex command" fades out) |
| 11b | Hooks switch left of "Show change" | Every optional part: text, then "Show change", then the switch at the right edge; a later part is greyed | `setup.png`, `setup-diff.png`, `setup-disconnect.png` |
| 11c | WILL DISCONNECT not shown | Set Up opened again after a run, Claude Code switched off | `setup-disconnect.png` (real state) |
| 11d | `setup-run.png` a second run | A clean first run on a fresh record and a fresh invented home: "Add the Claude Code hooks" done (not "already there"), four agents connected; its end state from the top | `setup-run.png`, `setup-done.png` (new) |
| 12a | 475 / 501 ms first reads | Cause (product): starting or leaving the tutorial emptied the service's caches, so the next read built the recall index again (and loaded the encoder if it had gone after a minute idle, spec 20 §3.2). Now the tutorial's demo record has caches of its own — the person's stay warm — and the index is built in the background as soon as the service is up. In this round's record the first Your AI read of the session took 96 ms and the next 29 ms (debug build, load ~20) | `recall-log.png`, `recall-log-open.png` (no row over 300 ms; the seeded read at 318 ms was invented data and is 128 ms now). Measurements below |
| 12b | `recall-log-open-repeats.png` the same file as `-open` | `-open` opens a Claude Code read (lesson + two passages); `-repeats` opens Your AI's merge-queue read with "(said 5 more times)" selected | both files, different content |
| 12c | Today = 110 reads of the shot script | Today is the seeded agents' reads (13 different reads of five clients: Claude Code, Cursor, Codex CLI, Gemini CLI, Your AI) and two questions asked in Your AI: "Today: 14 reads · Claude Code 5 · Your AI 3 · Cursor 3 · Codex CLI 2" | `recall-log.png` |
| 12d | The two decisions on every read, also "capital of Mongolia" | Spec 05 §18.7 gives the project's active decisions; the project came from §18.2 step 5's third rule, implemented as "the same client's last read in 2 h". The spec says the client's last *conversation*: a read outside any conversation (Your AI, `cortex ask`) now gets no guessed project. Test `a_project_carries_over_only_inside_a_conversation` (recall.rs): Mongolia in the app → no decisions; an agent's next prompt in the same session keeps its project | `recall-log.png`, `recall-log-open-repeats.png` (project="none", no DECISIONS on Your AI's reads); D-080 |
| 13a | No shots of Edit inline and the Forget modal | They did not exist (both buttons were disabled). Built: Edit inline (the object becomes a field; Save writes a new fact by the person, the old one superseded), Forget (a modal that says what happens, then retracts the fact; `human_overrides` keeps a later run from bringing it back). `POST /api/memory/facts/{id}/edit\|forget`, the person only. Test `a_fact_is_edited_into_a_new_one_and_forgotten_by_retraction` | `memory-edit.png`, `memory-forget.png` (new) |
| 13b | A lesson with "0 sources" | The invented lesson had no evidence in the demo corpus (it spoke of pnpm). It is now the corpus's own lesson ("Write commit messages in the imperative mood …") with the person's two corrections as its sources | `you-lessons.png` ("2 sources", "3 sources") |
| 14a | "(since …)" is the processing day | OPEN says when the direction was said: its first entry's claimed or sealed time | test `carry_t09_…` (a direction noted a month later shows the day it was said). No shot: this invented record has no open directions |
| 14b | `hidden` not inside the block | The empty block's frame carries `hidden="42" hidden_reason="space_not_allowed"` | `preview-hidden-local-only.png`; test `carry_t01_…` |
| 14c | Copy / Refresh offered for an empty block | Only "Close" | `preview-hidden-local-only.png` |
| 14d | CONVERSATION value centred, under the menu | Left-aligned; the menu opens under the whole value (title and "Carry over…") | `context-menu.png` |
| 14e | Names in the cloud block (pseudonyms, ac5d2ea) | Verified: a conversation that names Mara Lind, carried over from the list's menu, shows "send the pricing page to ‹person:P1›". (The invented record knows her as a person entity; seed of this round.) | `context-menu-list-preview.png`, `context-menu-list.png` |
| 14f | Trigger words as noise in the cloud block | The No-AI template lesson's keyword list (05 §8.7) is no condition: the packer leaves "(applies: …)" out when it is only such a list | `pack.rs` test `a_keyword_list_is_no_condition` |

## Recall latency (item 12)

Measured on the debug service of the shots (`--features dev-identity`), `POST /api/ask`, the Mac under
load from other agents (load average given). Not release numbers; the release p95 of round 3 stands
(149 ms recall, 28 ms Ask).

Run 2026-12-06 22:39–22:42, load average 6.7–11 (falling as other agents finished), each question
asked once (no answer from the results cache), record `h`:

| Moment | Question | ms (run 1 / run 2) |
|---|---|---|
| service warm | merge queue · device clock · change log | 293 / 186 · 112 / 47 · 517 / 371 |
| in the tutorial (demo record) | thesis | 17 / 19 |
| **first two after leaving the tutorial** | replication test · sqlite schema | **179 / 159 · 101 / 34** |
| after 70 s idle (the encoder had gone, 20 §3.2) | kickoff call · retainer | 52 / 34 · 21 / 4 |

So the read after leaving the tutorial is now in the range of any other read; the 475 / 501 ms rows of
round 3 were the index built again after the caches were emptied (fixed). What remains is
question-specific: "change log" (a phrase in thousands of entries) takes 370–520 ms in this **debug**
build under load — the shots' build. That is not the product's number; the release measurement of
round 3 (`recall_p95.rs`, 150 calls: Ask p95 28 ms, recall p95 149 ms) is the one to judge, and it was
not run again here. In the shots of this round no read is over 300 ms (`recall-log.png`: 96 ms for
the session's first question, 29 ms for the second).

## Not done / open

- Films: none recorded by agent T. "as a wheel" is in the code; `undo.mp4` is agent F's to record.
- `recall-log-over.png` is round 3's (this round's record has no read over the 300 ms budget, so the
  over-budget tooltip could not be shot again).
- `context-menu-inspector`, `preview-sheet.png`, `preview-refresh-*.png`, `choose-list.png`,
  `copy-*.png`, `settings-carry-copy.png` were not taken again (not in T's list).
- No OPEN line in any carry shot: the invented record has no open directions. The "since" fix is shown
  by the test only.
- Fact Forget retracts; it does not delete the fact (D-080).
- Touch ID per agent, signing, the acceptance video: owner items, unchanged.

## Gate

Run 2026-12-06 on this branch (with `main` 5de855d merged), load 10–40 from other agents:

- `cargo fmt --all -- --check` ok. `cargo clippy -p cortex-core -p cortex --all-targets -- -D warnings`
  ok, and with `--features cortex/dev-identity` ok.
- `cargo test -p cortex-core -p cortex --features cortex/dev-identity --no-fail-fast`: **1,227 passed,
  17 failed, 14 ignored.** Each failure checked:
  - 8 `builtin_tests` (cortex) and 3 in `tests/builtin.rs` (cortex-core): the helper
    `target/debug/cortex-llm` was missing in this worktree's target (a workspace build makes it). With a
    link to main's helper, run alone: green (27 of 27 together with the next two groups; core
    `builtin` 4 passed, 1 ignored).
  - 3 `hooks_api` wall-clock tests (the known load issue: 202 ms against its limit) and
    `sec23b` r05/r06 (a fixture client waits 90 s for an answer): green alone (in the 27 above).
  - `sec23_t09_release_has_no_dev_identity`: it builds the whole release binary in this worktree's
    target; stopped by me after 15 minutes to keep the Mac's load down. Not run. It does not touch
    anything this branch changed.
- New tests: `recall.rs` `a_project_carries_over_only_inside_a_conversation`; `p4ui_api`
  `a_fact_is_edited_into_a_new_one_and_forgotten_by_retraction`; `pack.rs`
  `a_keyword_list_is_no_condition`; `carry_over.rs` t01 (`hidden` in the frame) and t09 (OPEN "since"
  is the day it was said); vitest `the table answer`, `the Forget modal of a fact`, `the lens answer
  inside a time window`.
- `app/`: `npx tsc --noEmit` ok, `npx eslint . --max-warnings 0` ok, `npx prettier --check .` ok,
  `npx vitest run`: 76 files, 665 of 666 passed; the one (`lab.test.ts` "the editorial serif …
  appears only in the Scoreboard") green alone (12 of 12).
