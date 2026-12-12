# Phase 4 rework, round 3 — part 2: animations, carry over, built-in AI

Answer to critic A's round-2 verdict (`phase4_round2_criticA.md`, 7/10) for the four animations,
carry over and the built-in AI (screens, memory, test 5). One line per round-2 defect: defect → what
changed → what proves it. Your AI, tutorial, Set-Up and Recall Log are part 1
(`phase4_rework_round3.md`, branch `p4/round3`).

**One build.** `p4/round3` was merged into `main` first; this branch (`p4/round3b`) merged that `main`
(merge commit `4405963`) and every film and screenshot below was taken from the merged build: the debug
service (`--features dev-identity`) on an **invented record** in this worktree's `.dev-home` (the demo
corpus of 50,000 entries, plus the importers' fixtures from an invented home `.dev-home/home`: Claude
Code, Codex CLI, Gemini CLI, Antigravity, Windsurf), the page from Vite on port 5193 in headless Chrome
(`scripts/demo.mjs` for films, `scripts/p4_round3b_shots.mjs` for stills). No window came to the
front, no saved view setting changed (every page opens with its own `motion=`), no network. The only
model call of this round is the local built-in model in the eval tool (below). Shots marked
*staged* answer one GET route with a recorded payload (`--mock`): the download running / paused (a
download needs the network), the status line "organising" and the Intel Mac (`settings-models-intel.png`,
`onboarding-intel.png`: the offer of an Intel Mac, staged on this Apple-silicon Mac); everything else is
the real service. `onboarding-builtin.png` and `onboarding-intel.png` came out byte-identical to round
2's (a static page).

## The four animations (spec 09 §9.7, §9.8, §9.10, §9.14–§9.17)

Films: `docs/videos/phase4/{aithink,aianswer,newlesson,undo}.mp4` and their `-calm` / `-off`
versions, 60 fps, film mode (virtual clock, frame-exact), starting when the demo starts.

| Round-2 defect | What changed | Proof |
|---|---|---|
| AI thinks: the lean pushed the crown under the title bar | The lean never lifts the form's highest point (its bounds, projected) above the canvas head (the lowest edge of the Find field and counter) + 8 px; it still moves 18 % across and may move down | `aithink.mp4` 1–4 s; `timeline.test.ts` "never lifts the crown under the canvas head" |
| Labels "GEMINI CHATS 155" and the counter on the Find field's row | With the crown kept under the head, the labels stay under it too (they already keep clear of `[data-label-block]`, the Find field and the counter) | `aithink.mp4` 1–4 s |
| Hits as two or three dots at one branch tip; the chain a hop inside 30 px | Hits are drawn one per 5-px cell (hits on the same spot no longer make 30-px hops); the film asks about the replication test, whose 200 hits lie in 115 conversations on both sides of the brain, so the chain runs across the branches of Claude Code and Claude.ai. The crown holds no record particles in the Anatomy form (it is the conversations' and the structure's), so "spread over the cortex" is spread over the brain's both halves | `aithink.mp4` 1.5–3.5 s; `demos.ts` `THINK_QUERY` |
| Quote scramble ~1 s (spec 420 ms) | The quote resolves in 420 ms whatever its length (`scrambledIn(q, age, 0.42)`) | `aithink.mp4` 0.2–0.65 s; `fx.test.ts` "resolves the quote within 420 ms" |
| Searchlight a straight-sided column | A wedge from a point 15 % above the canvas that opens to the cluster's ellipse (at least a tenth of the canvas wide), soft edge from six nested wedges; no canvas blur filter (it cost frames) | `aithink.mp4` 0.4–3 s |
| AI answers: quote still up while the answer streams | A question typed in the Your AI column gets no big quote (it is already on screen in the column): the searchlight and sparks run, the answer streams at once, the lines start when the chips are there. An agent's read (Claude Code, the `aithink` film) keeps the quote | `aianswer.mp4`; `timeline.test.ts` "gets no big quote" |
| Four to five canvas-wide diagonals at once | At most three lines, 0.8 s apart, so never more than two on screen; each bows towards the canvas middle and is seen at the chip and at its point, faint through the middle once drawn; no faint "read" lines to a quote that is not there | `aianswer.mp4` 1.5–5 s; `timeline.test.ts` "never more than two at once" |
| The film animates the wrong answer | The answer is the merged build's ("First mention: 2 March 2026, in your own words") | `aianswer.mp4` |
| New lesson: a 514 ms first frame | No canvas shadows (`shadowBlur`, whose first use compiled a program mid-flash): halos are wide faint strokes and discs; the 2D programs are pre-warmed on a 64-px canvas once the page is idle | `newlesson.mp4`; frame times below |
| Banner scramble not visible | The rule's scramble (300 ms) runs on the engine clock, so the film records it frame by frame | `newlesson.mp4` 0.4–0.7 s |
| Undo: backward not the forward played back | Forward is now two steps in plain sight: the form morphs, then the period applies in the new form. Undo plays them back: the period goes (the rest pops back in at its place), then the morph runs backwards at 1.25×. The film shows "last spring as a wheel" (Anatomy → Wheel): the record of this round has a space (for the `hidden` shot below), and Clusters and Spheres group by space as soon as there is one — a single ball; the wheel shows the period as its ring narrowing | `undo.mp4` (the morph, then the ring narrowing; after Undo "Undoing…" while the ring widens again and the morph runs back, then "Undone."); `window.ts` `showInWindow`, `restore` |
| "Undone." for 0.2 s, before the motion ended | The undo's limits run on the engine clock (a real-time limit ran out in film mode while the brain was still re-forming); the undo resolves after the morph back and the period's pop-in; "Undone." stays 2 s of engine time | `undo.mp4` (Undoing… during the motion, Undone. after it, 2 s) |
| Calm hard to tell from Full; scrambling lens text in Calm | Calm has no scrambling text anywhere (`Scramble` swaps the text, the lesson banner has no scramble); the quote fades; no sparks, no lean, no camera curl, 900 ms morphs | `*-calm.mp4` |
| Burnt-out branch tips; empty half second | **Not fixed.** The white "Λ" branch tips and the nearly empty canvas at 0.1–0.8 s are the start of every morph out of the Anatomy form (the phase-2 morph signature: the plain `cortex demo morph` shows them too, in Full and Calm, in Clusters, Spheres and Wheel). Ruled out by experiment: the streak length (streak light ÷ stretch^0.8 changed nothing), the outline pass, the structure and mind layers (both forced to 0). The cause is in the morph's launch of the nerve-branch records and was not found in this round | `undo.mp4` 0.3–0.8 s |

