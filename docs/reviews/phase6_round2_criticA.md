# Phase 6 "Alive" — critic A, round 2

Date: 2026-12-11. Read-only review of `main` at 0eb8e92 (the merge of the three rework branches).
I built nothing, ran no service, called no AI and used no network.
I opened all 46 screenshots under `docs/screenshots/phase6/` at full size. I made a 3 × 3 frame sheet of each of
the 33 films under `docs/videos/phase6/` and cut a few single frames. My sheets are in `/private/tmp/critic6r/`.
I read the 17 logs under `docs/logs/phase6/`, the three rework reports, D-083 to D-088, and the phase-6 parts
of `docs/PROGRESS.md` and `docs/CHECKLIST.md`. I checked claims in the code by search.

## Verdict

| | Round 1 | Round 2 |
|---|---|---|
| **Overall, as the material stands** | 4.0 | **6.4** |
| **Overall, owner-only items waived** | — | **6.9** |

**Not a pass yet. The owner's bar is 7.0.** The waived score misses it by a small set of builder fixes.

Owner items waived for the second score: b1 (real benchmark), b2 (proof on a foreign machine), b6 (signing key,
second device), spec 16 tests 10 and 24 (people judge realism), and the M1 / quiet-Mac part of the frame-rate tests.

## What moved

- **The phase is now shown.** 46 full-size shots (2880 × 1800) and 33 films replace 6 small shots and 0 films.
  Every list line has a picture or a film. The 640-px JPGs are gone.
- **The record looks alive.** Today has lessons with strength bars, word bridges, forgotten ideas, an archived rule
  with Undo, and RANGE · BRIDGES · TRANSFERS. Looking back shows a drift, a break and a comeback.
- **All missing windows exist:** source switches with IMAP, the Day view (flat and turned), witnesses with
  seal strokes, the router window, energy tiles, Range tiles on Pulse.
- **All five animations are mounted.** Seal, stamp beam, proof fold and screensaver are filmed in Full, Calm and Off.
- **The hero band is on the particle engine.** Six real scenes and the Auto morph are filmed. This is a large step.
- **The anatomy polish is built.** Hover and click cards, three cut planes, explosion, LOD fade, streams, recall
  firing and the fallback note are shown and filmed.
- **The Council and Code views are cleaned up.** Pipeline in words, measured run length, light dots, legend,
  folders on equal names, readable access words, a house-style time line, one token number.
- **Test logs exist,** named by spec test, with the machine load on every line. They are honest about what failed.
- **Decisions are recorded** (D-083 to D-088). The b-items are decided where they could be.

## What still holds it back, ranked

1. **No picture of the merged state.** The three agents shot three records from three builds.
   Anatomy and hero shots say "50,000 entries", time line 1 Mar – 25 Nov 2026. The alive shots say "50,054",
   2 Dec 2025 – 11 Dec 2026. `alive/pulse.png` has no hero band. The `pulse-hero/*.png` shots have no Range or
   energy tiles. Merged `PulsePage.tsx` mounts both (l. 741, 760), but no picture shows them together.
   The seal, stamp, proof and screensaver films run on the build without the anatomy polish.
2. **Docs were not reconciled after the merge.** `docs/PROGRESS.md` says "This section is L's part; A and V add
   theirs after the merge." They did not. In `docs/CHECKLIST.md` the hero, Council, router, Constellation,
   Code Swarm, Agent Ops and anatomy lines are still `[ ]` with "(see phase6_rework_a/v)".
