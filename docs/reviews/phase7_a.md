# Phase 7, agent A — "the app a buyer meets"

Branch `p7/app`. Decisions D-100 (ways out, Settings, menu bar, extension, hub) and D-101 (Research and
wording). No final pictures or films here: agent S retakes the proofs from merged main.

| Critic item / brief point | What changed | Proof file |
|---|---|---|
| 1 "What can leave this Mac" complete and true (critic 6A: "AI agents · off" beside "23 read by your AIs"; IMAP missing) | The service computes the list (`GET /api/outbound`); the page only shows it. 17 rows plus one per plugin with domains: AI provider, AI agents, Memory proxy, Research web search, Public time stamps, Mail over IMAP, Fetching pages you save, AI agents saving a page, Studio voice, Carry over copy, Check for updates (`updates.check`, agent B's updater), Model download, Chrome extension (local link), Backup target, Bitcoin explorer (proof checker), Sync folder. States on / off / each time you click / not in this version; what goes, to whom, last use. The agents' row is on when an agent is allowed or read in the last 24 h and names the same number as Today; Today counts only AI reads (not the person's own searches) | `crates/cortex/src/p7_tests.rs` (`outbound_rows_follow_the_registry_and_the_switches`, `every_network_caller_in_the_code_has_a_row`), `app/src/settings/MoreParts.test.tsx`, `app/src/settings/leave.test.ts`, log `docs/logs/phase7/spec01_T03_T04_outbound_settings.log` |
| Test: page rows vs registry `outbound` keys | Every `outbound` key is the switch of exactly one row; no row names an unknown key; a fresh record shows nothing on (01 T-04); every file that opens a connection maps to a row (01 T-03) | same |
| 2 Settings complete (08 §5.31) | Every part opens. New: General, Ledger & Timestamps, Sources (+ extension pairing), AI agents, Permissions, Budgets & costs, Vault folder, Encryption, Backup & export, Shortcuts. AI providers & keys, Privacy, Sync say in words that they are not in this version. New registry keys `app.menubar_icon`, `app.start_at_login`, `watch_downloads`, `vault.path`, `ram.show_external_models`, `council.max_cost_usd` | `p7_tests.rs` (`every_setting_survives_a_restart`, `the_permissions_matrix_reads_and_writes`, `start_at_login_writes_and_removes_the_launch_agent`), `app/src/settings/SettingsPage.test.tsx`, `MoreParts.test.tsx` |
| Every switch saved through `/api/settings`, survives a restart | Test sets every registry key (except `log.include_content`, held in memory for one hour by design) and the view settings, restarts the service on the same record, reads them back | `every_setting_survives_a_restart` in the log above |
| 3 Onboarding with the birth animation | The brain grows during the first import: the canvas reads the record again as entries arrive and the birth plays once there are points (not over an empty layout any more). A new record looks for sources at once (it showed "No sources found" before: nothing had been scanned) | `app/src/onboarding/model.test.ts`, `OnboardingScreen.test.tsx`, `docs/logs/phase7/first_run_growing_brain.log` |
| 3 First run under 5 minutes | `scripts/first_run.mjs`: fresh invented home → sign-in created → recovery key → onboarding (2 sources found, Bring it in, No AI, Start) → first points 10.5 s, PASS at 28.6 s, load 6.7–8.7. The small fixture import ends inside one reading, so the log says "born whole"; the counts include the anatomy's nodes | `docs/logs/phase7/first_run_growing_brain.log` |
| 3 Bring-in hub complete | A file or folder dropped on the window goes to the hub (shell `DragDrop` → `cortex:drop`); "Locate…" for a source whose place is gone. Not built: "Forget them" for a whole source (Forget works per entry) | `app/src/hub/drop.test.tsx`, `app/src-tauri/src/shell.rs` test `a_drop_hands_the_paths_to_the_page_as_json` |
| 3 Menu-bar menu of 08 §5.35 | Record Live (check mark, ⌥⌘R), status line, Quick Capture ⌥⌘K, Request an Export ▸ ChatGPT/Claude/Gemini, Open, Lock, Quit CORTEX and Stop Recording; the menu-bar switch of General hides the item. Not done: the filled/hollow dot in the icon | `app/src-tauri/src/live.rs` test `the_menu_status_line_names_the_running_work`; not seen in a real menu (no picture of a native menu in this round) |
| 4 Chrome extension | `extension/`: Manifest V3, host permission only `http://127.0.0.1/*`, pairing code → own token, Save this page, chat capture on claude.ai (chatgpt.com, gemini.google.com after "Allow on this site") by versioned selector packs. `scripts/pack_extension.sh` makes folder + zip | `docs/logs/phase7/spec04_15-30_chrome_extension.log` (headless Chrome 158, invented profile, pairs, saves one page into an invented record, 3 network requests all to 127.0.0.1, PIDs ended), `spec04_15-30_extension_capture_unit.log`, `p7_tests.rs` `the_extension_pairs_saves_a_page_and_sends_chat_turns` |
| 5 Research: saved notes as "your record" with raw ids (H2) | A note saved from a Research run is not an own passage; the saved note numbers its citations ([1], [W2]), no id | `crates/cortex-core/tests/research.rs` `a_saved_research_note_is_not_quoted_back_and_shows_no_raw_id`, log `docs/logs/phase7/d094_research_fixes.log` |
| 5 The record's own Tauri decision marked as contradicting itself; supporting sentences marked (H3) | The decision's "not Electron" is not a negation of the decision; negation counts only in the clause about the decision; naming the chosen option or the rejection's own reason agrees | `research.rs` `supporting_sentences_are_not_marked_as_contradicting` (the critic's three sentences as negatives, three real contradictions as positives) |
| 5 "Electron for the desktop app is a — for us" (H4) | The dead end keeps "Electron for the desktop app", reason "the laptops in the field are old" | `directions::signals` test `a_dead_end_named_with_is_a_keeps_what_was_tried_whole` |
| 6 Agent Ops "LATENCY 0.0 S" | No measured wait shows "—", short waits in ms; same-instant replies are not waits | `app/src/agents/model.test.ts`, `crates/cortex-core/tests/p6b_swarm.rs` |
| 6 Council demo: one answer to three sub-questions | Each member answers each sub-question with its own answer | `crates/cortex-core/tests/p6b_council.rs` `demo_seed_fills_the_views` |
| 6 One quote with two dates in Looking back | A text is quoted once on the page | `crates/cortex-core/tests/alive_b.rs` `looking_back_quotes_a_repeated_line_once_with_one_date` |

## For agent B and the merge

- Row name of the updater: **"Check for updates"** (id `updates`, switch `updates.check`). The T-03 scan maps
  `app/src-tauri/src/updater.rs` and `app/src-tauri/src/main.rs` to it; a `tauri_plugin_updater` use in
  another file turns `every_network_caller_in_the_code_has_a_row` red until the file is added there.
- `scripts/pack_extension.sh <bundle-out>` puts `CORTEX-Chrome-extension/` and its zip into the bundle
  output; `scripts/bundle.sh` (agent B's) does not call it yet.

## Checks on this branch

`cargo fmt --check` clean; clippy `-D warnings --all-targets --all-features` on cortex-core, cortex and
cortex-app clean; `cargo test -p cortex-core -p cortex -p cortex-app --no-fail-fast`: 1,325 passed,
15 failed in the first run — 14 because `target/debug/cortex-llm` was not built in this worktree yet,
1 (`every_guarded_template_is_a_route`) because its route list did not read `p7_api.rs` (fixed); after
building `cortex-llm` both binaries were run again: 20 + 4 passed, 0 failed. App: `tsc`, `eslint`,
`prettier` clean, `vitest` 92 files, 782 tests passed. `forbidden.sh` clean.
`check_no_test_unlock.sh` passed on this branch's release binary (built by a test during the run, then
deleted for disk).
