# Phase 6 "Alive" — critic A

Date: 2026-12-06. Judged on `main` (merges 74ee662 and ae3d2e4, plus later commits).
I read files and looked at images. I ran nothing. I built nothing.

## Overall: 4.0 / 10 — not a pass (pass ≥ 8, owner's bar ≥ 7)

Much core code exists and has spec-named tests. But the phase is not shown.
Six screenshots stand for 21 list lines. There is no film. There is no test log.
Several lines have no window at all. One line is not built. The docs do not claim the phase done.

## Scores per area

| Area | Score | Why |
|---|---|---|
| Proof material (shots, films, logs) | 2.5 | 6 shots, 4 of them 640 px wide; 0 films; no run log |
| Core logic, as far as test code shows | 6.5 | Real tests for most lines; none seen running |
| Features reachable in the app | 4.0 | No window for sources, Day, witnesses, router, Range numbers, 4 of 5 animations |
| Look | 5.0 | Clean house style, but empty states, a hairball, raw JSON, a browser-blue slider |
| Wording | 5.5 | Mostly plain; some jargon, wrong window titles, raw markdown |
| Acceptance line | 2.0 | No part is proven; two parts need the owner |
| Privacy and "nothing leaves the Mac" | 7.5 | Proxy off by default and local; no real names in shots; judged from code only |
| Docs honesty | 5.0 | No false "done" ticks, but no phase-6 record either |

## The list, line by line

"Test exists" means I read the test code. No log in the repo shows it ran.
`target_build1.log` holds compile lines only, no test result.

| # | Line | Verdict | Proof |
|---|---|---|---|
| 1 | Consolidation "sleep" with bridges | partly | `crates/cortex-core/src/alive/sleep.rs`, `bridges.rs`; tests in `tests/alive_b.rs`. No shot of a bridge card or of Settings → Memory. `today-demo-noai.jpg` says "Unconnected thoughts · 0 · Needs an AI", but D-063 and the test say bridges work without a model. |
| 2 | Reinforcement and forgetting | partly | `alive/strength.rs`, tests in `alive_b.rs`. Nothing in the app shows strength, archive or undo. |
| 3 | Morning brief (Today) | partly | `today-demo-noai.jpg`. Every count is 0 or "–". A brief with content is not shown. |
| 4 | Proof export, PDF certificate, static check page | partly | `app/public/proof-verifier.html`, fixtures, `tests/alive_proof_fixture.rs`. No shot of the page. The page skips the stamps (P8, P9) by D-063. |
| 5 | Quick capture ⌥⌘K, daily note, voice | partly | `alive/capture.rs`, `QuickCapture.tsx`, tests in `tests/alive.rs`. No shot. Whisper is not shipped; it runs only when its paths are set. The voice test uses a fake transcriber. |
| 6 | Write editor, `[[`, versions | partly | `write-link-popover.jpg`. Works on the shot, with defects (below). |
| 7 | Memory proxy | partly | `settings-memory-proxy.jpg` (off, no app). Tests use an invented upstream. No real client shown. HTTP/2 not used (D-063). |
| 8 | Looking back | present on demo | `looking-back-demo.jpg`: one drift. Breaks and comebacks show 0; only the test covers them. |
| 9 | Lesson replay and LongMemEval | partly | `alive/eval.rs`, `tests/alive_eval.rs` with a scripted model. No result of a real run. LongMemEval is retrieval-only and no dataset is in the repo. |
| 10 | Animations: seal crystal, stamp beam, proof fold, screensaver flight, error flicker | mostly missing | `app/src/alive/motion.ts` holds timelines and tests. Only `ErrorLine` is used by a page (`TodayPage.tsx`). The other four are mounted nowhere. No film. |
| 11 | Energy, water, CO₂ estimates | partly | `assets/pricing_energy.json`, `alive/energy.rs`, test `energy_tiles_count_only_sourced_factors`. `EnergyTiles.tsx` is imported by no page. No shot of the tiles. Every factor is `checked: false`, "as remembered". |
| 12 | Pulse hero scenes and Auto every 45 s | partly | `app/src/pulse/hero/HeroBand.tsx`, `scenes.ts`, `pulse_hero.rs`. It is a 2D canvas of 1.2 px squares, not the particle engine or the morph system the spec names. No shot. No film. |
| 13 | Council core, eight stages | partly | `council/mod.rs`, `check.rs`, `tests/p6b_council.rs` with fake members. `council/council.png` shows the stage row cut off at the fold. |
| 14 | Model router, MCP tools, `cortex council` | partly | `council/router.rs`, `cortex-tools/src/tools/p6b.rs`, `main.rs` `Cmd::Council`. No window shows scores or "too few". |
| 15 | Constellation and Pipeline, `cortex demo constellation\|pipeline` | partly | `council/council.png`. The demo names are not in the `DEMOS` list in `crates/cortex/src/main.rs` (line 2605). No motion shown. |
| 16 | Code Swarm | partly | `code/code.png`. No scrub, live fly-in, lesson or dead-end mark is shown. |
| 17 | Agent Ops, `cortex demo swarm\|ops` | partly | `code/code.png` shows the headline and half a metric row. Role tiles, terminal, pipeline, matrix, emblem are below the fold. `swarm` and `ops` are not in `DEMOS`. |
| 18 | Anatomy polish (light, LOD, hover, cut plane, explosion `X`, streams, fallback) | missing | No commit, no code (no cut plane or explosion in `app/src/canvas`), no shot. Not in `docs/CHECKLIST.md` at all. |
| 19 | Activity sources I and Day view | partly | Git and mail (`.emlx`, mbox) in `activity/git.rs`, `mail.rs`; `tests/p6b_activity.rs`. Calendar and IMAP are not built (`activity/mod.rs` lines 12–13). The app calls none of `/api/p6b/activity` or `/api/p6b/day`. No hub switches, no Day view. |
| 20 | Cross-check witnesses, strength 0–5 | partly | `witness.rs`, `cortex-verify/src/witness.rs`, test `corroboration_ladder_cosign_clock_and_licence_minimum`. No seal strokes and no witness list in the app. |
| 21 | Range numbers, recall, MCP | partly | `range_detect.rs`, `tests/p6b_range.rs`, `recall/fields.rs`. The RANGE, BRIDGES, TRANSFERS numbers are not on Today (`today-demo-noai.jpg`, `TodayPage.tsx`). Not shown in Pulse. |