3. **Visible contradictions in the shots** (each is small, together they read as staged):
   - Pulse: "ENTRIES PER MINUTE 0 · per min · 50,054 in 60 min" (`alive/pulse.png`, every hero shot).
     The old import still reads as the last hour. Today fixed this; Pulse did not.
   - Pulse: "Only calls CORTEX makes are counted until the proxy exists…" (`crates/cortex-core/src/pulse/tiles.rs`
     l. 506). The proxy exists and is on in `alive/settings-proxy.png`.
   - "What can leave this Mac" says "AI agents · off · no agent allowed" (`alive/settings-leave.png`).
     Today says "23 read by your AIs" and Pulse's ticker shows Claude Code recalls on the same record.
   - Pulse "CONTEXT SAVED · No recall has handed over memory yet" next to "RECALLS TODAY 23".
   - Council demo: the three sub-questions get the same answer. "What does a month of changes cost in space?"
     is answered "Keep SQLite with a sync log…" (`council/pipeline-answer.png`). VERIFY repeats six lines three
     times. Three runs with the same question sit in "Council runs".
   - Agent Ops live: "LATENCY 0.0 S", "0 MIN OF 0 MIN", and "LIVE" beside the status line's "RECORD LIVE PAUSED"
     (`code/ops-live.png`). Past session: the build pipeline says "READING" in nine of ten parts (`code/ops-past.png`).
   - Looking back quotes "Write down every glaze recipe with its firing." once with 2025-12-24 and twice with
     2026-02-24 (`alive/looking-back.png`).
   - Today: BRIDGES 1,162 and TRANSFERS 7,810 this month on a demo record, while "Unconnected thoughts" has 3.
     With `method = words` these large numbers look inflated, not alive.
4. **Acceptance tests still open that builders own.** Spec 14 test 17 is not met: 33 fps, p95 93 ms for 2,000
   cards. Spec 13 test 12 holds at low load, but at load 24 only 38 of 40 dots came within 100 ms (p95 344 ms).
   Spec 14 test 18 is shown by the route, not by `cortex swarm --live`. Spec 16 test 7 reached 175,719 particles
   on WebGL2, not 200,000. The logs say all of this plainly; it is still not green.
5. **Privacy wording gap.** IMAP is the only new outward connection of this phase. It sends a login to a mail
   server. It is missing from "What can leave this Mac" (`app/src/settings/leave.ts`). The client itself is
   read-only as claimed: `COMMANDS` holds only LOGIN, EXAMINE, UID SEARCH, UID FETCH, LOGOUT, and fetches use
   `BODY.PEEK[]` (`crates/cortex-core/src/activity/imap.rs` l. 29, 214).
6. **Staged motion not marked on screen.** The stamp film ends "CONFIRMED" for a public time stamp, but public
   stamps are off in the build and need the network. The rework report says the films play on purpose; the film
   does not. The hero band does say "DEMO NUMBERS", which is the right way.
7. **Look, still below the bar in places.** Code Swarm lines still run through cards and through the "8 FILES IN
   CONTEXT" label (`code/swarm.png`). The stamp beam is a 1-px line drawn across the sidebar text (frame at 0.9 s).
   The clock's hour hand crosses "6,400 TOKENS / MIN" (`pulse-hero/hero-clock.png`). Beams carry no agent names.
   In the hero shots the lower Pulse tiles are cut mid-line ("no day sealed yet", "50,000 in 60 min"). The hover
   card covers the two toolbar icons (`anatomy/02-hover-region.png`). The cut faces show no visible grey/white
   matter difference, and the cortex close-up is almost empty (`anatomy/08-lod-closeup.png`); report A says so.
   The proxy's Off/On switch barely shows which side is on.
8. **Wording nits.** "Both talk about landmarks and shortest." (an adjective slips the filter). "1 lines" and
   "Before: …" in the open swarm card. "CALL PADR" labels a Council run, while tool calls are "CALL 0047".
   "CODE REVIEW · 20 files" against "21 FILES" in the swarm header. CONTEXT equals TOKENS (2,032).
9. **Owner items** b1, b2, b6 remain open, as decided in D-087.

## The first review's lines, now

fixed = seen in a picture or film. partly = part shown, or with a new defect. not = still missing.
Shot paths are under `docs/screenshots/phase6/`, films under `docs/videos/phase6/`, logs under `docs/logs/phase6/`.

### The list (round 1 table)

