# Phase 4 rework, round 4 (part F) — films and built-in AI

Answer to critic A's round-3 verdict (`phase4_round3_criticA.md`, 7.5/10) for the four animations
and the built-in AI. Branch `p4/round4-films` (from `main` ac5d2ea, `main` 5de855d merged in).
The tutorial, talk-to-it, Set-Up and Recall Log are part T (`phase4_rework_round4_t.md`).

**How the material was made.** Debug service (`--features dev-identity`) on an **invented record** in
this worktree's `.dev-home`: the demo corpus of 50,000 entries plus the importers' fixtures from an
invented home (Claude Code, Codex CLI, Gemini CLI, Antigravity, Windsurf): 50,051 entries. A test
profile was made through `/api/lock/create` with a generated password (start film off, no login at
start), as the other demo scripts do. Unlike round 3 this record has **no space**: the "Clinic"
space of round 3 was only there for a carry-over shot; with one tiny space the Wheel groups by space
and shows one colour. Without a space it groups by project (as the spec's grouping does), so the
film shows the projects in colour. Page from Vite on port 5252 in headless Chrome. No window came
to the front, no network, no model was called. Films: `scripts/demo.mjs <name> --record … --skip-boot
--fps 60` (film mode, virtual clock, frame-exact). Stills: `scripts/p4_round3b_shots.mjs`.
Shots marked *staged* answer `GET /api/builtin`, `/api/jobs` and `/api/status` with the files in
`scripts/fixtures/p4_staged/mock_activity_*.json` (a download needs the network).

## Critic item → what changed → proof

| Critic item (round 3) | What changed | Proof |
|---|---|---|
| Undo film: at 0.3–0.5 s the main branches vanish in one frame, the tips stand as thick white "Λ" marks, 0.6–0.8 s nearly empty | **Cause found and fixed.** The engine keeps a copy of the size each point is drawn at, so that the next morph starts every size from there. A sequence with its own start sizes left that copy stale for the points whose size did not change (90,552 of 113,420 points differed from what was drawn, measured in the page). The next morph started from the stale copy: the nerve branches at ~0.2–0.37 of their size (they vanished), the twig tips at up to 2× (thick white marks). The copy is now set for every point at every layout change (`Engine.setLayout`). This was the "phase-2 morph signature" of every morph out of Anatomy, so it is fixed for all of them | `docs/screenshots/phase4/undo-morph-start-round3-vs-round4.png` (frames 17, 19, 21, 23 of the left branches: top round 3, bottom round 4); numbers below |
| Undo film: with the period on, a small one-colour ring; its label "NOT IN A SPACE" floats far below | Wheel labels (`radial`) move in with a time window to just outside the part of their group that is left. When a period leaves only a small part of the form on screen (the Wheel's ring of last spring), the camera comes closer (at most 1.8×); the camera steps back when the period is undone. One colour: see "How the material was made" (no space in this record; the groups are projects) | `docs/videos/phase4/undo.mp4` 2.2–3.4 s |
| Banner lies on canvas labels ("✕ CODE CHATS 2" at "Undone.") | The banner is a label blocker (`data-label-block`): new labels are placed beside it; labels already standing where it comes in fade out in 120 ms (a keep-out, as for the big quote). While the banner fades in at the morph start (0.3–0.4 s) it crosses the fading "CLAUDE.AI CHATS 313" for a few frames | `undo.mp4` 5–7 s, `newlesson.mp4` |
| Banner wording "as wheel" | "Your AI is showing last spring as a wheel" | `undo.mp4` |
| New lesson: one frame in ten at ~45 ms, also in Calm and Off | **Cause found with a CPU profile** (Chrome DevTools protocol, `Profiler` during the demo): `measureExposure` (the auto exposure's readback) took the mip "two above the smallest". At a quality level with fewer mips that was the 720 × 450 mip: reading and sorting 324,000 texels every fifth frame cost ~45 ms. At Q4 (five mips) it was the 360 × 225 mip, 81,000 texels. So a few slow frames on a busy Mac sent the quality governor down a level, and the lower level made every fifth frame slower still. The readback runs in Full, Calm and Off alike (bloom is not tied to the motion setting), which is why Calm and Off showed it too. It now reads the finest mip of at most 24,000 texels at every level (`Post.aeMip`, test in `memory.test.ts`) | frame times below |
| New lesson: the film ends at 3.1 s with the banner up | The banner's 12 s / 6 s line runs on the engine clock (a film's virtual clock too; it was a CSS animation on the wall clock), hover still pauses it, and at its end the banner slides up and out in 240 ms. The film runs 7.2 s | `newlesson.mp4` 0.4–6.9 s |
| Banner lies on "CLAUDE.AI CHATS 313" | Banner is a label blocker (above) | `newlesson.mp4` |
| Answer film: SOURCES · 5 complete while the sentence still streams | SOURCES and the footnotes under an answer appear when its last word is there (the reveal moved from the answer body to the message) | `aianswer.mp4` 1.2–2.0 s; `YourAI.test.tsx` |
| Answer film: straight lines across the canvas, all ending at the same branch tip | One line per place: a chip whose point lies within 36 px of a point already drawn adds no line (`distinctEnds`, picked from up to 12 cited chips); the bow is 0.3 of the line's length (was 0.12), so each line is a clear arc, bright at its ends and faint in the middle. In this record the first mention's passages lie at one branch tip: the film draws two lines, to two points there | `aianswer.mp4` |
| Answer film: "CODEX_CLI CHATS 2" on "CLINIC 1" | Importers are named in words on the canvas ("Codex CLI", "Gemini CLI", …; an unknown kind reads as words, never as `codex_cli`). The Clinic space is not in this record | `aianswer.mp4` |
| Thinks film: keep it as it is | Re-recorded because the shared changes (exposure readback, labels, banner) reach it; compared with round 3 on a sheet of every 30th frame: same sequence, fewer labels on each other (no "CODEX_CLI", no "CLINIC") | `aithink*.mp4` |
| Built-in AI: no Activity page for the download (spec 22 §1) | **Activity (08 §5.37)** is built: a popover 360 × ≤ 480 from the canvas's Activity icon, the status line and ⌥⌘A. Jobs as rows: what it is (in words, never the internal job name), what it works on, a progress bar, size / speed / time left, Pause / Resume / Cancel, Retry for a failed download, "Pause all", "Nothing is running." when empty. The download row reads the same job and the same sentence as Settings → Models | `docs/screenshots/phase4-builtin/activity-download-running-staged.png`, `-paused-staged.png`, `-done-staged.png` (staged); `Activity.test.ts` |
| `settings-change-model.png`: a list of one model | "Change model" lists the whole catalogue by Mac size: every model of the catalogue (the one in use marked; a model above this Mac's memory would stand greyed with why), the models that were measured and not taken with the reason (Ministral 3 3B, Qwen3.5 9B; D-075), and the group without a model of its own (32 GB and more, with what such a Mac uses), and a line on which group this Mac is in. The catalogue file carries the two lists; `GET /api/builtin` returns them | `docs/screenshots/phase4-builtin/settings-change-model.png` (real service, model on this Mac by hard link, SHA-256 checked); `builtin_tests.rs` `change_model_lists_the_whole_catalogue`, `builtin.test.ts` |
| Notes not scored | `docs/reviews/builtin_notes_for_critic.md`: the 30 cases with their input, the gold expectation and the model's note as stored. Not scored, no model called. Plain fact the critic should know: the stored notes hold **0 statements** in all 30 cases (only the `ops` reasons carry the model's words; raw answers had no quotes either), so the run gives the critic little to score. The raw answer texts are not kept by the eval | `docs/reviews/builtin_notes_for_critic.md`, `scripts/builtin_notes_for_critic.py` |
| (found on the way) The Calm and Off films began with "Connecting to the CORTEX service…" in the sidebar | A demo starts once the service's status is in (`CanvasView` `demoWhenReady`, at most 5 s of engine time); checked on frame 0 of all twelve films | `*-calm.mp4`, `*-off.mp4` frame 0 |
| Test 5 with 1,000 different calls | Not run here (the main session runs it overnight, as the brief says) | — |

## Measurements

### Undo film: the morph start, per frame

Measured on the films with ffmpeg (`signalstats` on a thresholded picture; script in the scratch
notes of this round): the share of lit pixels (luma ≥ 60) and of clipped white (luma ≥ 240) per
frame, over the whole canvas, the left nerve branches (560 × 360 at 180, 330) and the crown (500 × 300
at 430, 40; lit = luma ≥ 120). The morph starts between frames 19 and 20.

| | frame 19 → 20 (one frame) | frames 20 → 30 |
|---|---|---|
| **Round 3**, whole canvas lit | 3.95 % → 3.25 % (**−18 % in one frame**) | down to 2.55 % |
| **Round 3**, clipped white, whole canvas | 0.256 % → 0.421 % (**+65 %**: the white tips) | stays above the start until frame 31 |
| **Round 3**, crown lit | 1.81 % → 0.54 % (**−70 % in one frame**) | 0.21–0.57 % |
| **Round 4**, whole canvas lit | 4.11 % → 4.10 % (−0.2 %) | falls smoothly to 2.73 % (largest step −6 %) |
| **Round 4**, clipped white, whole canvas | 0.262 % → 0.260 % (no jump) | falls smoothly to 0.187 % |
| **Round 4**, clipped white, left branches | 0.160 % → 0.162 % | falls smoothly to 0.116 % |
| **Round 4**, crown lit | 2.12 % → 2.05 % (−3 %) | falls smoothly to 0.80 % as the crown flies |

Calm, same frames: round 3 clipped white in the branches 0.154 % → 0.372 % in one frame, crown
1.82 % → 0.76 %; round 4 0.153 % → 0.151 %, crown 1.84 % → 1.75 %, then smooth.

A second cause of the one-frame drop was found on the way: the crown's hubs (2.2× light) lost
their light the moment the new form was set. A point that was a hub now keeps it and eases out
on its own morph curve (`Points.ts`, flag 2048).

### Frame times (real time, headless Chrome, M2 Pro, `scripts/demo.mjs <name> --json`)

Other agents compiled and other jobs of the Mac encoded video all evening; the 1-minute load is
given per run. Run 1 was taken after the exposure fix, run 2 after every change of this round.

| Film | Run | Load | Frames | p50 | p95 | max | missed | level |
|---|---|---|---|---|---|---|---|---|
| newlesson Full | 1 | 16.4 | 436 | 16.7 | 17.9 | **18.7** | 0.0 % | Q4 |
| newlesson Full | 2 | 12.6 | 435 | 16.7 | 18.5 | 43.0 | 0.7 % | Q1 |
| newlesson Full | 2b | 23.9 | 437 | 16.7 | 17.8 | **18.6** | 0.0 % | Q4 |
| newlesson Calm | 1 | 16.8 | 435 | 16.7 | 18.3 | **25.0** | 0.0 % | Q4 |
| newlesson Calm | 2 | 14.0 | 436 | 16.7 | **16.8** | **17.7** | 0.0 % | Q4 |
| newlesson Off | 1 | 18.1 | 436 | 16.7 | 17.2 | **20.0** | 0.0 % | Q4 |
| newlesson Off | 2 | 16.6 | 439 | 16.7 | 18.3 | **25.3** | 0.2 % | Q3 |
| aithink Full | 1 / 2 / 2b | 15.8 / 8.9 / 22.5 | 435–438 | 16.7 | 17.2 / 18.4 / 17.9 | 18.1 / 102.5 / 18.7 | 0.0 / 0.5 / 0.0 % | Q4 / Q2 / Q4 |
| aianswer Full | 1 / 2 / 2b | 18.2 / 9.7 / 27.2 | 482–487 | 16.7 | 18.2 / 18.6 / 17.9 | 62.5 / 579 / 198 | 0.2 / 1.6 / 0.2 % | Q4 / Q0 / Q4 |
| aianswer Calm | 1 | 14.5 | 484 | 16.7 | 17.0 | 48.0 | 0.4 % | Q4 |
| undo Full | 1 / 2 / 2b | 17.5 / 14.7 / 28.7 | 457–459 | 16.7 | 18.1 / 17.3 / 18.1 | 31.3 / 45.3 / 40.1 | 0.2 / 0.4 / 0.4 % | Q4 / Q3 / Q3 |
| undo Calm | 1 | 15.7 | 460 | 16.7 | 18.0 | 30.4 | 0.2 % | Q4 |

Round 3 for comparison (load 9–10): newlesson p95 45.4 / 45.9 / 44.3 ms, max 56.8 / 56.1 / 49.3 ms,
10 % missed in Full, Calm and Off.

So: **the lesson film's ~45 ms frames are gone** — 10 % missed before, 0–0.7 % now; in six of seven
runs no frame above 25.3 ms. One Full run (2) had a 43 ms frame and fell to Q1 while the Mac's
other jobs were at their busiest; its p95 stays 18.5 ms. **Not met to the letter:** p95 ≤ 16.7 ms —
p95 sits at 16.8–18.5 ms. p50 is 16.7 ms in every run; the p95 above it is the timer jitter of a
loaded Mac (no quiet moment came: the load never fell below 8.9). The answer film keeps one long
frame when the question is sent (a CPU profile shows the first `parseCommand` regular expressions,
the start of the request and React's commit in one frame: 60–580 ms depending on load); it was 63–272
ms in round 3 and is not fixed here.


## Not done, or not in my hands

- **Test 5 (1,000 distinct calls):** left to the main session.
- **Notes score:** for the critic; the stored notes are empty (see above), which is a finding about
  the model or the eval's prompt for notes, not fixed here (fixing it means new model runs).
- **Download running / paused / done:** staged (a download needs the network). The done state's
  Settings half is the real service.
- **Wheel colour:** the film's record has no space; a record with one small space still groups by
  space and shows one colour on the Wheel. That is the spec's grouping, unchanged.
- Owner items of section 4(b) are untouched.

## Gate

Run on this branch after `main` 5de855d was merged in (load 15–50 from other agents):

- `cargo fmt --all -- --check` ok; `cargo clippy -p cortex-core -p cortex --all-targets --features
  cortex/dev-identity -- -D warnings` ok.
- `cargo test -p cortex -p cortex-core --features cortex/dev-identity --no-fail-fast`: 1,239 passed,
  2 failed, 14 ignored. The two, each green when run alone: `hooks_api::…pre_tool_names_a_matching_lesson…`
  (the known wall-clock load flake) and `audit_script` (needs `node` on PATH; green with it). The new
  `change_model_lists_the_whole_catalogue`, `t22_01`, `t22_16` green.
- `app/`: `npx tsc --noEmit` ok, `npx eslint . --max-warnings 0` ok, `npx prettier --check .` ok,
  `scripts/gen_css_types.py --check` ok, `npx vitest run`: 671 tests; in the full run under load one
  failed (`LoginPanel.test.tsx` shake, a timing test this round does not touch), green twice alone
  (16 of 16).

Not run here: test 5 of spec 22 (the main session's).

## Files

- Films (60 fps, film mode): `docs/videos/phase4/{aithink,aianswer,newlesson,undo}{,-calm,-off}.mp4` (all twelve re-taken).
- Stills: `docs/screenshots/phase4/undo-morph-start-round3-vs-round4.png`;
  `docs/screenshots/phase4-builtin/settings-change-model.png`, `settings-models.png`,
  `activity-download-running-staged.png`, `activity-download-paused-staged.png`,
  `activity-download-done-staged.png`.
- Notes for the critic: `docs/reviews/builtin_notes_for_critic.md`.
- Tools: `scripts/demo.mjs` (`--demo-time`, `--probe`, waits for the service's status),
  `scripts/p4_round3b_shots.mjs` (scene `activity`), `scripts/fixtures/p4_staged/mock_activity_*.json`,
  `scripts/builtin_notes_for_critic.py`.