### Acceptance line

| Part | Verdict | Why |
|---|---|---|
| Benchmark shows fewer repeated mistakes | not proven | The test uses a scripted model. No real run is recorded. |
| Proof valid on a foreign machine without CORTEX | not proven | Only fixtures on this Mac. |
| Pulse tests 2, 5–7, 11, 12, 15, 16, 19 | not proven | No log. Test 2 (60 fps) has no measurement. |
| Hero scenes recorded as video | missing | No file under `docs/videos/` for phase 6. |
| Council tests 1–9, 11–13, 19, 20, 18 | not proven | Test code exists for part; no log. Test 12 (light dot within 100 ms) has no proof. |
| Code Swarm / Agent Ops tests | not proven | Two test functions in `tests/p6b_swarm.rs`; no log. |
| Spec 16 tests | missing | The anatomy polish is not built. |
| Spec 17 tests 1–8, 16, 19 | partly, not proven | Calendar and IMAP are absent. |
| Spec 19 test 8, numbers match SQL | not proven | `metrics_match_reference_queries` exists; no log. |

## Findings on quality (spec 01)

A demanding first user would find a careful shell with little in it.

1. **Empty states stand for features.** `today-demo-noai.jpg`: four zeros and a dash. `settings-memory-proxy.jpg`: proxy off, no app. The "alive" record is never shown alive.
2. **A stray big number.** `today-demo-noai.jpg`: "New since yesterday · 50,000 entries · 5 sources". This is the demo import, shown as a day's news next to "0 read by your AIs". It reads as staged.
3. **Raw machine text in the Pipeline.** `council/council.png`: RECALL shows `{"items": ["CONTEXT rec_01M8Z7PHMKPEDCR`. COMPOSE shows `**1. Which store keeps working offline?**` with the asterisks. The run title starts with "demo:".
4. **"0 S" for a run of three models.** `council/council.png` header. Either false or a seeded value. The same shot says "$0.06".
5. **Constellation is nearly empty.** `council/council.png`: five rings and one pink dot in a 1750 × 1020 px box. No light dots, no counts per agent. "SERVING · 2 CALLS OPEN" sits beside a list that shows one run DONE and one ABORTED.
6. **Code Swarm is a hairball.** `code/code.png`: lines cross cards and each other; follow and import edges look the same; no legend. `places.rs` appears twice with no folder. Cards `main.rs`, `Cluster.tsx`, `mod.rs` touch. `seed.py` sits on the edge of `geo.py` and `places.rs`. The CTX rings are hidden behind lines.
7. **Access marks are too small.** `code/code.png`: one- or two-pixel pink marks in each card. Nobody can read reads against edits.
8. **The time line is a browser-blue slider.** `code/code.png`. It breaks the house palette. It says "50 MIN"; the header says "0H 49M".
9. **Numbers disagree.** `code/code.png`: header "2038 TOKENS", metric row "2,057". "LATENCY 18.1 S" has no meaning stated. "CONTEXT ≈" has a stray sign.
10. **Wrong window titles.** Council and Code say "cortex — Directions". Today says "cortex — Inbox".
11. **Link popover is not useful.** `write-link-popover.jpg`: three rows named "Untitled". No type, no date, no hint what each is. The history lists "v1" twice with two ledger numbers.
12. **Jargon in Settings.** `settings-memory-proxy.jpg`: "Proxy off · switch proxy.enabled on and restart". A setting key instead of a switch. "What can leave this M…" is cut in the side list.
13. **Stale shots.** The Lab shots show three tabs. The merge note says five. The shots predate the merged build.
14. **Shots too small to judge.** The four phase-6a JPGs are 640 px wide and 14–21 KB.
15. **Hero band below the spec's bar.** `HeroBand.tsx` draws white 1.2 px squares on a 960 × 280 canvas. Spec 12 §4 asks for a large particle scene with the morph system. No picture exists to judge it kindly.
16. **Energy factors are from memory.** `pricing_energy.json` says so itself. Good that it says so. Not fit to show until checked.
17. **Docs gap.** `docs/PROGRESS.md` has no phase-6 section. `docs/CHECKLIST.md` leaves all lines open and lacks three lines of `spec/10_phasen.md` (anatomy polish, activity sources, cross-check). No decision entry covers the second half (p6/b).

