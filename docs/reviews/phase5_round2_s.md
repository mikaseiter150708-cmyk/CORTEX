# Phase 5 round 2 — agent S (one record, every proof)

Branch `p5/r2-shots`, from main a49cd05 (agents F and P merged). Critic A: `phase5_criticA.md`.

## The record and the build

- **One build:** the debug service and the demo generator of this branch (features `test-unlock`,
  `dev-identity`), built once into main's target folder. Vite on port 5279, the service on 7879.
- **One invented record** in a neutral folder outside the checkout: the demo corpus (50,000 entries of an
  invented person), the check-date seed (`seed_predictions`), spaces and directions (`seed_views`), the
  spaces, kinds and entities a later job would leave (the `answers_reference` enrich tool, now reusing the
  spaces `seed_views` made), the Pulse demo day (marked demo rows; Pulse says so), the fields, bridges and
  transfers of a development record (`/api/range/demo-links`) and fifteen real recalls through
  `/api/recall`. 50,028 entries. No real names or paths, no fixture wording.
- **Stills** wait for `settle()` (no text mid-scramble). Canvas views: `scripts/p5_shots.mjs` on the
  engine clock, 1440 × 900. Pages: `pulse_demo.mjs`, `tables_demo.mjs`, `predictions_demo.mjs` at
  2880 × 1800 (1000-px shots at 2000 × 1800). Every still and a frame sheet of every film were looked at.
- **Films:** `scripts/demo.mjs <name> --skip-boot --record …` (frame-exact), `pulse_demo.mjs film`,
  `tables_demo.mjs film`, `themes_film.mjs` (wall clock, screencast). Load average 14–27 during the films.

## Fixes made here (each with a test)

| Found in | Fix | Test |
|---|---|---|
| Fields × Time on 50,000 entries: "16 fields" while Range said 26; the "+10 more" line was dropped | The sentence counts every field; the line stands below the month labels | `range.test.ts` "with more fields than rows …" |
| Pulse in Full: the "$" of "$1.51" grey (critic finding 2) | A sign before the first digit is not dimmed as a leading zero | `SplitFlap.test.tsx` |
| The phase-6 nightly run (an hour after the service started) stored 60,502 transfers, 60,471 of them 23 generated sentences repeated across fields; Transfers drew a wall of arcs and spec 16 test 1 stalled on it | Two records with the same words are a duplicate, not a transfer; rows of an earlier run for them are removed (record back to 31 transfers). Range stills and films retaken after it | `tests/p6b_range.rs` "a_repeated_sentence_is_no_transfer_and_old_rows_of_it_go" |
| Balance on 50,000 entries nearly black: every bar at the 6 % brightness floor | Floor 22 % (`barAlpha`), the person's white a quarter lower, still no blow-out | `answers.reference.test.ts` "6.8 Balance: a dense bar is dimmed …" |

## Critic items (a) 1–14 → proof

All paths under `docs/screenshots/phase5/` unless they start with `docs/`.

