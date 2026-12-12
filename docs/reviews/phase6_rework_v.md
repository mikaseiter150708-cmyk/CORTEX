# Phase 6 rework, agent V — Council, Constellation, Pipeline, Code Swarm, Agent Ops

Branch `p6/rework-views`. Decision D-085. Critic: `docs/reviews/phase6_criticA.md` (4.0/10).
All pictures and films come from one build of this branch, on an invented record (the demo corpus
plus `POST /api/p6b/demo`), in headless Chrome at 1440 × 900. Shots are 2880 px wide (device scale 2),
films 1440 × 900 at 30 fps, frame-exact (`scripts/demo.mjs`, `--skip-boot`).

**Scripted, invented, said plainly:** the Council members of the demo are scripted (no model call is
allowed here). Each waits a fixed pause per answer, so a run takes the time a real one would; the
header shows the measured length of that scripted run. The router scores are invented. The light dots
of the films and shots are real tool calls (`search`, `lessons_for`, `recall` on the record) made by
five invented agents through the same door code every agent uses.

## Critic items → what changed → proof

| Critic item | What changed | Proof |
|---|---|---|
| (a)4 `constellation`, `pipeline`, `swarm`, `ops` not in `cortex demo` | Added to `DEMOS` (`crates/cortex/src/main.rs`); each film is a demo of `app/src/agents/demos.ts` | `docs/videos/phase6/constellation.mp4`, `pipeline.mp4`, `swarm.mp4`, `ops.mp4` |
| (a)4 film the light dots | A tool call stands as `running` while it runs and sends `tool.call` on arrival and answer; a dot runs in, waits at the core, runs back green on the same line; the core pulses per answer. Off: no dots, counts only | `docs/videos/phase6/constellation.mp4`, `constellation-off.mp4`, `docs/screenshots/phase6/council/constellation-light-dots.png` |
| #5 Constellation nearly empty; no counts per agent | Every agent shows "N CALLS TODAY · N OPEN"; the last hour plays again dimly in a loop (said on the view); open calls get a label on their line | `council/constellation-light-dots.png` |
| #5 "SERVING · 2 CALLS OPEN" beside a list of DONE/ABORTED runs | SERVING counts exactly the open rows of `tool_calls` (13 test 13); the open calls are listed beside the view ("OPEN CALLS · 2", who, which tool, since when); the run list now has its own heading "Council runs" | `council/constellation-light-dots.png`; test `constellation_counts_open_calls_and_certified_answers` |
| #3 Pipeline shows raw JSON and raw markdown | Each cell carries `text` from the service: RECALL names the entries by title, VERIFY says who checked whom and why, COMPOSE without marks; the answer below is set as headings, a list, origin tags ("CLAUDE · 2 SOURCES") and a status line | `council/pipeline.png`, `council/pipeline-answer.png`; test `demo_seed_fills_the_views`; vitest "writes the composed answer as text" |
| #3 run title starts with "demo:" | Demo rows are marked by ids, slugs and source, not by words | `council/pipeline.png` |
| #4 "0 S" for a run of three models | The header says the measured length (`380 MS`, `6.5 S`, `41 S`, `3 MIN 05 S`) | `council/pipeline.png` ("6.5 S") |
| Stage row cut at the fold | Constellation lower (900 × 360), cells cut to four lines (full text in the tooltip and the answer); the Pipeline film scrolls to it and to the answer | `council/pipeline.png`, `pipeline.mp4` |
| (a)4 film the pipeline running | A run is played back at the real offsets of its steps; the header counts up; new cells scramble in (Full only) | `docs/videos/phase6/pipeline.mp4` |
| (a)5 / item 14: no window shows router scores or "too few" | Router window under the Pipeline: score per model × task kind, "too few" with the count under 20 observations, the model the router picks ("nobody yet") | `council/router-window.png`; vitest "Lab → Council" |
| #6 Code Swarm hairball; edges look the same; no legend | Two line kinds with a legend: imports solid, steps one after the other dashed and only those made twice or more ("Show every step" shows all); lines bend towards the core into bundles | `code/swarm.png`, `code/swarm-every-step.png` |
| #6 cards touch; `seed.py` on other edges | Cards are pushed apart until none touches another or the core; places stay put while scrubbing | `code/swarm.png`; vitest "places cards so that none touches another" |
| #6 `places.rs` twice with no folder | Equal names carry their folders: `routes/places.rs`, `tests/places.rs` | `code/swarm.png`; vitest "names equal file names by their folders" |
| #7 access marks too small | Words on each card ("3 READS 2 EDITS", "NEW"), coloured read / edited / new, counted up to the time line | `code/swarm.png`, `code/swarm-minute-10.png` |
| #8 browser-blue slider; "50 MIN" vs "0H 49M" | Hairline with a tick per access (edits magenta, new green) and a square handle; "57 MIN OF 57 MIN" in the header's words | `code/swarm.png` |
| #9 "2038 TOKENS" vs "2,057" | One number: the swarm uses the sum Agent Ops uses, with commas ("2,032 TOKENS" in both) | `code/swarm.png`, `code/ops-past.png`; test `agent_ops_roles_rules_matrix_and_status` |
| #9 "LATENCY 18.1 S" unexplained, "CONTEXT ≈" | Each metric has a line saying what it is; no "≈" | `code/ops-past.png`; vitest "Lab → Code" |
| (a)4 film the swarm fly-in and scrub | Cards fly out of the core as the time line builds the session; a card opens; back to minute 10 | `docs/videos/phase6/swarm.mp4`, `code/swarm-card-open.png`, `code/swarm-minute-10.png` |
| #17 / item 5: role tiles, terminal, pipeline, matrix, emblem below the fold | Poster: metric row, six role tiles beside the emblem, terminal, build pipeline (one word per part), verification matrix with a legend; shot scrolled | `code/ops-past.png`, `code/ops-live.png` |
| (a)4 Agent Ops live | A live session grows part by part through the live import; the view follows each event (status, emblem pulse, terminal, matrix) | `docs/videos/phase6/ops.mp4`, `code/ops-live.png` |
| #10 window titles "cortex — Directions" | "cortex — Council", "cortex — Code Swarm" | every shot's title bar |
| Blueprint (14 test 14) | Views use tokens only; the Pipeline's green is dark on paper (5.8:1) | `code/swarm-blueprint.png`, `code/ops-blueprint.png`, `council/council-blueprint.png` |

