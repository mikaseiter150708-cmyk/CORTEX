# Phase 7, agent S — one record, every phase-7 proof

Branch `p7/shots` (from main b833dfc, A and B merged). Decision D-106. Every picture comes from ONE invented
record in a neutral folder (`scripts/p7_one_record.sh`: the demo corpus, the phase-8 seeds, the living
states of phase 6), the debug build of this branch with `test-unlock` + `dev-identity`, headless Chrome
with an invented profile started and ended by PID. Stills 1440 × 900 at device scale 2 (2880 px wide;
the extension popup 1477 px), each after `settle()`. A still of something a browser cannot reach for real
carries a yellow STAGED band that says what is staged.

## Phase-7 list line and acceptance step → proof

| Phase-7 line / acceptance step (spec 10) | Proof file | Honest state |
|---|---|---|
| "What can leave this Mac", all rows, one switched on with its last use | `docs/screenshots/phase7/leave-this-mac.png` (whole list in one tall still) | 17 rows; AI agents ON with "last 12 Dec 2026" and the same count as Today; Memory proxy, Research web search and one plugin ON in the demo; tests `p7_tests.rs` (01 T-03, T-04) |
| … all safety checks (Touch-ID lock, sign-in) | `settings/security.png`, `settings/permissions-touch-id-STAGED.png`, `docs/logs/phase7/dod_run.log` | Touch ID itself is macOS's own sheet: the picture shows the page's "This needs your Touch ID in the CORTEX app." (STAGED) |
| Backup / Export / Restore | `settings/backup-and-export.png` | built in p7 (D-070), tests `preserve_backup.rs` |
| Preservation Package, base level (17 C1, C4) | `docs/logs/phase7/spec17_tests_9-11.log` (agent B) | unchanged here |
| Onboarding with the birth animation | `docs/videos/phase7/first-run.mp4`, `docs/screenshots/phase7/first-run/` (sign-in, recovery key, sources, AI mode, start, birth at 1.5/4/7/11 s, grown), `docs/logs/phase7/first_run_growing_brain.log` | real time (a frame every ~100 ms), not frame-exact; fresh invented home |
| Bring-in hub complete | `hub-drop-locate.png` | a vault dropped on the window (the shell's `cortex:drop` event sent by the script) waits as FOUND; the invented home's Codex folder moved away shows MISSING with "Locate…". "Forget them" for a whole source is not built (A) |
| Menu-bar app (08 §5.35) | `menu-bar-STAGED.png` | STAGED: the rows of `live.rs MENU` (the native menu is built from them, test `the_menu_has_the_rows_of_08_5_35`) drawn in the page; no native picture (it would bring a window to the front). The filled/hollow dot in the icon is not built (A) |
| Chrome extension | `extension/popup-not-paired.png`, `app-pairing-code.png`, `popup-paired.png`, `popup-saved.png`, `reader-saved-page.png`, `leave-row-extension.png`; `docs/logs/phase7/spec04_15-30_chrome_extension.log` (A) | the popup page is opened as a tab (headless Chrome has no toolbar) and its active-tab query names the invented page; pairing, saving and the texts are the extension's own. Selector packs not checked against the real chat sites (no network) |
| Settings complete (08 §5.31) | `docs/screenshots/phase7/settings/*.png` (23 parts + the Touch-ID still) | AI providers & keys, Privacy, Sync open and say "not in this version"; Shortcuts is a list |
| `.dmg` (spec: universal), macOS 13+ | `docs/logs/phase7/dmg_contents.log` (mounted read-only with `-nobrowse`, no Finder window), `dod_run.log` step 1 | Owner's decision the same evening (D-106): Apple silicon only. `CORTEX_0.1.0_aarch64.dmg`, 39 MB, every binary arm64 only (checked by `bundle.sh`, `release.sh`, `dod_run.mjs`), macOS 13.0, ad hoc signed, `scripts/check_no_test_unlock.sh` passes on its `cortex`; built from this branch after every fix. The universal .dmg built earlier in the round was deleted. The .dmg is not committed (path in the report) |
| Signing/notarisation prepared, updater | `docs/logs/phase7/spec07_release_dry_run.log`, `spec07_updater_test.log` (B), `updater-line-STAGED.png` | the update line is STAGED: the version comes from a local fake server (127.0.0.1) and is handed to the page as the app hands it; the real check/download/signature test is `cargo test -p cortex-app updates`. The restart before an install now copies the database (below) |
| README (EN + DE), install guide | `README.md`, `README.de.md`, `docs/INSTALL.md` (B) | unchanged here |
| Demo film 9:16 and 16:9 in recording mode | `docs/videos/phase7/demo-9x16.mp4`, `demo-16x9.mp4` | frame-exact (`scripts/demo.mjs film --aspect …`), 60 fps, 1,440 frames for 24 s; the real app on the demo record inside the frame of `scripts/film/composer.mjs`, words of `demo/film.yaml`. Not built: the real-time take over ScreenCaptureKit, `cortex demo film` as a CLI command; no music (later, phase 12) |
| Acceptance: fresh Mac → installation | `dod_run.log` steps 1–3 | an invented Applications folder and home on this Mac; no Intel half any more (D-106); a script's write on a second record waits for approval and says so; the helper (arm64, Metal) answers; a foreign Mac is the owner's |
| → Set Up → Record Live → brain grows (< 5 min) | `dod_run.log` steps 4–6, `first_run_growing_brain.log` | first growth 110.7 s (load 9–14, other work on this Mac) after the first start of the installed app (limit 300 s; the count includes step 3, a script's write that waits 30 s for approval and the helper's model answer). The first run in the app's window on a fresh home: growing brain 36.4 s after the start |
| → question with correct sources | `dod_run.log` step 7 | No AI mode: "Closest passages in your record: [1] [2] [3]", the first is the person's own words (fixed here, before: "I couldn't find this") |
| → Claude Code follows the lesson | `dod_run.log` step 8 | the release hook client gets the lesson; real Claude Code following it on camera: the owner |
| → proof valid on another computer | `dod_run.log` step 9 | WAITS: a new record's day block seals at 00:00. The record is kept in `/tmp/cortex-dod`; `node scripts/dod_run.mjs proof` after midnight (main session). A foreign computer: the owner |
| → all views without console errors | `dod_run.log` step 10 | 40 pages and views, 0 console errors |
| → demo film | see above | |

## Small fixes (each with a test)

| Found by | What changed | Test |
|---|---|---|
| B (07 §8.7) | `POST /api/service/restart[?after_update=1]`, socket only: `backups/pre-update-<version>.db` (three kept), the daemon ends with 75 so launchd starts it again; the app's Restart asks for it and installs nothing without the copy | `p7_tests::a_restart_before_an_update_copies_the_database_and_keeps_three`, `updates::tests::the_service_copies_its_database_before_an_install` |
| B | a `cortex` call held by the running service says `APPROVAL_PENDING` ("CORTEX is waiting for you to allow this program…", exit 5) or `TIMEOUT`, never "not running"; `/api/status` counts waiting approvals | `p7_tests::a_call_held_for_approval_says_so_and_not_that_the_service_is_down`; seen in `dod_run.log` step 3 |
| B | Ask without AI: a record that holds part of the question and whose conversation holds the rest is a strong source (no "I couldn't find this" over the right first source) | `recall.rs::a_no_ai_answer_does_not_disown_its_right_first_source`; seen in `dod_run.log` step 7 |
| S (pictures) | an agent's "last read" includes hook and REST reads (Settings said "never" beside "24 entries read") | `p7_tests::the_permissions_matrix_reads_and_writes` |
| S | the Chrome extension's row says when it last handed a page or chat over ("on · never used" beside a saved page) | `p7_tests::the_extension_pairs_saves_a_page_and_sends_chat_turns` |
| S | the row switch in "What can leave this Mac" no longer repeats the way's name | `MoreParts.test.tsx` |
| S | Memory proxy's Off \| On showed neither half as chosen (aria-pressed had no style) | `scripts/css_rules_test.mjs` |
| S | the weekly-digest example plugin cut an address in a Research answer ("https://shellkernel.exam") | `plugins.rs::t38_weekly_digest` |
| S | `#startfilm=off` switched the UI clock to film mode: the boot scramble froze, the sidebar stayed blank after the onboarding | `uiClock.test.ts` |
| S | the extension popup showed "Allow on this site" everywhere (`display: block` beat `hidden`) | `scripts/ext_capture_test.mjs` |
| S | `pack_extension.sh` copied nothing into an absolute folder: the first .dmg of the round carried an empty extension folder | the script now checks the files Chrome needs; `dmg_contents.log` |

## Not done / the owner's

- The proof step of the acceptance run (after 00:00, kept folder `/tmp/cortex-dod`).
- Real Claude Code following a lesson on camera; the proof on a foreign computer; a real Touch ID sheet,
  a real menu-bar menu and a real update from a signed server (all need the owner's Mac, identity or keys).
- Known demo-data oddities left as they are: Budgets shows invented metered accounts beside "No AI"; the
  Council's VERIFY column repeats its checks per round; the Reader lists the extension's page twice when
  the extension script runs twice on one record (it ran once for the final pictures).

## Checks on this branch

`cargo fmt --check` clean; clippy `-D warnings --all-targets --all-features` on cortex-core, cortex,
cortex-app clean (one lint fixed in 153d9dd); `cargo test -p cortex-core -p cortex
-p cortex-app --no-fail-fast`: 1,343 passed, 6 failed, 16 ignored — the 6 are the built-in model's tests
(`builtin_tests::*`: "helper_gone", timing) run while a release build and other agents' work held the Mac at
load 10–30; re-run alone (load ~20): 14 passed, 2 failed (`t22_10_window_stays_fluid` and
`a_slow_model_call_leaves_the_writer_free_and_can_be_cancelled`, both timing tests; the main session's
run of b833dfc had them green). None of this round's fixes touches the helper. App: `tsc`, `eslint`, `prettier` clean, `vitest` 94 files / 787
tests passed. `scripts/forbidden.sh` ok; `scripts/check_no_test_unlock.sh` passes on the .dmg's `cortex`
(and `--expect-present` sees the unlock in the debug build); `scripts/check_doc_links.py`,
`scripts/check_docs_private.sh` ok. Test lines of the fixes: `docs/logs/phase7/agent_s_fixes_tests.log`.
