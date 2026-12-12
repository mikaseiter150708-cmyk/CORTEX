# Phase 8 round 3, agent S — one record, every picture

Branch `p8/r3-shots`, from main 1a88051 (G and U merged). Critic: `docs/reviews/phase8_round2_criticA.md`
(item numbers from `docs/reviews/phase8_criticA.md`). No new decision was needed (D-094 unused).

**How the pictures were made.** One debug build of this branch (features `test-unlock`, `dev-identity`;
the last code commit is 219f8dc) and one invented record in a neutral folder, made by
`scripts/p8_one_record.sh` in this order: the demo corpus; the Studio/Research/Reader seed; the Learn
seed (160 carded entries); the Canvas/Collections/Outliner seed; the demo profile through
`/api/lock/create`; the notebook; the fifteen tools' invented exports; the invented plugins. Then, on
that one record and service: the built-in model switched on (`POST /api/builtin/test-local`, the main
checkout's model file only referenced) for the Notebooks outputs and film and the launcher's `?` (a
Research answer by the model was blocked by memory, see item 10); the model switched off again (`memory.mode = no_ai`) for everything that proves the
rules path. `settle()` (`scripts/lib/settle.mjs`) ran before every still. Stills are 2880 px wide
(1440 × 900 at device scale 2), the launcher's 1440 px (its 640-point window at 2.25), the Lab views'
1440 px. I looked at every still and at a frame sheet of every film.

One exception to "one state": after all pictures were taken I found the mind map label fault below and
fixed it in the page (cae18ba, app code only; the service build is unchanged). The pictures that show a
mind map were taken again with the fix: all `notebooks/` stills, all `studio/`, `research/` and `reader/`
stills and `studio.mp4`. `notebooks.mp4` is from before the fix (its mind map frames still show the label
over the dot); it was kept because it is the one film where the built-in model answers the chat, and the
model could not run again later (memory, see item 10).

Paths below are under `docs/screenshots/phase8/` unless they start with `docs/`.

## Critic (a) items → proof

| (a) item | Critic item | What the picture shows now | Proof file |
|---|---|---|---|
| 1 | G14, P7 shots from different builds | Every still and film retaken from one build and one record | all of `docs/screenshots/phase8/`, `docs/videos/phase8/` |
| 1 | re-film learn, launcher, canvas, collections, outline, studio, research, crt-boot, import | All 18 films new (the 16 before, plus `import.mp4` and `launcher-over.mp4`) | `docs/videos/phase8/*.mp4` |
| 2 | G2 Cards tile junk | Cloze suggestions with a content phrase as the answer ("conflict resolver", "40,000 changes", "four minutes"); no "What is Nothing?", no raw `{{c1::…}}` | `notebooks/card-suggestions.png` |
| 2 | L6 Learn proposals | Proposals are full source sentences with one blank and their quote; no 100 % duplicate | `learn/review-proposals.png`, `learn/decks.png` |
| 2 | S1 Studio quiz options | Options of the same kind (names for a name, phrases for a phrase), no "between"/"read" | `studio/quiz-graded.png` |
| 3 | X1 garbled sidebar | Every sidebar line whole ("This list comes later.") in every still | `import/sources-from-comparison-tools.png`, `plugins/what-can-leave-plugin-domains.png` |
| 3 | X2 "VOICE & FILES" | Tools under Notes & vaults, Exports | `import/sources-from-comparison-tools.png` |
| 4 | L2 forgetting map | Knowledge colours; the weak region labelled "CLAUDE CODE · FADING · 80 % RECALL"; "Knowledge" and "Machine" whole | `learn/brain-knowledge.png` |
| 5 | N8 evidence panel | The panel of Source 1 open beside the chat with the quoted words marked; a different picture from the chat | `notebooks/evidence.png` (vs `notebooks/chat-footnotes.png`) |
| 5 | G4 cross-tool search | One search ("offline mode"), answers from the Capacities, Logseq, Roam and Tana exports in the list, the chosen answer's panel naming its tool | `import/search-across-tools.png` |
| 5 | P3 graded quiz | Chosen radios stay visible; "Not quite. You chose: … The answer: …"; the empty one "Not answered" | `studio/quiz-graded.png`, `notebooks/quiz.png` |
| 6 | G3, N10 slides | Every slide's text inside its box; "(continued)" slides | `notebooks/slides.png` |
| 6 | N5, G6 Studio mind map | Topics are nouns ("sync server", "relays", "SQLite"); no label on another; no cut button | `studio/mindmap.png` |
| 6 | N11 raw id in Studio | No `rec_…` in the source panel | `studio/report.png` |
| 7 | G1 privacy in docs | `scripts/check_docs_private.sh` ok; no picture or film holds a real name, home path or worktree name (the record lies in a neutral folder) | `scripts/check_docs_private.sh` output in `docs/PROGRESS.md` |
| 8 | 13 test 18 | Measured, see below | `docs/logs/phase8/spec13_t18_lab_views_frame_times_s.log` |
| 8 | 15 test 25 | Measured: 60 fps on a quiet Mac; 47–49 fps while the owner's Blender rendered (see below) | `docs/logs/phase8/spec15_t25_learn_review_frame_times_s.log` |
| 8 | K3 test run of merged main | Recorded | `docs/PROGRESS.md` (round-3 section) |
| 9 | G5 100 % duplicates | No "100 %" proposal; six open proposals | `learn/review-proposals.png` |
| 10 | R1 the record's decision | The No-AI answer leads with "We decided on Tauri 2 for the desktop app because the bundle stays under 10 MB." (source 1) | `research/answer-dead-end.png` |
| 10 | one model answer | **Not taken for Research**: when it was due, the owner's Blender left 3.6 GB free and the built-in model needs 4.35 GB, so the memory gate kept it off (honest "Waiting for memory"). Model-written output is in the pictures elsewhere: the Notebooks mind map, quiz, Compare, "What is missing?" and audio script, the launcher's `?` answer, the chat in the Notebooks film | `notebooks/mindmap.png`, `notebooks/quiz.png`, `launcher/ask-answer-with-sources.png`, `docs/videos/phase8/notebooks.mp4`, `docs/videos/phase8/launcher-over.mp4` |
| 11 | C3–C5 fill preview | One heading per phase, no frame through a card, readable at 80 %, starts at the first phase; "0 cards · 60 in the preview"; "Laid out by rules — no model ran (no model chosen)"; the same words never twice | `canvas/fill-preview.png` |
| 11 | P4 "Your AI laid out" | Not in any picture or film; the rules line instead | `canvas/fill-preview.png`, `docs/videos/phase8/canvas.mp4` |
| 11 | C15 seal and version | "Not sealed yet · seals 2 s after you stop", then "Sealed · entry #… · version N (was N−1)"; the film shows both | `outline/seal-not-yet.png`, `outline/seal-version-change.png`, `docs/videos/phase8/outline.mp4` |
| 11 | X8 plugin colours | Left as it is (owner's colour choice) | — |
| 11 | P5 plugin count | Docs: one plugin ships; the four others are invented demo plugins | `docs/SUPERSET.md`, `plugins/settings-plugins.png` |
| 11 | D1 hint on Daily Review | The Reader's hint is gone on Daily Review | `reader/daily-review.png`, `docs/videos/phase8/reader.mp4` |
| 11 | D2 note field size | Margin note field in the body type size | `reader/margin-note.png` |
| 12 | G7 radios | Square token radios, not the system blue | `notebooks/quiz.png`, `studio/quiz-graded.png` |
| 12 | G8 Compare header | Title wraps, "Back to the chat" whole | `notebooks/compare.png` |
| 12 | G9 source titles | Distinct titles ("… (again, 11 May)") | every `notebooks/*.png` |
| 12 | G10 card counts | Browse "160 of 211 cards match this search"; the interval chart "211 cards in review · 211 in all decks" | `learn/browse.png`, `learn/stats-calm.png` |
| 12 | G11 "not built" vs "Search the web" | The row is a switch: "Research web search · on"; Research offers and runs the web part | `plugins/what-can-leave-plugin-domains.png`, `research/answer-dead-end.png` |
| 12 | G12 Studio audio tile | "Needs an AI model · Notebooks reads it"; Notebooks reads aloud with the Mac's voice | `studio/tiles.png`, `notebooks/audio-player.png` |
| 12 | G13 dead doc links | `scripts/check_doc_links.py` ok | `docs/PROGRESS.md` |
| 13 | G15 model call holds the writer | Code and test by U; not in a picture (no stage line shot) | `crates/cortex/src/builtin_tests.rs` |
| — | X7 launcher over another window | **Staged** composite, labelled STAGED in the picture and every frame | `launcher/over-another-window.png`, `docs/videos/phase8/launcher-over.mp4` |
| — | X9 "Allow and switch on…" | Pressed in the film; the Touch-ID sheet is a stand-in labelled **STAGED · DEBUG DEMO** | `docs/videos/phase8/plugins.mp4` |
| — | X10 import film | No cut to the start film | `docs/videos/phase8/import.mp4` |
| — | X11 "Open Plugins" | Capital P | `launcher/commands-with-plugins.png` |
| — | G16 launcher `?` | With the model: a written answer with its source (still, and the staged film). In `launcher.mp4` the model was held back by the memory gate, so the window says so: "No written answer this time: Waiting for memory (… free, … needed). These passages from your record come closest:" | `launcher/ask-answer-with-sources.png`, `docs/videos/phase8/launcher-over.mp4`, `docs/videos/phase8/launcher.mp4` |
| — | V6 window title | "cortex — Candidates" on the Lab views | `candidates/*.png` |
| — | V7, V8 CRT letter | Large letter, numbers that agree with the record | `crt-boot/crt-boot-full-4.0s.png` |

## Small app faults found in these pictures and fixed (each with a test)

| Fault seen | Fix | Test |
|---|---|---|
| Research did not quote the record's own decision in the big record: the recall returned only the decision's note line, which has no source entry (R1 regressed outside G's small test record) | The evidence entry of an active decision whose title the question names is always an own passage | `tests/research.rs` `the_decision_on_the_question_is_an_own_passage_even_when_the_recall_misses_it` |
| Canvas Fill laid out the same sentence five times (repeated demo dialogues) | Same type, title and words → one card | `canvas::fill` `the_same_words_are_one_card`; 02 test 8 green |
| Reader CONNECTED and Daily Review "Since then you thought" showed one sentence four times | Same words once | `reader` `connected_shows_the_same_words_once` |
| The launcher's `?` passages showed `‹person:P3›` instead of a name, and raw `^blk-…` addresses | The window's ask is for the person (destination UI); block addresses are not words | `launcher_tests.rs` `the_launchers_passages_keep_other_peoples_names`; `launcher.test.tsx` |
| Timeline said "(claimed)" where everything else says "(date not proven)" | Same words | `tests/notebooks.rs` t18-t23 timeline check |
| Model quiz options came with written letters, shown as "a) … c) … d) … c) …" | The written letter goes | `notebooks::model` `a_written_letter_in_front_of_an_option_goes` |
| The rules briefing listed requests ("Summarise what we decided today …") and the same decision twice | A decision line states one, is no request, stands once | `notebooks::studio` `decisions_are_statements_not_requests` |
| A notebook source title of three lines ran into its date line | The row grows with its title | seen in `notebooks/*.png` (CSS only) |
| The model's mind map laid a long label over its own dot ("Co●flict resolution strategy") | A label that does not fit beside its dot goes above or below it | `app/src/notebooks/model.test.ts` "a long label never lies over its own dot" (fails without the change) |

## Measurements

| Test | Result | Log |
|---|---|---|
| 15 test 25 (Learn review with the turn, 60 fps) | Quiet Mac (load 3–4): 60 fps, 1 dropped frame in 2,410. Under the owner's Blender (load 12–16): median 16.7 ms, mean 47–49 fps | `docs/logs/phase8/spec15_t25_learn_review_frame_times_s.log` |
| 13 test 18 (new views 60 fps) | **Not met under load** (owner's Blender, load 10–16): median 16.7 ms in every view, means 48–52 fps (Candidates, Spectrum small multiples, CRT start), 31–35 fps (Scoreboard, Spectrum), 28 fps (Hypothesis tree). The record's run has ~60,000 threads; 200,000 were not reached. A quiet-Mac and M1 measurement is open | `docs/logs/phase8/spec13_t18_lab_views_frame_times_s.log` |

## Not done, staged or still weak (honest)

- **Staged:** X7 (launcher over a window) and X9 (Touch-ID sheet) are composites in a headless browser,
  labelled as such. The macOS global window and the real Touch-ID sheet are not filmed.
- **Owner items (b)** untouched: side-by-sides, Anki export test 2 / real `anki21b`, a real web search
  provider (Research uses invented fixture pages, `.example` domains), real exports of the fifteen tools,
  LongMemEval, a voice key, colours (X8), the mind map look.
- **Still weak, seen in the pictures:**
  - Learn's "From my record" deck holds the same sentence on several cards: the Learn seed learns a
    repeated demo sentence once per entry it stands in, so the forgetting map has points
    (`learn/browse.png`). Learn's own duplicate rule (G5) would not offer these as proposals.
  - The forgetting map's weak region is a source (Claude Code), not a project.
  - Candidates keeps 1 of the run's pairs ("Both talk about replication and test."); the sentence is
    plain.
  - The Studio mind map runs below the first screen on a 900-px window (the page scrolls).
  - The Notebooks chat stills show the No-AI answer ("From your sources: You wrote … [1]"): the memory gate
    held the model back when they were retaken; the film `notebooks.mp4` shows the model's chat answer.
  - Studio's Cards result line says "0 sources"; the timeline's "(date not proven)" sits close to the text.
  - The launcher film's memory line prints raw byte counts ("4347002880 free, 4351550624 needed").
  - One record lived through all the pictures, so counters move between them: the Review badge reads 64
    in the earlier stills and 390 in the last Notebooks ones (the model's asks and the research runs
    added Inbox items); `notebooks/mindmap-full-motion.png` was taken with the model switched off again,
    so its Studio header says "No AI · rules" while the map itself is the model's.
- G15 (progress line of a slow model call) is proven by test, not by a picture.

## Checks (this branch)

- `cargo fmt --all -- --check` clean; clippy `-D warnings --all-features --all-targets` on cortex-core and
  cortex clean.
- `cargo test -p cortex-core -p cortex --all-features --no-fail-fast -- --skip sec23` (the sec23 tests build
  release apps): 77 suites, 1,230 passed, 3 failed, 12 ignored. Two failures were load timing
  (`hooks_api::session_start_gives_the_brief…`, `hooks_fail_open_quickly_without_a_service`): green when run
  alone. The third, `builtin_tests::a_slow_model_call_leaves_the_writer_free_and_can_be_cancelled`, failed
  three times in a row at 03:15–03:20 with "the model gave no usable answer" after about 40 s: the owner's
  two Blender windows held about 5.7 GB, the same memory shortage that kept the built-in model from the
  Research still. This branch does not touch that path (the main session's run of 1a88051 had it green);
  not proven green here.
- app: `tsc --noEmit`, `eslint --max-warnings 0`, `prettier --check .` clean; `vitest run` 87 files,
  739 of 739.
- `scripts/forbidden.sh` ok; `scripts/check_doc_links.py` ok; `scripts/check_docs_private.sh` ok;
  `scripts/check_no_test_unlock.sh`: no release binary built here (disk rule; same as G and U).
- Logs: `docs/logs/phase8/spec13_t18_lab_views_frame_times_s.log`,
  `docs/logs/phase8/spec15_t25_learn_review_frame_times_s.log`.