| Item | Proof |
|---|---|
| 1 Record all proofs again on one record state; no scramble | every file under `docs/screenshots/phase5/`, `docs/screenshots/phase5-review-date/`, `docs/videos/phase5/` (this branch) |
| 2 Balance: no blow-out, rows apart, words in labels, swatches | `balance/balance-front.png`, `balance-turned.png`, `docs/videos/phase5/answer-balance.mp4` |
| 3 Pulse at 1000 px, weekday letters, real hover | `pulse/pulse-1000.png`, `pulse-1440.png`, `pulse-hover-source-1440.png`, `pulse-hover-source-1000.png`, `docs/logs/phase5/pulse_layout_check.log` |
| 4 Turned ANSWERS with depth | every `<view>/<view>-turned.png` (cuboids: `columns/`, `bars/`; bands: `stream/`, `waves/`, `flow/`; rings: `chord/`, `clock/`; blocks: `calendar/`); `docs/logs/phase5/spec16_test1_phase5_views.log`, `spec16_test1_phase5_views_round2_s.log` |
| 5 Clock and Chord: labels off the rings, chord reads as chord, watermark 09 §9.18 | `clock/clock-front.png`, `chord/chord-front.png`, `watermark/watermark-wheel.png` |
| 6 Use the canvas: Returns, Seals, Quiet, Bars, Lineage, table forms | `returns/`, `seals/`, `quiet/`, `bars/`, `range/lineage-front.png`, `tables/*-front.png` |
| 7 One number, one colour | `strata/strata-front.png` (19 directions, 4 dead ends) = `directions/directions-front.png`; `range/range-front.png` (14, 26 with the rest) = `range/fieldtime-front.png` (26 fields, "+10 more"); `tables/columns-front.png` (You white, Assistant violet) |
| 8 Theme switch, CRT sign-in, views in themes and palettes | `docs/videos/phase5/themes.mp4`; `themes/crt-signin.png`, `paper-signin.png`, `blueprint-signin.png`; `themes/{paper,blueprint,crt}-stream.png`, `pulse/pulse-{paper,blueprint,crt}.png`, `tables/tables-{paper,blueprint,crt}.png`; `palettes/*.png` (7); `themes/settings-appearance.png` |
| 9 Range labels | `range/range-front.png`, `bridges-front.png`, `transfers-front.png`, `fieldtime-front.png` and their `-turned` |
| 10 No dim frames in morphs | frame sheets of `docs/videos/phase5/answer-columns.mp4`, `answer-seals.mp4`, `answer-directions.mp4` (see "Looked at" below) |
| 11 Tables: separators, own selects, heatmap scale, Bars legend, CSV and PNG exports | `tables/heatmap-front.png`, `bars-front.png`, `saved-and-export.png`; `tables/export-png-2x.png`, `export-png-transparent-on-grey.png`, `export-svg-opened.png`; CSV: `tables/export-csv-needs-touch-id.png` (see "Not done") |
| 12 Check dates | `docs/screenshots/phase5-review-date/due-filter.png` (count and base, overdue red edge, lifeline), `add-direction-with-check-date.png` ("31 Mar 2027", "45%"), `inbox-did-it-hold.png` (prefill "… on or before 31 Mar 2027"), `all-with-check-lines.png`, `due-narrow-1000.png` |
| 13 Fixture wording; 6.10–6.17 on 50,000 entries | `columns/`, `bars/`, `ranks/`, `quiet/`, `strata/`, `seals/`, `origins/`, `directions/` (all on 50,028 entries) |
| 14 PROGRESS, CHECKLIST, hover path, `⌘5` | `docs/PROGRESS.md`, `docs/CHECKLIST.md` (phase 5); `hover/hover-{columns,stream,chord,calendar,range}.png`; `pulse/cmd5-before-brain.png` → `cmd5-after-pulse.png` |

## Critic findings 1–12 → proof

| Finding | Proof |
|---|---|
| 1 Proofs older than the code | all retaken (item 1) |
| 2 Shots mid-animation | `settle()` before every still; the "$" fix above |
| 3 ANSWERS look | the 17 view folders, front and turned |
| 4 Numbers and words | item 7; Balance key "You · AI · Tools · Others", Origins "AI words" |
| 5 Motion | `docs/videos/phase5/answer-*.mp4` |
| 6 Table builder | `tables/` |
| 7 Themes and palettes | item 8 |
| 8 Pulse | `pulse/`, `docs/videos/phase5/pulse.mp4` |
| 9 Range views | `range/`, `docs/videos/phase5/range-*.mp4` |
| 10 Check dates | item 12 |
| 11 Staged states and privacy | one invented record, Pulse says "Demo day"; no real name or path in any picture |
| 12 Docs | `docs/PROGRESS.md`, `docs/CHECKLIST.md`; D-062's lost verdict file named by agent P |

## Looked at, and what the pictures still show

Every still was read at full size; every film was looked at as a sheet of 12 frames (sheets deleted).

