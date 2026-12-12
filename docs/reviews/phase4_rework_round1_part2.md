# Phase 4 rework, round 1 — part 2 (branch `p4/rework2`)

Answer to critic A's verdict (`phase4_criticA.md`, 6/10) for the areas of this branch: the built-in
AI, the tutorial, carry over and the four AI animations. The other areas (Your AI column, Recall Log,
Memory Inspector, Set-Up) are on `p4/rework`. One line per defect: defect → what changed → proof.
"Staged" marks a shot whose state this machine cannot reach without the network or Touch ID; its
page is the real one, the service's answer for one route is a recorded payload with that state
(`scripts/p4_rework_shots.mjs --mock`, payloads in `scripts/fixtures/p4_staged/`). Everything else is
the real service.

Shots: the debug service (`--features dev-identity`) on an invented record in the worktree's
`.dev-home` (demo corpus of 50,000 entries plus the importers' fixtures in an invented home),
port 7811, the page from the Vite dev server on port 5191 in headless Chrome
(`scripts/p4_rework_shots.mjs`, films with `scripts/demo.mjs`): no window came to the front, no saved
view setting of the person changed, no network.

## Built-in AI (spec 22)

| Defect | What changed | Proof |
|---|---|---|
| The service's Ask calls `ask::ask(…, None)`: Ask never runs on the model the eval measured | `POST /api/ask` (window) and a notebook's chat run on the built-in model under the gates of a memory job of task `ask` — engine, chosen model, Ask's measured quality (§6), memory (§5), battery and CPU (05 §2.4) — through `llm::call` and the account of the built-in AI, with `recall::ask::call_shape` (the eval's shape). A model that waits gives its sentence in `refused`; Ask on the No-AI method asks no model (`builtin_api::with_ask_model`, `recall_api::ask_with`, `notebooks_api::chat_with`). Choosing a model also makes its account | `crates/cortex/src/builtin_tests.rs` `the_persons_ask_runs_on_the_builtin_model_under_the_job_gates` (busy → waits with the reason; calm → generative, cited, usage on the builtin account; quality no_ai → no model) |
| `notebooks/chat.rs` builds its own Ask call, no built-in adaptation | `recall::ask::call_shape_for("the notebook's material", …)`: same schema cap (400 characters in the grammar), the one-or-two-sentence rule, same limits | `crates/cortex-core/tests/notebooks.rs` `chat_on_the_builtin_model_gets_the_asks_builtin_shape` |
| `t22_12_no_texts_in_logs_of_the_service` fails ~2 of 5 runs ("the start is logged") | Cause: tracing keeps a callsite's interest process-wide; a parallel test (`t22_04` starts a helper too) registering the `builtin.start` callsite while this test's scoped subscriber was being registered left it cached as "never". The check now runs alone in a child process of the test binary | 10 of 10 runs green (`cargo test -p cortex-core --test builtin`, run 10× in a row, 2026-12-06) |
| RAM: eval peaks 379–392 MB beyond the model file against §5's 350 MB; ramcheck 330 MB | Measured why (sampled `footprint` categories every second): not the eval's flags (batch 256/128/64 the same; `--no-pressure-exit` allocates nothing); ramcheck ran only the benchmark (short prompt, no grammar). The spike was llama.cpp's grammar decoding all ~250,000 vocabulary pieces per token. The helper now asks the grammar only about the chain's choice (top 256, then the whole vocabulary only as a fallback; `cortex-llm/shim/cx_shim.cpp` `cx_pick`) → peaks 375–392 → 360–365 MB, JSON valid in every case. **Not fixed:** the remaining spike is the grammar's own state for long schemas (+34–36 MB for 10–40 s over a steady 322–330 MB): **361 MB peak** in the tasks the product runs on the model | `docs/BUILTIN_AI.md` "The helper's peak in real steps" (table of six runs, categories); raw series below |
| No screenshot of any built-in AI surface | Onboarding (Built-in AI preselected, "Recommended" under it — it was cut off inside the segment before —, the one-line promise, Download now / Later); Settings → Models with the chosen model, its size, licence, version, speed line and the quality line per task; Change model list; the download in progress and paused (staged); the status line "Built-in AI · organising 42 / 310" (staged); Settings → About → Licences (llama.cpp MIT, Qwen3.5 4B Apache-2.0) | `docs/screenshots/phase4-builtin/onboarding-builtin.png`, `settings-models.png`, `settings-change-model.png`, `download-running-staged.png`, `download-paused-staged.png`, `status-line-organising-staged.png`, `settings-about-licences.png`, `onboarding-intel.png`, `settings-models-intel.png` |
| Download job "in Activity" | There is no Activity page in the app yet (08 §5.37); the download shows as the job line in the status line ("Downloading the built-in AI · 1.1 GB of 2.7 GB · 18 MB/s · 88 s left") and on Settings → Models with Pause. Said plainly, not faked | `download-running-staged.png` |
| "Model chosen" under `memory.mode = local` | Switching `memory.mode` is a way out and needs Touch ID in the signed app (D-069); this machine cannot give it. Settings → Models shows the chosen model (`memory.builtin.model`) and its quality lines from the real service; the mode stays `no_ai` in the demo home | `settings-models.png` |

