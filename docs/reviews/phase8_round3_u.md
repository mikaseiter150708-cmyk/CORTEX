# Phase 8 round 3 — agent U ("the frame around it")

Branch `p8/r3-ui`. Decisions D-092, D-093. Critic: `docs/reviews/phase8_round2_criticA.md` (round 1 numbers
from `docs/reviews/phase8_criticA.md`). No final shots or films: agent S takes them after the merge from one
build and one demo record. The checks below were throwaway shots and films from this branch's debug build on
invented records under `target/`, looked at and deleted.

| Critic item | What changed | Proof |
|---|---|---|
| X1 garbled sidebar text | Two boot scrambles overlapped (start film and canvas); the second took the first's noise for the true text and kept it. Every run now puts open texts back first; every text stands as written once its last character's time is over; `window.__cortexSettle()` counts running scrambles. `scripts/lib/settle.mjs` waits for 0 before every still (launcher/plugins/import, reader, canvas/collections/outline scripts). | `app/src/lib/bootScramble.test.ts` (the "lX+L2=" case); throwaway shot of Sources: "This list comes later." whole |
| X2 "VOICE & FILES" | The tools' exports stand under Notes & vaults, Reading & highlights, Tasks (D-093). | `hub.rs` test `tools_have_their_own_groups`, `app/src/hub/model.test.ts`; throwaway shot of Sources showed the three headings |
| C3 doubled phase headings, frames cut cards | Root cause: Undo of a fill left the frames Arrange had drawn; the next preview's frames lay over them (free spot ignored frames). Undo now removes those frames; the free spot counts frames. | 02 test 8 extended (`crates/cortex-core/tests/superset.rs`); throwaway shot of the fill preview: one heading per phase, no frame through a card |
| C3 unreadable text, C5 preview starts half-way down | A preview opens at its first phase at 80 % (whole when that fits); the shot script keeps the page's camera. | `app/src/board/model.test.ts` (`previewCamera`); throwaway shot: cards readable, preview at top left |
| C4 card counts disagree | Picker, footer and screen reader count cards, not frames; with a preview the footer adds "· 60 in the preview". | `model.test.ts` (`countLine`); throwaway shot: "Fill me · 0" and "0 cards · 60 in the preview" |
| P4 "Your AI laid out" with no AI | Unchanged and still right in code: the rules path says "Laid out by rules — no model ran". | 02 test 8; throwaway shot shows the line |
| C15 seal and version not visible | Under a block: "Not sealed yet · seals 2 s after you stop" while it changes, then "Sealed · entry #N · version 2 (was 1)" for 3 s (film-steppable CSS). The outline film now also changes a referenced block. | `app/src/outline/model.test.ts`; throwaway film frames showed both lines and "version 4 (was 3)" |
| G16 launcher `?` gives no answer | With a model: its cited answer. Without: "No AI model answers your questions yet, so there is no written answer. These passages from your record come closest:", or the reason it waits. | `builtin_tests.rs` `the_launchers_question_is_answered_by_the_model_with_its_source`, `launcher_tests.rs` t33; throwaway shot of the staged window shows the line |
| X11 "Open plugins" | "Open Plugins". | `launcher.rs` test `open_commands_name_the_page_in_capitals` |
| X7 launcher over another app | Staged composite, labelled STAGED in the picture: the launcher page over an invented window (`film launcher-over`, the shot over-another-window in launcher/, taken by agent S). Not the macOS global window. | throwaway shot looked at |
| P5 plugin count | SUPERSET and PROGRESS: one plugin ships (Weekly Digest); the pictures' four others are invented and do not ship. | `docs/SUPERSET.md` Plugin API, `docs/PROGRESS.md` |
| X9 Touch-ID press never on screen | The plugins film presses "Allow and switch on…"; a stand-in sheet labelled "STAGED · DEBUG DEMO" stands 2 s; the yes is signed with the debug test key; the plugin then runs. Staged, not macOS Touch ID. | throwaway film frames looked at |
| X10 import film cuts to "Welcome, Demo" | The demo pages open as a reopened window (no start film); the film types its search instead of reloading. | throwaway film frames: no cut |
| D1 highlight hint on Daily Review | Each page clears the other's last line. | `app/src/reader/notice.test.tsx` |
| D2 note field small | Body type size and line height. | `app/src/reader/reader.test.ts` |
| G11 "not built" vs "Search the web" | The row is the real switch (state, the chosen service) with its toggle; Research reads the same setting. | `app/src/settings/leave.test.ts`; throwaway shot of What can leave this Mac |
| G13 dead doc links | `scripts/check_doc_links.py` checks every file named in README and docs/ (reviews left out: they record what a critic saw); four dead names fixed. | `python3 scripts/check_doc_links.py` → ok |
| G1 privacy in docs | Already clean on main (commit before this round). `scripts/check_docs_private.sh` checks docs/ for a real home path, a user-name path or a worktree name (real strings in a denylist outside the repo). | the script → ok; a search for the real name and the folder name in docs/ finds nothing |
| G15 model call holds the writer | D-092: the person's model calls run on a reader; the call's rows are written after; stage, time and Cancel in the window; a cancelled call saves nothing. | `builtin_tests.rs` `a_slow_model_call_leaves_the_writer_free_and_can_be_cancelled` (a write lands in < 500 ms during a 4-s scripted call; Cancel ends it, no usage row); `app/src/modelruns/model.test.ts` |

**Not done / staged (honest)**
- Studio's report and the Canvas fill preview still call the model inside their write transaction (D-092).
- X7 and X9 are staged composites in a headless browser, labelled as such; the real global window and the
  real Touch-ID sheet are not filmed.
- The progress line was checked by test, not in a picture (no model ran in the throwaway checks).
- X1: the throwaway pages opened as reopened windows, so no boot scramble ran in them; the fix is proven by
  the unit test and `settle()`.
- Seen, not mine: the Brain's result list still shows `[[Atlas]]` link marks in some entries.

**Checks** (this branch, debug, load average 11–28 on the shared Mac): fmt clean; clippy `-D warnings --all-features --all-targets` on cortex-core and cortex clean; cortex-core + cortex + cortex-llm tests: 81 binaries, 1,273 passed, 4 failed under load (t22_01 and three hooks_api timing tests), all 4 green when re-run alone, 16 ignored; app tsc, eslint, prettier clean, vitest 86 files / 736 passed (one first run under load had 1 failure, not reproduced); forbidden.sh, check_no_test_unlock.sh, check_doc_links.py, check_docs_private.sh ok. Log: `docs/logs/phase8/spec02_t08_t16-18_t31-39_and_g15_round3_u.log`.