Frame times (real time, headless Chrome, M2 Pro, `scripts/demo.mjs <name> --json`, Full):
the Mac was not quiet — other agents compiled throughout the afternoon; the load average (1 min) is
given per run, it never fell below 9 (round 2's numbers were taken at 20–24):

| Film | Load | Frames | p50 | p95 | max | missed | Round 2 (p95 / max / missed) |
|---|---|---|---|---|---|---|---|
| aithink | 10.9 | 434 | 16.7 ms | **17.4 ms** | 31.8 ms | 0.2 % | 43.2 / 152.6 ms / 10.3 % |
| aianswer | 9.5 / 10.9 / 9.7 | 486 / 476 / 480 | 16.7 ms | **17.5 / 18.6 / 18.4 ms** | 272 / 63 / 86 ms | 0.8 / 4.0 / 2.9 % | 18.4 / 258.5 ms / 3.2 % |
| newlesson | 9.4 / 10.2 / 10.3 | 156 / 159 / 154 | 16.7 ms | 45.4 / 45.9 / 44.3 ms | **56.8 / 56.1 / 49.3 ms** | 10.3 / 10.1 / 10.4 % | 46.0 / 514.1 ms / 10.5 % |
| undo | 9.1 | 451 | 16.7 ms | **18.1 ms** | 53.5 ms | 4.0 % | 17.2 / 70.1 ms / 0.6 % |

So: the 514 ms frame of the lesson flash is gone (max 49–57 ms) and the thinking film meets p95 ≤ 16.7 ms
within a frame's rounding (17.4 ms); answer and undo sit at 18 ms. **Not met:** the new-lesson film
keeps about one frame in ten at ~45 ms. It is not the flash itself — Calm (a line instead of the bolt)
and Off (no drawing at all, only the banner and the node) show the same share (46.4 / 49.3 ms p95,
15 / 20 % missed) — and its cause was not found in this round.

## Carry over (spec 25)

| Round-2 defect | What changed | Proof |
|---|---|---|
| Title cut inside a word, no "…" | A title an importer cut from the first message (80 characters, the demo corpus 60) ends at the last whole word with "…" — in FROM and in the list (`recall::carry::shown_title`) | `preview-refresh-first.png` ("… so the deliverable stays…"), `choose-list.png`; `carry.rs` test `a_cut_title_ends_at_a_word_with_an_ellipsis` |
| LAST WORDS later than "last message"; all the same second | "last message" is never earlier than a quoted message (the conversation's end time lagged behind its newest record). The same second for several messages was true data: messages of a conversation still being written are sealed live when they are read, so they carry the time they were sealed. The shot's conversation is a few minutes old, so its quotes carry their own times | `preview-sheet.png`; `pack.rs` FROM |
| DEAD ENDS repeats itself | A statement that already says why ("It did not work: iOS evicted …") is not followed by "→ iOS evicted …" again | `pack.rs` test `a_dead_end_that_says_why_is_not_followed_by_its_reason_again` |
| Internal job names in the estimate | "It will sort the entries, find corrections, update your lessons, note preferences and decisions, note open questions and plans." | `preview-refresh-estimate.png`; `CarrySheet.test.tsx` |
| Browser checkbox; cut cells in Settings | The house switch (`Toggle`, role switch) "Carry over: allow copy"; the table of ways out wraps its cells | `settings-carry-copy.png` |
| Context menu only on the chooser's own rows | The entry list of the app (a search's results) has "Carry over “<conversation>”…" in each row's context menu (right-click, ⇧F10 or the menu key), opening the preview of that entry's conversation. The app has no list of conversations as such; the entries list is where conversations show as rows | `context-menu-list.png`, `context-menu-list-preview.png`; `tests/import.rs` (each hit names its conversation) |
| `choose-list.png` and `talk-carry.png` the same file | `talk-carry.png` is gone; `choose-list.png` is the list Talk to it opens ("carry this over to Claude"). Also retaken from the merged build: the inspector's menu (`context-menu.png`), the copy explanation (`copy-explain.png`), Copy on and copied (`copy-on-staged.png`, `copy-copied-staged.png`; staged: turning copy on needs Touch ID, payload `scripts/fixtures/p4_staged/mock_copy_on.json`) | `docs/screenshots/phase4-carry/` |
| `local_only` → `hidden` not shown | A conversation in a space "Clinic" (AI access: local only), carried over to ChatGPT: the block holds nothing of it, the sheet says "26 entries are left out: their space may not go to a cloud model." | `preview-hidden-local-only.png` |

## Built-in AI (spec 22)

| Round-2 defect | What changed | Proof |
|---|---|---|
| RAM 361 MB > 350 MB in real steps | The grammar judges candidates in slices of 4,096 by logit instead of the whole vocabulary; freed heap is given back. **334 MB** peak beyond the model file over classify, facts, lessons, prefs, Ask and notes; 331 MB over the 600 cases of the JSON run | `docs/BUILTIN_AI.md` "The helper's peak, round 3"; `cx_shim.cpp` `cx_pick` |
| Test 5 held at 500 calls | JSON run of the preference and Ask cases six times: 570 answers, all JSON; with the full run 1,076 calls, all valid; `t22_05` requires ≥ 1,000 again | `crates/cortex-core/tests/eval/builtin/results/qwen3.5-4b-json.json`; `tests/builtin.rs` `t22_05_json_from_1000_memory_calls` |
| Settings → Models a run-on line | House segment Built-in \| Ollama; the model as label/value rows (Model, Size, License, Speed); a table with one row per task; Change model / Remove model as buttons on one baseline | `phase4-builtin/settings-models.png`, `settings-change-model.png` |
| Speed "not measured on this Mac yet" | Without a benchmark of its own the line shows the catalogue's measurement with its device: "≈ 21 words/s · 26.1 tokens/s, measured on an Apple M2 Pro, 16 GB" | `settings-models.png`; `builtin.test.ts` |
| "version 3.5Speed" glued | Separate rows | `settings-models.png` |
| Browser-purple links | Links in the house colours (text, line-coloured underline) | `settings-models.png`, `settings-about-licences.png` |
| "Licenses" and "LICENCE" on one page; cut cells | "License" everywhere (the spec's page name); the table wraps | `settings-about-licences.png` |
| "Notes: No-AI method (waiting for the critic)" | The spec's words: "Notes: No-AI method (built-in model not good enough yet)" | `settings-models.png`; `builtin_api.rs` test `a_no_ai_task_says_why` |
| Download: no bar, loose "Pause", no Resume | A progress bar, the size/speed/time line and a Pause button; paused: Resume | `download-running-staged.png`, `download-paused-staged.png` (staged: a download needs the network) |
| "No-AI method (no model chosen yet)" six times | Without a model one sentence: "Until a model is on this Mac, every task uses the No-AI method." | `download-*-staged.png`; `builtin.test.ts` |
| One unstaged shot of Your AI answering through the built-in model | **Not made.** The model is on this Mac (hard link, SHA-256 checked) and chosen, Settings shows it; Ask runs on it only with `memory.mode = local`, and turning that on is a way out that needs Touch ID in the signed app (`NEEDS_CONFIRMATION`). The debug build cannot give it, and the CLI refuses it to a script. The built-in Ask is measured in the eval (40 cases, F1 1.000; again 240 answers in the JSON run) | — |

## Gate

Run 2026-12-06 on the merged branch while other agents compiled (load average 9–30):

- `cargo fmt --all --check` ok; `cargo clippy --workspace --all-targets -- -D warnings` ok, and with
  `--features cortex/dev-identity,cortex-app/dev-identity` ok.
- `cargo test --workspace --features cortex/dev-identity,cortex-app/dev-identity --no-fail-fast`:
  1,333 passed, 5 failed, 14 ignored. The five, each green when run alone: four `hooks_api` wall-clock
  tests (the known load issue; 13 of 13 alone) and `audit_script` (needs `node` on PATH; green with it).
  `t22_05` (1,076 calls, all JSON) and `t22_06` green.
- `cargo test -p cortex --bin cortex --features cortex/dev-identity -- setup_api mcp_host`: 9 of 9.
- `app/`: `npx tsc --noEmit` ok, `npx eslint .` ok, `npx vitest run`: 73 files, 653 tests green.

## Commits

`3a57c62` (code of this round), `4405963` (merge of `main` with `p4/round3`), and the commit that adds the films, screenshots, the JSON run and this report.