| # | Line | Now | Proof |
|---|---|---|---|
| 1 | Consolidation with bridges | fixed | `alive/today.png` (word bridges, "Found without an AI"), `alive/settings-memory.png`, `alive_tests.log` |
| 2 | Reinforcement and forgetting | fixed | `alive/today.png` (strength bars, archived rule with Undo) |
| 3 | Morning brief | fixed | `alive/today.png`, `alive/today-lower.png` |
| 4 | Proof export, PDF, check page | partly | `alive/proof-verifier.png`, `proof-{full,calm,off}.mp4`. No PDF certificate shown. P8/P9 skipped. Foreign machine = b2 |
| 5 | Quick capture, daily note, voice | partly | `alive/quick-capture.png`. Voice not shown; Whisper path by hand (b4) |
| 6 | Write editor | fixed | `alive/write-link-popover.png`: type and date per row, one history row |
| 7 | Memory proxy | partly | `alive/settings-proxy.png`: real switch, invented app. No real client shown |
| 8 | Looking back | fixed | `alive/looking-back.png` (one quote carries two dates) |
| 9 | Lesson replay, LongMemEval | not | Scripted model only (`alive_tests.log`). Owner item b1 |
| 10 | Five animations | fixed (4 of 5 filmed) | `seal-*`, `stamp-*`, `proof-*`, `idle-*` × Full/Calm/Off. Error flicker mounted but not filmed |
| 11 | Energy estimates | fixed | `alive/pulse-range-energy.png` ("no reliable estimate · factors not checked yet"), `spec12_t05-07_t19.log`, `energy.rs` l. 179 |
| 12 | Hero scenes, Auto 45 s | fixed | `pulse-hero/*.png`, `hero-*.mp4`, `hero-auto-{morph,calm,off}.mp4`. Pulse test 2: p95 52 fps under load |
| 13 | Council core | fixed | `council/pipeline.png`, `spec13_tests_1-9_11_13_19_council.log`. Demo answers repeat (rank 3) |
| 14 | Router, MCP, `cortex council` | partly | `council/router-window.png`. The CLI is not shown |
| 15 | Constellation, Pipeline, demos | fixed | `constellation.mp4`, `constellation-off.mp4`, `pipeline.mp4`; names in `DEMOS` (`main.rs` l. 2624) |
| 16 | Code Swarm | partly | `code/swarm*.png`, `swarm.mp4`. No dead-end mark shown. 14 test 17 not met |
| 17 | Agent Ops | fixed | `code/ops-past.png`, `code/ops-live.png`, `ops.mp4` (latency 0.0 S live, rank 3) |
| 18 | Anatomy polish | fixed, with gaps | `anatomy/01–11`, seven `anatomy-*.mp4`, `spec16_*.log`. No picture of a turned Constellation, Swarm or Mind Map |
| 19 | Activity sources, Day view | fixed (calendar → phase 7, D-087) | `alive/sources-activity.png`, `alive/day.png`, `alive/day-turned.png`, `spec17_t01-08_t16_t19.log`. IMAP only against a fake server |
| 20 | Witnesses, strength 0–5 | partly | `alive/witnesses.png` shows 0 / 5 and the list. Ladder 1→5 by test only; b6 |
| 21 | Range numbers, recall, MCP | fixed | `alive/today.png`, `alive/pulse-range-energy.png`, `spec19_t08.log` |

### Acceptance line (round 1 table)

| Part | Now |
|---|---|
| Benchmark, fewer repeated mistakes | not — owner b1 |
| Proof valid on a foreign machine | not — owner b2 |
| Pulse tests 2, 5–7, 11, 12, 15, 16, 19 | mostly green by log; test 2 is 60 fps median, p95 52 fps under load |
| Hero scenes as video | done (`hero-*.mp4`) |
| Council 1–9, 11–13, 19, 20, 18 | green by log; 12 fails under heavy load (38/40) |
| Code Swarm / Agent Ops | green by log except 17 (33 fps) and 18 (route, not CLI) |
| Spec 16 tests | 1, 11, 14, 15, 17–21 green; 7 partly (175,719 particles, M2 Pro, WebGL2); 10, 24 need people |
| Spec 17 tests 1–8, 16, 19 | green without calendar (moved by D-087) |
| Spec 19 test 8 and SQL numbers | green (`spec19_t08.log`) |

### Quality findings (round 1, 1–17)