## Spec tests and logs

| Spec test | State | Proof |
|---|---|---|
| 13: 1, 2, 19 | pass | `docs/logs/phase6/spec13_tests_1-9_11_13_19_council.log` (`all_eight_stages_one_block_and_origins`) |
| 13: 3, 4 | pass | same log (`over_budget_sends_nothing_and_abort_shows_what_was_paid`) |
| 13: 5 | pass | same log (`local_only_space_stays_out_with_a_visible_note`) |
| 13: 6, 7, 8 | pass | same log (`disagreement_arithmetic_and_lessons_at_verify`) |
| 13: 9, 11 | pass | same log (`router_scores_feedback_and_routing`) |
| 13: 12 light dot within 100 ms | see numbers | `docs/logs/phase6/spec13_test12_light_dot_within_100ms.json` |
| 13: 13 | pass | same council log (`constellation_counts_open_calls_and_certified_answers`) |
| 13: 18 (Constellation, Pipeline; Candidates is phase 8) | see numbers | `docs/logs/phase6/spec13_test18_spec14_test17_frame_times.log` |
| 13: 20 Motion Off | pass | `docs/logs/phase6/spec13_test20_spec14_views_vitest.log`, `constellation-off.mp4` |
| 14: 1, 2, 3, 5, 6, 7, 19, 20 | pass | `docs/logs/phase6/spec14_tests_1-3_5-11_19_20_swarm_ops.log` |
| 14: 8, 9, 10, 11 | pass | same log (`agent_ops_roles_rules_matrix_and_status`) |
| 14: 4, 10 live (< 1 s) | see numbers | `docs/logs/phase6/spec14_tests4_10_live_file_and_status.json` |
| 14: 14 Blueprint vs Original | for the critic | the three Blueprint shots beside their dark ones |
| 14: 17 (2,000 cards, 20,000 lines at 60 fps) | **not met** under the load measured | frame-time log |
| 14: 18 `cortex swarm --live` | route proof | `docs/logs/phase6/spec14_test18_swarm_live.log` |

## Numbers

- **13 test 12** (light dot within 100 ms of the call): 50 of 50 calls, median 2 ms, max 8 ms at load
  13; under heavy load (24) 38 of 40, median 11 ms, p95 344 ms, max 386 ms.
- **14 tests 4 and 10** (live, < 1 s): a new file shown 74–178 ms after the entries were stored; STATUS
  changed 54 ms (THINKING → EDITING) and 243 ms (EDITING → TESTING) after; load 29–32.
- **13 test 18**: Constellation with light dots 60.0 fps (p95 20.0 ms, load 13); Pipeline playing back
  59.9 fps (p95 19.7 ms, load 42). The Candidates part (200,000 threads) is phase 8.
- **Code Swarm, 21 files, scrubbed:** 60.0 fps (p95 20.1 ms, load 14).
- **14 test 17 — not met.** 2,000 cards and 20,000 lines, scrubbed from start to end: 33 fps, p95 93 ms
  at load 16 (the canvas itself draws in 1.6 ms; the rest is the view's work per frame). Before the
  canvas the same session in SVG ran at 0.3 fps.

## Test runs

- `cargo fmt --all -- --check`: clean. `cargo clippy -p cortex-core -p cortex-tools -p cortex
  --all-features --all-targets -- -D warnings`: clean.
- `cargo test -p cortex-core -p cortex-tools -p cortex --all-features --no-fail-fast` (load 50–180):
  1,270 passed, 22 failed. 10 of the failures are the known load flakes (hooks_api timing, launcher,
  sec23b fixture waits); run again alone, all 19 tests of those groups pass. 12 are the built-in AI
  tests (spec 22), which need `target/debug/cortex-llm`; this worktree did not build that helper
  (`cargo build -p cortex-llm`), so they stop at "cortex-llm is missing". No test of a crate this branch
  changed in its logic failed: `p6b_council` 9/9, `p6b_swarm` 2/2, `cortex-tools` contract 17/17.
- `app/`: `tsc --noEmit` clean, `eslint . --max-warnings 0` clean, `prettier --check .` clean, `vitest
  run` 613 of 615 under load 140; the two others (`YourAI` sources button, the editorial-serif scan
  timing out at 48 s) pass when run alone (20/20).
- `scripts/forbidden.sh` clean; `scripts/check_no_test_unlock.sh` and `check_no_dev_identity.sh` on the
  release binary built by `sec23_t09`: no development unlock, no development identity.