- **Films (35):** `answer-<view>.mp4` for the 17 ANSWERS (brain → view, the turn with depth, back to the
  front; 6.10–6.17 then morph on to Clusters), `answer-columns-calm`, `answer-flow.calm`, `answer-flow.off`,
  `answer-seals-off`, `searchlight`, `watermark`, `range-{range,bridges,fieldtime,transfers,lineage,bubbles}`,
  `range-bridges-calm`, `range-range-off`, `range-tour-sunset`, `pulse`, `tables`, `themes`. Three films
  (Balance, Ranks, Quiet) were taken again after a page reload had cut into them.
- **Morph light (item 10), measured** as the mean brightness of the canvas per frame: Columns → Clusters
  29.3 → 25.0 in one frame, then up to 29.9 and down to the Clusters level 24.7; brain → Seals 24.6 → 18.3
  over 18 frames (Seals is a darker picture), Seals → Clusters 18.6 → 17.4 → 24.2. No frame goes near
  black. Brain → Balance and brain → Lineage pass through a few dim frames because both pictures are
  sparse.
- **Theme switch (item 8), measured:** sidebar and canvas brightness per frame of `themes.mp4`; in 0 of
  578 frames is one light while the other is dark. Each switch is a cut in one frame.
- **Spec 16 test 1** rerun on this record after the transfers fix: 28 of 28 views (17 ANSWERS, 5 Range, 6 table forms), load average 6–8 — `docs/logs/phase5/spec16_test1_phase5_views_round2_s.log`. Before the fix it stalled on Transfers (60,502 arcs).

What the pictures still show (not fixed here; for the critic and the owner):
- **Waves** names the Praise line (3 entries) as the one with phases: 09 §6.9 reports the kind with the
  highest autocorrelation peak, whatever its size. A minimum size would change the spec rule.
- **Strata** says "grew from 5,788 entries in Mar 2026 to 3 in Dec 2026": the spec sentence says "grew"
  even when the last (partial) month is smaller.
- **Lineage** is still sparse, nearly empty boxes with cut capital titles, and the morph into it passes
  dim frames. Not in any round-2 brief (critic item 6 named it).
- **Flow:** project labels sit on the ribbons (critic finding 3, not in round 2).
- **Search results** of the demo corpus repeat the same generated sentence many times (the corpus's own
  text), so the result list beside the searchlight looks repetitive.
- **The record changed once while shooting:** the phase-6 nightly run (an hour after the service
  started) added 100 "duplicate times" cards and new bridges. The Review badge reads 3 in the earlier
  pictures and 103 in the later ones (Balance stills, the Range stills and films, Pulse, table and theme
  films); the Range stills and films were all retaken after it, so they agree with each other.
- **Origins** shows an empty "Quoted 0" row on this record.

## Not done, and why

- **CSV export file:** `POST /api/tables/export` needs Touch ID in the signed app (D-069); a browser on the
  debug service cannot confirm it, and the gate must not be bypassed. The picture shows the gate; the CSV
  path is covered by `TablesPage.test.tsx`.
- **Pulse tiles with graphics do not turn** (the list line "Alle Ansichten drehbar" names them). Not built
  in this round; the CHECKLIST line stays open.
- **Memory growth** stays empty on this record (no notes, lessons or facts exist; no route makes them
  without a model).

## Test results (this branch, 2026-12-12)

| Check | Result |
|---|---|
| `npx tsc --noEmit`, `npx eslint . --max-warnings 0`, `npx prettier --check .` | clean |
| `npx vitest run` | 89 files, 772 of 772 (769 on main + 3 new) |
| Spec 16 test 1, `scripts/p5_turn_test.mjs` | 28 of 28 views, load 6–8 |
| `cargo fmt --all -- --check`; clippy `-p cortex-core --all-features --tests -D warnings` | clean |
| `cargo test -p cortex-core --all-features --no-fail-fast` | 72 suites: 1,075 passed, 0 failed, 9 ignored |
| `scripts/forbidden.sh`, `check_doc_links.py`, `check_docs_private.sh`; `check_no_test_unlock.sh` on main's release binary (no service code changed besides `range_detect`) | clean |
| Symlinks tracked | none |
