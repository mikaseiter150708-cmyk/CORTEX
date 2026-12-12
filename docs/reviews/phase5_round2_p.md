# Phase 5 round 2 — agent P (Pulse, themes, Range, check dates, docs)

Branch `p5/r2-pulse` from main `f9fc374`. Decisions D-097 (Pulse, themes) and D-098 (check dates, Range
labels). No final shots or films: agent S retakes every phase-5 proof from merged main
(`scripts/p5_record.sh` makes the one invented record for Pulse, Range and the check dates). The checks
below were made on a throwaway record (since deleted) with this branch's build.

| Critic item (`phase5_criticA.md`) | What changed | Proof file |
|---|---|---|
| 3 Pulse: overlapping or cut text at 1000 and 1440 px | The page scrolls as a whole (the grid had become a scroll box under the phase-6 hero scene and showed one cut row); hero canvas to a third of the window; tile bodies keep their content height; gauges in the flow; empty 1×1 sentences shown whole | `scripts/pulse_layout_check.mjs` → `docs/logs/phase5/pulse_layout_check.log` (18 tiles, no cut text, no overlap, at 1000 and 1440 px) |
| 3 Pulse: "until the proxy exists…" stale (D-089) | Note now "CORTEX, MCP clients and apps through the proxy" | `crates/cortex-core/src/pulse/tiles.rs` |
| 3 Pulse: weekday letters below empty air | Letters and dots share one grid row per weekday | `PulsePage.test.tsx` "stands every weekday letter on its own row of dots"; layout check `rows: []` |
| 3 Pulse: hover shows no picture | Hover is state (pointer or keyboard on the tile's control); the shot script moves the real mouse and fails without an open hover | `PulsePage.test.tsx` "opens source and calculation for every tile"; layout check `hoverMissing: []`; `scripts/pulse_demo.mjs shots [--hover TILE]` |
| 3 Pulse: tall empty tiles | An empty tile is one row; a 2×2 tile's line fills its body | `PulsePage.test.tsx` "sizes an empty tile to its sentence" |
| 3 Pulse: "0 per min · 50,054 in 60 min" | Imported history is named: "per min · 50,000 imported, 0 new in 60 min" (D-097) | `tests/pulse.rs` (minutely/ingest tests), seen on the throwaway record |
| 3 Pulse: demo numbers without caption | Service flag `demo`; caption "Demo day: the AI numbers are invented sample rows" | `PulsePage.test.tsx` "says so when the AI numbers are a demo day" |
| 3 Pulse tests 1, 3, 4, 8–10, 13, 14, 17, 18, 20 | 17 written (fetch/socket test + real-browser request capture); 4, 14 found by name in the app tests | `docs/logs/phase5/spec12_pulse_tests.log` |
| 8 Themes: half-themed frame | One view transition; the engine re-reads the tokens in the same update; cut with Motion Off and in film mode | `appearance.test.ts` "switches page and canvas in one step"; throwaway film: no frame with a light sidebar beside a dark canvas or the reverse (553 frames) |
| 8 Themes: CRT frame on the sign-in | The real sign-in (record locked) fills the window with the tube. The critic's frame was the hand-over to the app at 3 s (sidebar fading in at 40 %), not the sign-in | `themes.test.ts` "CRT: the tube frame lies over the whole window…"; agent S: take the sign-in with sign-in at start on |
| 8 Themes: Paper and Blueprint brain pale, stem gone | The start film's words and code lines were added light on paper (white on white): now ink "over" the paper; points 30 % larger on Paper and Blueprint (D-062's open item) | `themes.test.ts` (ink blend, `--particle-size`); throwaway sign-in frames in Paper and Blueprint read |
| 8 Themes tests 13 and 15 | Green | `docs/logs/phase5/spec14_themes_tests_13_15.log` |
| 9 Range: "NO PROJECT" seven times | Named once, on its largest box | `range.test.ts` "names entries without a project once" |
| 9 Range: only 8 of 16 fields named | Every field named on its rectangle or in one "+N more" line (treemap, Fields × Time rows) | same test; Fields × Time `more` anchor |
| 9 Transfers: arc labels over each other and the bands | Boxed value labels, placed by the label system without collisions | `layouts.ts` (kind `value`); pictures: agent S |
| 9 Bridges: cut inside a word, capitals, eleventh field unnamed | Names as written, cut between words (app and service); row labels placed before marks | `range.test.ts` "a long bridge name is cut between words"; `range::view` test `a_clipped_label_ends_between_words`; `Labels.tsx` |
| 9 Fields × Time: white markers without key | Key "White line: a bridge between two fields, in its first month" | `range.test.ts` "marks a bridge…" |
| 9 Spec 19 tests 1–7 and 9 | 2 and 9 found or written in vitest by name; 9 now checks all five views (Bridges and Fields × Time were not exactly flat in 2D: fixed) | `docs/logs/phase5/spec19_tests_1-7_9.log` |
| 12 Check dates: "31.03.2027" | House-format text field "31 Mar 2027" | `DirectionsPage.test.tsx`, `model.test.ts` "check-date field in the house format" |
| 12 Check dates: "Holds if" = the prediction again | Claim without hedge and time words + date (D-098) | `predictions::tests::a_suggested_criterion_is_the_claim_without_hedge_or_time_words`; `tests/predictions.rs` t9 |
| 12 Check dates: overdue cards look the same | Red edge and "N days overdue" | `DirectionsPage.test.tsx` "marks an open prediction past its check date" |
| 12 Check dates: lifeline invisible | Whole 200 px drawn, dotted track ahead | same test |
| 12 Check dates: "DID IT HOLD?" over "Did it hold?" | Head "PREDICTION" | `tests/predictions.rs` |
| 12 Check dates: "rec_1", "80 %" | "Open the entry" (id in the tooltip); "80%" | `inbox/model.test.ts`, `DirectionsPage.test.tsx` |
| 14 `⌘5` and the hover path demo-able | `⌘5` opens Pulse (You → `⌘0`, D-097); Pulse hover by real mouse in `pulse_demo.mjs` and the layout check | `Sidebar.test.tsx` "⌘5 opens Pulse" |
| 14 Docs | PROGRESS phase-5 section with test table; CHECKLIST phase 5 brought to spec 10 (two missing lines added); D-062's lost verdict file named as lost | `docs/PROGRESS.md`, `docs/CHECKLIST.md`, `docs/DECISIONS.md` |

Hover path in the canvas views: the box could stand under the lens (seen on Columns); it now goes to
the other side of its point (`overlayBox.test.ts` "the hover box and the lens"). For a demo, the real
mouse or `window.__cortexViz.getState().setHover(<particle index>)` opens it in any view (seen on
Columns with 50,012 entries). ANSWERS, Tables, watermark and searchlight are agent F's.

Mac state during the checks: load average 17–21 (other agents' builds); frame numbers were not taken.