Good points: the labels are plain ("Looking back", "Needs an AI. Choose one in Settings"). The looking-back sentence with a quote and date is the best thing in the set. "not a medical or psychological service" is right. Missing factors say "no reliable estimate" instead of a guess.

### Privacy and data leaving the Mac

- No real name or user path in the six images. Demo names only (atlas, harbor, kiln, atlas-web).
- The proxy binds to 127.0.0.1, is off by default, needs one registration per app (`crates/cortex/src/p6a_proxy.rs`). The Settings text says the provider still gets the talk. Good.
- Council sends one recall block to several providers. A test (`local_only_space_stays_out_with_a_visible_note`) covers the space rule. The pre-run budget and consent step is not shown in any image.
- IMAP and calendar are not built, so they send nothing. Sources are off by default by test.
- I could not watch network traffic. This is a code reading, not a proof.

## (a) Builders can fix

1. Build the anatomy polish (line 18) or move it out of phase 6 with a decision.
2. Mount the four missing animations (seal crystal, stamp beam, proof fold, screensaver) and film them in full, calm, off.
3. Record the hero scenes and the Auto morph as video; move the band to the particle engine.
4. Add `constellation`, `pipeline`, `swarm`, `ops` to `cortex demo`; film light dots and the swarm fly-in and scrub.
5. Build the windows that are missing: source switches in the Bring-in hub, Day view, witness list and seal strokes, router scores, RANGE/BRIDGES/TRANSFERS on Today and Pulse, energy tiles on Pulse.
6. Pipeline: render recall and answers as text, not JSON or raw markdown; fix "0 S"; drop "demo:".
7. Code Swarm: two edge styles with a legend, fewer or bundled lines, no touching cards, folder on equal names, readable access marks, house-style time line, one token number.
8. Retake every shot at full size from one seeded build with a living state: a brief with lessons, bridges, a forgotten idea; a proxy with one app on; breaks and comebacks.
9. Fix window titles; replace "switch proxy.enabled on and restart" with a switch; stop cutting "What can leave this Mac".
10. Link popover: no "Untitled" rows without type and date; fix the double "v1".
11. Commit a test log for the acceptance tests, named by spec test number.
12. Write the phase-6 section of PROGRESS, tick or annotate CHECKLIST, add the three missing lines, write the p6/b decision.
13. Clear up "Unconnected thoughts · Needs an AI" against the no-model bridge path.
14. Fix "new since yesterday" so a bulk import does not read as 50,000 new entries.

## (b) Only the owner can supply or decide

1. A real benchmark run with a real model (cost, key) to show fewer repeated mistakes.
2. A foreign computer without CORTEX to confirm a proof.
3. Calendar permission and a mail account, or the decision to move calendar and IMAP to a later phase.
4. Whisper: ship a model or keep "set the path yourself".
5. Check the energy factors against their sources, or approve "no reliable estimate" everywhere for now.
6. A signed-commit key and a second device for the witness tests.
7. Whether the 2D hero band is acceptable in place of the particle engine.

## What cannot be judged

- Whether any test passes. No log.
- All motion: no phase-6 film exists.
- Frame rate of hero scenes and views.
- Quick capture, the proof page, Settings → Memory, Agent Ops below the fold, the Pipeline below the fold, Pulse with hero and energy tiles: no image.
- Light and dark themes, Blueprint and CRT, on the new views.
- The proxy with a real app; the council with real models.
- Real network behaviour.