Raw RAM series (scratch files of this round, summarised in `docs/BUILTIN_AI.md`): before the helper
change 375 MB in classify-, notes- and ask-only runs alike, 383 MB mixed, 499 MB with the eval's
defaults (`f16` cache, steps 512); after it 322–329 MB between requests, 358–365 MB at the start of
facts, lessons and notes requests.

## Tutorial (08 §5.17, test 46)

| Defect | What changed | Proof |
|---|---|---|
| Only the start state shown; no step result, no Undo, no done squares | Every step run in the real app on the demo record, each with its result and its Undo | `docs/screenshots/phase4/tutorial-step1.png` … `tutorial-step6.png`, `tutorial-step{1,2,4,5}-undo.png`, `tutorial-done.png` |
| Step 2 vs "Numbers LATER" | Numbers (the table builder) is built; the sidebar's tooltip called it "arrives in a later phase" (fallback text). Fixed. Step 2 itself failed in the app: the window read `across`/`down`, the service answers `columns`/`rows` ("Your AI could not answer"). Fixed, and the sentence now opens the table builder with month × project; Undo returns to the Brain | `tutorial-step2.png`, `tutorial-step2-undo.png`; `app/src/ai/correct.test.ts` (table answer) |
| Step 5 vs "Folders arrive in a later phase" | Folders exist (service, tools, the Brain's Folders form); only the sidebar's list of them is not built. The sidebar now says "Your folders show in the Brain as Folders (7). This list comes later." and leads there | `tutorial-step5.png`, `tutorial-step5-undo.png`, any shot's sidebar |
| Step 4 | Was a proposal in the Inbox, not a correction, and replaced the whole entry with "400". Now Talk to it corrects the person's own words at once as a human amend (07 §2.8.4: "dort ist der Mensch selbst der Auslöser … sofort angewendet"; 06 §2), the wrong words are replaced where they stand, the inspector shows the new version, Undo brings the old words back as hers; agents still only propose. A second tutorial run corrects the current version | `tutorial-step4.png` ("The first print run of the chapbook is 400 copies.", history), `tutorial-step4-undo.png`; `cortex-tools/tests/contract.rs` `talk_to_it_corrects_the_persons_own_words_at_once`; `app/src/ai/correct.test.ts` |
| Step 6 | **Not fixed — the feature is not there.** `refresh_stale_notes` asks for the yes (02 §2.2), then skips every note with `note_writer_not_available`: the note writer is not connected to the tool door. The app said "Every note is up to date." — now it says "1 note is out of date, but the note writer is not connected to Your AI yet. Nothing was changed." A free estimate (no tokens, no cost) is confirmed by the person's own sentence | `tutorial-step6.png` |
| Closing line "You've tried everything. Undo works on all of it." | Not shown: it appears when all six steps are done, and step 6 cannot be done (above). Steps 1–5 show filled squares | `tutorial-done.png` |
| Real record untouched (test 46) | Service test: tutorial on, steps 1–6 through the window's doors (search, `build_table`, Ask, `edit_entry`, `merge_folders`, `refresh_stale_notes`), Undo of each that has one, tutorial off — the person's ledger has the same length; the demo record's grew; a second round corrects the current version | `crates/cortex/src/setup_api.rs` `t08_46_tutorial_steps_change_only_the_demo_record` |
| Canvas not re-centred beside the panel | The step panel counts as the lens for the framing (`data-canvas-inset="left"`); the picture is centred in the canvas between panel and Your AI | `tutorial.png` |
| "Start the tutorial" at x≈2,120 | In the content column under the steps | `learn.png` |

## Carry over (spec 25)

| Defect | What changed | Proof |
|---|---|---|
| Context-menu frame broken ("00 entries", stray rectangle, particle wordmark, clipped button) | Those were the shot's frozen UI clock: the URL carried `startfilm=…`, and any hash with "film" in it puts the UI clock into film mode (standing still until stepped). The new shots run on the live clock | `docs/screenshots/phase4-carry/context-menu.png` |
| Menu covered the row it belongs to | The menu opens under its row (above it at the window's bottom edge) and is rendered in the body (inside the sliding sheet a transform moved it away) | `context-menu.png` (inspector), `context-menu-list.png` (list); `CarrySheet.test.tsx` "opens the context menu under its row" |
| "MEMORY" and "… · project instructions" in the choose list | Only threads an AI answered in are suggested (memory files, project instructions, rules, notes are the person's documents) | `choose-list.png`; `carry_t05_…` extended; `carry_t10_…` completion |
| Hint box touched the header line | Spacing under the header | `preview-sheet.png` |
| "Refresh first" offered for an MCP source | For an MCP source the `wrap_up_session` proposal stands *instead* ("Instead of a refresh: …"), no Refresh first; a non-MCP source has Refresh first with its estimate | `preview-sheet.png` (Claude Code), `preview-refresh-first.png`, `preview-refresh-estimate.png` (ChatGPT); `CarrySheet.test.tsx` |
| Not-processed marker sheet not shown | A live conversation of the invented home (last message a minute old) | `preview-sheet.png` ("not yet processed – the last part is quoted, not summarised") |
| Copy-on state and its confirmation not shown | Copy as Primary, then "Copied · hidden from clipboard managers" (staged: turning copy on needs Touch ID, and the browser has no shell for the concealed pasteboard) | `copy-explain.png`, `copy-on-staged.png`, `copy-copied-staged.png` |
| The setting in Settings | Did not exist in the window. Now: a row "Carry over: copy" in What can leave this Mac and the switch "Carry over: allow copy" under it (Touch ID to turn on) | `settings-carry-copy.png`; `app/src/settings/leave.test.ts` |
| Talk to it "carry this over to Claude" | Shown | `talk-carry.png` |
| Context menu in list and lifeline | List: shown. **Lifeline: not built** — there is no per-conversation lifeline in the app (Lifelines are per project); the menu sits on the inspector's conversation | `context-menu-list.png`, `context-menu.png` |

## The four animations (spec 09)

Films: `docs/videos/phase4/{aithink,aianswer,newlesson,undo}.mp4` at **60 fps**, film mode (virtual
clock, frame-exact), starting when the demo starts (no boot: `scripts/demo.mjs --skip-boot`), each
running until the brain is back to normal; `*-calm.mp4` and `*-off.mp4` the same in Calm and Off.

| Defect | What changed | Proof |
|---|---|---|
| Quote and counter over the labels | Labels step back (120 ms fade) from the quote's lines and its counter while they show, and from a new lesson's node (`canvas/keepOut.ts`) | `aithink.mp4` |
| Brain dimmed to near black | The reading's highlight applies at 55 % (the rest keeps about two thirds of its light) under the quote's α 0.35 darkening; the camera lean is at most a tenth of the height (it pushed the crown under the search field) | `aithink.mp4`; `timeline.test.ts` (lean) |
| No visible spark chain | The pulses run through the hits as a chain (from the best hit on to the nearest not yet reached), with a halo (bloom) and a faint trail of each hop | `aithink.mp4`; `fx.test.ts` (chain order) |
| Answer lines during the quote | Lines start when the quote has gone (scramble 420 ms + 2 s + fade 400 ms), α 0.6, 260/900/400 ms | `aianswer.mp4` |
| Two rings; thin bolt; node under a label | No click shockwave (its grey ring was the second one); the bolt has a pink halo and a white core, side branches at 1.5 px; the node ignites larger with bloom and keeps labels away | `newlesson.mp4` |
| Banner without scramble | The new rule scrambles in over 300 ms (Calm 150 ms, Off none) | `newlesson.mp4` |
| Undo: forward change hidden behind the quote; "Undone." at once | The film's forward step is the window action alone (Anatomy → Clusters, last spring), so the forward morph is in plain sight; Undo resolves only when the backward morph has ended: "Undoing…" while it runs at 1.25×, then "Undone." | `undo.mp4` |
| Undo not a true mirror; blown-out white-pink blob | The blob was every entry outside the period popping in at the clusters the moment Undo started. Now the sequence plays back in its order: forward the period applies, then its entries fly to Clusters; backward they fly home first (curl −1, reversed stagger, 1.25×, 09 §8.4) and the period goes last, so the rest fades in at its own place. The flight is a spring simulation, not a recorded path, so it is a close, not a frame-exact mirror | `undo.mp4`, `undo-calm.mp4`, `undo-off.mp4` |
| No Calm / Off, no frame times | Calm and Off films; frame times below | `*-calm.mp4`, `*-off.mp4` |

Frame times (real time, headless Chrome on the M2 Pro, `scripts/demo.mjs <name> --json`, Full):
the Mac was busy (load average 20–24 from other agents' builds), so these are an upper bound, not
the acceptance measurement of 09 test 1 on the M1:

| Film | Frames | p50 | p95 | max | missed |
|---|---|---|---|---|---|
| aithink | 408 | 16.7 ms | 43.2 ms | 152.6 ms | 10.3 % |
| aianswer | 476 | 16.7 ms | 18.4 ms | 258.5 ms | 3.2 % |
| newlesson | 152 | 16.7 ms | 46.0 ms | 514.1 ms (the first frame of the flash) | 10.5 % |
| undo | 462 | 16.7 ms | 17.2 ms | 70.1 ms | 0.6 % |

## Not in this branch / open

- RAM: 361 MB peak in real steps (above); the grammar's shape is the next step.
- Tutorial step 6: the note writer behind `refresh_stale_notes`.
- Activity page (08 §5.37), per-conversation lifeline.
- Thinking and answering still overlap in the column: the answer text streams while the quote
  stands (the column is `p4/rework`'s area); the lines on the canvas wait for the quote.
- The answers' content (the "first mention" in `aianswer.mp4`) is `p4/rework`'s fix.

## Gate

Run 2026-12-06 on this branch while two other agents compiled (load average 15–25):

- `cargo fmt --all --check` ok; `cargo clippy --workspace --all-targets -- -D warnings` ok, and with
  `--features cortex/dev-identity,cortex-app/dev-identity` ok.
- `cargo test --workspace --features cortex/dev-identity,cortex-app/dev-identity --no-fail-fast`:
  1,236 passed, 6 failed, 12 ignored. The six, each green when run alone: four `hooks_api` wall-clock
  tests (the known D-056/D-067 load issue; 14 of 14 alone), `sec23_r09_exec_after_connect…` (a
  process race under load; green alone), `audit_script` (needs `node` on PATH; green with it).
- `cargo test -p cortex --bin cortex --features cortex/dev-identity -- setup_api mcp_host`: 9 of 9.
- `app/`: `npx tsc --noEmit` ok, `npx eslint .` ok, `npx vitest run`: 67 files, 598 tests green.
- `t22_12` 10 of 10 (above).
