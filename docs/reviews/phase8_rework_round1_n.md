# Phase 8 rework, round 1 — agent N (Notebooks, Studio, Research, demo record, model wiring)

Branch `p8/round1-notebooks`. Decision: D-081 (`docs/DECISIONS.md`). Critic: `docs/reviews/phase8_criticA.md`.
Round cut short on the owner's word (less usage on polish): C-severity polish not done is listed below.

**How the pictures were made.** One debug build of this branch (commit after merging main, features
`test-unlock` + `dev-identity`), invented records under `target/` only:
- Notebooks: `scripts/p8n_service.sh --model` + `node scripts/notebooks_demo.mjs setup --model --make`, then
  `shots` and `film`. **Model output is the built-in model (Qwen3.5-4B) in a test build** — the pages say
  "built-in model, test build". The model file of the main checkout was only referenced.
- Studio, Research, Reader: `crates/cortex-core/examples/seed_p8_reader.rs` + `scripts/p8_reader_demo.mjs
  shots`, **without a model** (to save time and usage) — these pages say "Extract — no model ran".

| Finding | What changed | Proof |
|---|---|---|
| N13 / L6 / L8 / V1 demo record is one template | `demo/src/talk.rs`: hand-written dialogues per project, 11 invented people, decisions, threads over time (answered later, changed later); same generator interface | `demo/src/talk.rs`; every Notebooks shot |
| No model wired (critic reason 2) | `notebooks::model` (quiz, mind map, gaps, Compare, audio script) and Studio/Research through `llm::call` with schema + quote check; No-AI says so; test-build switch `POST /api/builtin/test-local` | D-081; tests in `crates/cortex-core/tests/notebooks.rs`, `crates/cortex/src/builtin_tests.rs` |
| N1 no audio | Script read by the Mac's voice (`say`) into an `.m4a` with each line's time; player + transcript side by side | `notebooks/audio-player.png`, `audio-script.png`, `docs/videos/phase8/notebooks.mp4` 14–24 s |
| N2 / S1 quiz nonsense | Model quiz with four options and sources; rules quiz only asks "What is X?" for noun phrases | `notebooks/quiz.png`; `studio/quiz-graded.png` (rules) |
| N3 assistant offers as open questions | Only the person's questions; offers filtered; model writes why it is open, no record handles | `notebooks/what-is-missing.png` |
| N4 Compare without contradiction | Model Compare + the rules check the model; the changed view ("Ben says … every commit" / "Ben changed his mind …") shows | `notebooks/compare.png`, film 24–26 s |
| N5 mind map filler words | Model topics; rules stop list grew (mind, time, mentioned …) | `notebooks/mindmap.png` |
| N6 chat does not answer "Why" | Model writes a two-sentence answer with footnotes | `notebooks/chat-footnotes.png` |
| N7 repeated "And there is more" / over length | Rules script never longer than the target; model script for the shots | `notebooks/audio-script.png` |
| N8 / S5 layout squeeze | Evidence panel opens over the studio / list column | `notebooks/evidence.png`; `studio/report.png` |
| N9 interrupt field in the script | Interrupt box in the player column; answer under it; "Go on from line N" | `notebooks/audio-script.png` |
| N10 slides | Chart slides right after the title; slides grow with text | `notebooks/slides.png` |
| N11 raw ids, "(claimed)" | Removed; "(date not proven)" | `notebooks/evidence.png` |
| N12 "Mind map" twice | Saved shows each kind once with "N versions" | every Notebooks shot |
| P3 graded empty answers | Empty answer = "Not answered", never right (core + both pages) | tests (`grade` in core, vitest); the shots' blank answer sits below the fold of `notebooks/quiz.png` and is **not visible** |
| S2 green/red verdicts | Words only (Right / Not quite / Not answered) | `notebooks/quiz.png`, `studio/quiz-graded.png` |
| S3 report not serif | Studio report in `--font-editorial`; the serif test allows Scoreboard + Studio report | `studio/report.png`; `app/src/canvas/lab/lab.test.ts` |
| S4 torn openings | Summaries prefer sentences that stand alone | `studio/report.png` |
| R1 answer lines | Lines weigh coverage of the question; pointing-back sentences weigh less | `research/answer-dead-end.png` |
| R2 chips | List chips keep their size; inline chips larger; NEW mark grey, not green | `research/answer-dead-end.png` |
| Honest labels (P4 for my areas) | "Extract — no model ran" / "Written by … (built-in model, test build)" in Notebooks, Studio, Research | all shots |
| K1 / K2 / K4 docs | CHECKLIST phase 8 on the spec list; PROGRESS Notebooks section; SUPERSET Learn + Notebooks parts | `docs/CHECKLIST.md`, `docs/PROGRESS.md`, `docs/SUPERSET.md` |

**Not done / staged / open (honest)**
- Studio and Research shots and the films `studio.mp4`, `research.mp4`, `reader.mp4` were **not** re-shot with
  the model, and the three films were **not re-shot at all** (owner asked to stop polish): they still come
  from the earlier build. `studio/audio-needs-model.png` was removed (with a model the tile runs).
- R1 only partly: the No-AI answer still lists record sentences; a model answer was not shot.
- R3 (a real web run) is the owner's (b5): fixtures only.
- The test-build switch relaxes the memory margin to 0.5 GB and ignores the pressure level (the shared Mac
  starved the model; see D-081). Under these conditions a model call took 8 s to 11 min.
- Known product issue seen: a long model call holds the single writer, so other requests that need it wait
  (seen as stalled API calls during the 11-min audio run). Not fixed.
- Model quality: the 4B model's mind map has no sub-topics, the audio script states one wrong cause, the
  quiz is all numbers. Compare needed the rules' cross-check to find the changed view.
- `scripts/check_no_test_unlock.sh` (extended) passes on this branch's release binary (built by the test
  `sec23_t09`): "ok: target/release/cortex has no development unlock".
- D1/D2 (Reader) and every L-area finding: not this agent's.
- C polish skipped: suggested chat chips are bland ("notes", "test"); three sources share one title (dates
  now tell them apart).

**Checks (this branch, once):** `cargo fmt --check` clean; clippy `-D warnings` on cortex-demo, cortex-core,
cortex (with and without `test-unlock`/`dev-identity`) clean; `cargo test --no-fail-fast` on those crates:
78 test binaries, 1,262 passed, 0 failed after the answers fixture was regenerated for the new demo record
(`CORTEX_WRITE_ANSWERS_FIXTURE=1`; `app/src/canvas/answers/fixture/*`, one count in
`answers.reference.test.ts`: 2,439 → 2,404), 16 ignored. App: tsc, eslint, prettier clean; vitest 77 files,
676 tests passed.
