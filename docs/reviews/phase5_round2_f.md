# Phase 5 round 2 — agent F (ANSWERS and Tables)

Branch `p5/r2-answers`, from main f9fc374. Decisions D-095 and D-096. Critic A: `phase5_criticA.md`.

This agent took **no final shots or films** (brief: agent S retakes every phase-5 proof from merged main).
The checks below are tests and logs; the pictures named in the last column were looked at by this agent
as throwaway checks on an invented demo record and were deleted afterwards. Agent S must show each line
in a picture.

| Critic item | What changed | Proof |
|---|---|---|
| 2 Balance: white blow-out, rows melt, labels count entries, no swatches | Rows share the free height with air between them (bar = half its row); a dense bar is dimmed to a reference density (the person's white a little more); row labels count **words**, the unit of the bars; a key with swatches for You, AI, Tools, Others | `answers.reference.test.ts` (sentence vs SQL); throwaway shot: rows apart, no white blob |
| 4 Turned ANSWERS flat | The camera scales world z by the tilt (`Camera.flatPlane`, `flatDepth`): front view exactly flat, depth grows in from 2° to 22°. Layouts carry real depth: Stream/Waves bands, Chord/Clock rings 0.4 thick, Columns/Bars cuboids, Calendar blocks. The Calendar's smear came from depth seen through the 35° lens; it is gone at the front | `engine/camera/flat.test.ts`; `answers.reference.test.ts` and `answersB.test.ts` (depth in 3D, none in 2D); `docs/logs/phase5/spec16_test1_phase5_views.log` |
| 5 Clock labels on the rings | Ring names stand in a key beside the dial, away from the busiest slot, inner ring first | `labels.test.tsx` (subject highlighted in the key) |
| 5 Chord reads as a disc | A ribbon's ends take half the arc span its pair holds, centred: ribbons narrow to the centre and read as chords | throwaway shot: bow-tie ribbon between You and AI |
| 5 Watermark small and centred | 09 §9.18: "cortex" at 0.9 × canvas height, moved left and down by 18 % of the width, cut off, 6 % white (D-095) | `overlays.test.tsx` (rule as on disk) |
| 6 Returns, Seals, Quiet, Bars, Lineage, table forms use a small part of the canvas | Returns rows up to 0.42 high (fills ~1.9 of height); Bars pitch grows with fewer rows; Quiet's time axis spans only the decades it needs; Seals over ≤ 20 weeks as weeks × weekdays; table/heatmap/dots rows grow to use the page and stand centred. **Lineage not changed** (Range views are agent P's; its box layout was not touched here) | `answersB.test.ts` (Quiet), `tables/scene.test.ts` ("a few rows use the page") |
| 7 Strata 7 vs Directions 8 | Strata says "7 of 8 directions and 2 of 3 dead ends have an entry here; the rest have none yet" (D-096) | `answersB.test.ts` 6.14 (against refs.json) |
| 7 Range 15 vs Fields × Time 16 | Range: "You think across 15 fields (16 with the ones you touch only now and then)" | `range.test.ts` plain words |
| 7 Speaker colours in Tables | You white, Assistant violet, Tools a violet tint (D-061); "nothing" groups grey | `tables/scene.test.ts` |
| 7 Clusters colours and doubled sentence | Clusters and their rings take the category colours of the lens footer; the hero is the largest real group; "N entries are not in a space" only when N > 0 | `labels.test.tsx` (Clusters: colours from `categoryColour`, hero never "Not in a space") |
| 7 Kinds: plan, error, answer three pinks | Kinds coloured by name in a fixed order (answer violet, question green, idea magenta, plan pale, error pink …) | `colour.ts` (`KIND_ORDER`) |
| 10 Dim frames in morphs; haze brain → view | Light in flight: alpha × (1 + 0.8 sin πa) while a particle morphs (WebGL, WebGPU, CPU reference); axis labels wait for the landing like all labels (Seals' fingerprints no longer stand on an empty canvas). Measured mean brightness of the canvas, brain → Flow, 0.1 s steps: before 24.0 → 21.5 (dip) → 26.6; after 24.3 → 24.2 → 26.5 (no dip). Brain → Directions dip 20.1 → 21.9. Charts drift a quarter as much at rest | probe numbers above (throwaway frames); `labels.test.tsx` |
| 11 Tables: raw numbers, native selects, cut placeholder and name, no heatmap scale, no Bars legend | Counts "21,491" in the panel (`listCount`); own select style (no system chrome, chevron in the text colour); placeholder "Table name"; saved names wrap to two lines; a heatmap scale (0 … max, "entries per cell"); a key for the time slices of stacked Bars; across legends coloured by category; table cap 64 px rows, heatmap and dots up to 96 px | `tables/scene.test.ts` (5 new tests); throwaway shots of all six forms |
| 13 Fixture wording | The answers fixture writes plain invented sentences ("Moved the sync check after the long pause."), ideas worded like a person's ("What if the sync runs only on Wi-Fi"), real dead ends; fixtures regenerated, every SQL reference unchanged; the searchlight demo searches "sync" | `crates/cortex/src/tests/answers_b_fixture.rs`, `app/src/canvas/answers/fixture/*` |
| 13 Views 6.10–6.17 on the 50,000 record | Checked on an invented 50,016-entry demo record (with seeded spaces and directions): all eight draw, depth and turning pass | `docs/logs/phase5/spec16_test1_phase5_views.log` |
| 13 Sentences ≤ 2, no `”.` | Lifelines two sentences; Bridges and Lineage quote a title's first sentence only, never ending in `”.` | `range.test.ts`, `answers.unit.test.ts` |
| 13 "Answer" vs "answers", "Machine" vs "the AI" | Waves names its line as labelled ("the Answer line is steady"); Origins lane "AI words" | `answers.unit.test.ts` |
| 13 Mono zero reads as 8 | Label counts in tabular Inter (plain zero); fingerprints stay mono (D-096) | `overlays.test.tsx` |
| Acceptance: numbers against SQL | Logged | `docs/logs/phase5/spec09_answers_against_sql_references.log` |
| Acceptance: spec 16 test 1 | 17 ANSWERS, 5 Range views, 6 table forms; table stage now orbits on a trackpad swipe | `docs/logs/phase5/spec16_test1_phase5_views.log` |

## Not done here

- **Pulse tiles with graphics are not rotatable** (the phase line names them under "Alle Ansichten
  drehbar"). Pulse is agent P's area; spec 16 test 1 above covers ANSWERS, Range and the table builder only.
- Lineage's six near-empty boxes (item 6) and the Range label collisions (item 9) belong to agent P.
- Flow's project labels on the ribbons and the Calendar answer "270 days, longest run 270" (critic
  finding 3) were not in this brief and are unchanged.
- No picture or film proves any line yet: agent S retakes them from merged main.

## Notes for agent S

- Set a form only after the start has settled (about 6 s on the film clock): a form set in the first
  2 s keeps the brain's camera (seen in checks; not changed here).
- A record needs fields for the Range views (`POST /api/range/demo-links` on a development record) and
  spaces and directions for Stream/Strata/Directions (`cortex-core` example `seed_views`).

## Test results (this branch, 2026-12-12)

| Check | Result |
|---|---|
| `npx tsc --noEmit`, `npx eslint . --max-warnings 0`, `npx prettier --check .` | clean |
| `npx vitest run` | 88 files, 752 of 752 passed |
| Spec 16 test 1, `scripts/p5_turn_test.mjs` | 28 of 28 views (load average 15–18 during the run) |
| Rust `cortex-core --test answers_reference` | 2 passed, 1 ignored (development tool) |
| Rust `cortex answers_b_api::fixture` | 3 passed, 1 ignored (writes a record folder) |
| `cargo fmt --all -- --check`, `scripts/forbidden.sh` | clean |
| `scripts/check_no_test_unlock.sh` | run on main's release binary (this branch changes no Rust outside one test module) |
| clippy `-p cortex --all-features --tests -D warnings` | **blocked** by a lint in `cortex-core/src/notebooks/studio.rs:585` (items after statements), not touched here and present on main |
| Rust `cargo test -p cortex --no-fail-fast` (test-unlock, dev-identity) | 189 passed, 15 failed, 5 ignored. The 4 `hooks_api` failures are the known load flakes: alone 13 of 13 pass. The 11 `builtin_tests` need `target/debug/cortex-llm`, which this branch did not build (llama.cpp; disk and load rules); nothing they cover was changed |