| # | Finding | Now | Proof |
|---|---|---|---|
| 1 | Empty states stand for features | fixed | `alive/today.png`, `alive/looking-back.png`, `alive/settings-proxy.png` |
| 2 | 50,000 "new since yesterday" | partly | Fixed on Today (`alive/today-lower.png`). Pulse still says "50,054 in 60 min" |
| 3 | Raw JSON and markdown in Pipeline | fixed | `council/pipeline.png`, `council/pipeline-answer.png` |
| 4 | "0 S" | fixed | "6.5 S" in `council/pipeline.png` |
| 5 | Constellation nearly empty | fixed | `council/constellation-light-dots.png` (cost panel beside it is still near empty) |
| 6 | Code Swarm hairball | partly | `code/swarm.png`: two line kinds, legend, folders, no touching cards. Lines still cross cards and the CTX label |
| 7 | Access marks too small | fixed | words on every card, `code/swarm.png` |
| 8 | Browser-blue slider | fixed | hairline time line, `code/swarm.png` |
| 9 | Numbers disagree | fixed | 2,032 in swarm and ops. New small mismatch: 20 vs 21 files |
| 10 | Wrong window titles | fixed | every shot; `app/src/lib/nav.ts` l. 105–127 |
| 11 | Link popover "Untitled", double v1 | fixed | `alive/write-link-popover.png` |
| 12 | Settings jargon, cut side list | fixed | `alive/settings-proxy.png`, `alive/settings-leave.png` |
| 13 | Stale shots | partly | All retaken, but from three records and builds (rank 1) |
| 14 | Shots too small | fixed | all 2880 px wide except one deliberate crop |
| 15 | Hero band below the bar | fixed | `pulse-hero/*.png`, `hero-auto-morph.mp4` |
| 16 | Energy factors from memory | fixed by decision b5 | `alive/pulse-range-energy.png` |
| 17 | Docs gap | partly | L's section and 21 checklist lines exist; A and V parts not merged in (rank 2) |

### Builder items (a) 1–14

| # | Item | Now |
|---|---|---|
| a1 | Anatomy polish | fixed (D-083) |
| a2 | Mount and film four animations | fixed |
| a3 | Hero video, particle engine | fixed (D-084) |
| a4 | Demos, light dots, fly-in, scrub | fixed |
| a5 | Missing windows | fixed (calendar to phase 7) |
| a6 | Pipeline text, "0 S", "demo:" | fixed |
| a7 | Code Swarm clean-up | partly (lines through cards) |
| a8 | One seeded build, living state, full size | partly — living state yes; three records, no merged picture |
| a9 | Titles, proxy switch, side list | fixed |
| a10 | Link popover | fixed |
| a11 | Test log by spec number | fixed |
| a12 | PROGRESS, CHECKLIST, decision | partly — L's part only |
| a13 | "Needs an AI" vs No-AI bridges | fixed (`alive/today.png`; filter in `alive/bridges.rs` l. 720–744) |
| a14 | Import as new | partly — Today fixed, Pulse not |

## Privacy and data leaving the Mac

- No real user name, no private path in any of the 46 shots or the film frames I looked at. Names are invented and
  say so ("Mara K. (invented)", "Notes app (invented)", `print.example`). No private path in the logs or reports.
- IMAP is read-only by code; the password goes to the keychain; plain text only on loopback
  (`a_non_loopback_host_never_goes_plain` in `spec17_t01-08_t16_t19.log`). But IMAP is not listed in
  "What can leave this Mac" (rank 5).
- Energy tiles never invent a number (b5 holds in code and picture).
- Council members in the demo are scripted; router scores are invented. Report V says so; the Council window does not.
- I could not watch network traffic. This is a reading of code and pictures, not a proof.

## Shortest path to 7.0 (builders only)

1. One merged build, one record: retake Pulse (hero + Range + energy in one shot), Today, and one anatomy shot.
2. Add A's and V's parts to PROGRESS; tick or annotate the seven open CHECKLIST lines.
3. Fix the Pulse note about the proxy, "in 60 min" for imports, and the agents row in "What can leave this Mac".
4. Add IMAP to "What can leave this Mac".
5. Give the Council demo one answer per sub-question; fix live LATENCY 0.0 S; mark the stamp film as staged on screen.
