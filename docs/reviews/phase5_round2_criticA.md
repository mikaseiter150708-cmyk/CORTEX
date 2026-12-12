# Phase 5 "Answers" — critic A, round 2

Date: 2026-12-12. Branch: main (bf32d4a). I built nothing, ran no service and called no AI.
I read spec 10 (phase 5) and the parts of 08, 09, 12, 14, 16, 19 and 24 it points to, my round-1 file,
the round-2 reports of agents F, P and S, D-095 to D-098, and the phase-5 parts of PROGRESS and CHECKLIST.
I opened all 109 stills under `docs/screenshots/phase5/` and `docs/screenshots/phase5-review-date/`.
Most I read one by one at full size. The turned table forms, three Pulse theme variants, the exports and
the turned Range views I read as 2 × 2 sheets at half size. I made a 12-frame sheet of each of the 35
films, measured the canvas brightness per frame in seven films, read the seven logs and searched the code
for claims a picture cannot prove. Frame sheets were in `/private/tmp/critic5r2/` and are deleted.

## Verdict

| | Round 1 | Round 2 |
|---|---|---|
| Overall, as the material stands | 6.3 | **7.3** |
| Overall, owner-only items waived | — | **7.6** |

The owner's line (7.0) is met in both readings. The phase pass line (8) is not.

Every proof now comes from one build and one invented record. The stills are settled, and the films agree
with them. Most round-1 defects are fixed and can be seen in the pictures. What holds the phase back now:
one list line that is not built (Pulse tiles do not turn), a few new wrong or odd sentences and numbers,
two morphs that still go black, and smaller label and layout faults.

Waived for the second score, as the brief says: the CSV export behind Touch ID, a look with the owner's
own record, frame rates on an M1, and the Tables look.

## Scores per area

| Area | R1 | R2 | One line |
|---|---|---|---|
| Check dates (spec 24) | 8.0 | 8.8 | Every round-1 defect fixed. The inbox does not mark the overdue card. |
| ANSWERS, look (17 views) | 6.3 | 7.4 | Balance, Chord, Clock, Calendar, Returns, Seals, Quiet fixed. Waves labels sit one band low. |
| ANSWERS, motion | 6.0 | 7.3 | One build, real depth when turned. Returns and Lineage still pass near-black frames. |
| Plain-text questions and answers | 7.0 | 7.2 | Round-1 faults fixed. New odd sentences in Strata, Waves and Bubbles. |
| Table builder, Saved Tables, export | 7.5 | 8.3 | Separators, own selects, heatmap scale, PNG and SVG files. CSV waived. |
| Themes (8) and palettes (7) | 6.5 | 7.8 | Clean switch, CRT sign-in, views in themes and palettes. Paper and Blueprint look alike. |
| Watermark, hover path, searchlight | 4.5 | 6.6 | Watermark as 09 §9.18. The hover line shows in 2 of 5 stills, and is short there. |
| All views rotatable with depth (16) | 5.5 | 6.8 | ANSWERS, Range and tables get depth. Pulse tiles do not turn. |
| Pulse | 6.0 | 7.6 | No cut text at 1000 or 1440, a real hover, a demo caption. Wall mode cuts the second row. |
| Range views (19) | 5.5 | 7.0 | Labels fixed. Lineage stays sparse. The treemap shows 23 of 26 fields. |
| Docs and proof hygiene | 4.5 | 8.2 | PROGRESS and CHECKLIST are honest, logs are committed, one record. |

## What moved

- **One build, one record, settled stills.** 144 proof files come from round-2 commits (`c74890c`,
  `53798f2`, `1735bba`). No still shows scrambled text. Every page says DEMO CORPUS, and Pulse says
  "Demo day: the AI numbers are invented sample rows".
- **Depth when turned.** `flatDepth` in `app/src/canvas/engine/camera/Camera.ts` scales z from 0 to 1
  between two tilt angles, so the front view is exactly flat. The turned stills show cuboids (`columns/`,
  `bars/`, `tables/*-turned.png`), rings (`chord/chord-turned.png`), bands (`waves/waves-turned.png`) and
  blocks (`calendar/calendar-turned.png`). Spec 16 test 1: 28 of 28 views, logged twice.
- **The weak views are readable now.** Balance has no blow-out, its rows are apart and its labels count
  words. Chord reads as a chord, not a disc. Clock has a key beside the dial. Calendar cells are sharp
  and have a colour key. Returns, Seals and Quiet use the canvas.
- **One number, one colour.** Strata says 19 directions and 4 dead ends; Directions shows 19 and 4.
  Range says "14 fields (26 with …)"; Fields × Time says 26 and adds "+10 more". Tables colour You white
  and the Assistant violet. The Clusters end frame now names Building as the largest group.
- **Pulse.** `pulse/pulse-1000.png` has no overlap. Weekday letters stand on their rows. The hover shows
  its source and calculation (`pulse-hover-source-1440.png`). `⌘5` is shown as a key press
  (`cmd5-before-brain.png` → `cmd5-after-pulse.png`). The layout check and spec 12 tests are logged.
- **Themes.** Stream, Pulse and a table appear in Paper, Blueprint and CRT, and each palette has one view.
  The CRT tube covers the whole sign-in window. The Paper and Blueprint brains are dark ink with a visible
  stem.
- **Check dates.** "31 Mar 2027" in the house format. The "Holds if" prefill is a real criterion. Overdue
  cards get a red edge and "2 days overdue". The lifeline is drawn in full. The inbox head says
  PREDICTION. Percents are written "80%".
- **Range.** "No project" appears once. Bridge names keep their capitals and are cut between words.
  Fields × Time has a key for the white line. Transfers dropped from 60,502 to 31 after the duplicate rule
  (`same_words` in `crates/cortex-core/src/range_detect.rs`, test `a_repeated_sentence_is_no_transfer…`).
- **Docs.** The PROGRESS phase-5 section has a test table. The CHECKLIST leaves the two lines that are
  really open unticked (CSV, Pulse tiles). All seven logs are in `docs/logs/phase5/`.

## What still holds it back, ranked

1. **A list line is not built: Pulse tiles with graphics do not turn.** Spec 10 names them under
   "Alle Ansichten drehbar". This is not an owner item. The CHECKLIST says so honestly.
2. **New wrong or odd answers.**
   - Strata: "Your record grew from 5,788 entries in Mar 2026 to 3 in Dec 2026." Calling a fall to 3
     "grew" is wrong (`strata/strata-front.png`).
   - Waves: "the Praise line comes in phases about every 86 days" — a line with 3 entries
     (`waves/waves-front.png`).
   - Bubbles: "27 themes … 2,956 entries are not in a space". The bubbles are fields, but 2,956 is the
     spaces count; the field count without a field is 80 (`range/bubbles-2d.png`).
   - Range: 14 named fields plus "+9 more" make 23. The sentence says 26. Career, Marketing and
     Architecture appear nowhere in the treemap (`range/range-front.png` against `fieldtime-front.png`).
   - Pulse shows three totals with no word on why: Entries 50,028, Ledger 50,022, "50,016 imported".
     Its ledger line "today · #50,039 at 07:54:25 · 3 Dec 2026 sealed" is hard to parse.
3. **Two morphs still go dark.** Measured mean luma of the canvas (16.6 = black): brain → Returns sits at
   16.6 for about 0.6 s, and brain → Lineage does the same, before the sparse view arrives
   (`answer-returns.mp4` 0.7–1.3 s, `range-lineage.mp4` 0.8–1.4 s, `range-tour-sunset.mp4`). D-061 says a
   morph never goes dark. Agent S named Lineage but not Returns.
4. **Labels do not stand by their marks.**
   - Waves front: each label of the top three bands sits one band too low. "Answer 22,077" stands beside
     the green Question band (`waves/waves-front.png`).
   - Stream front leaves out the Home label. Quiet front leaves out the Medical label. Both come back
     when turned.
   - When views are turned, axes stay on the back plane while marks gain depth. Quiet's spheres no longer
     line up with their log axis, the Columns running total rises past its own "50,028 in all" mark, and
     the Clock's hour ring loses its centre.
   - Turned Fields × Time puts the white-line key across the data. Turned Transfers and Range let labels
     collide ("LITERATURE → BUSINESS" over "BUSINESS 1,358"; "RESEARCH" over "HARBOR").
5. **The hover path is barely shown.** 09 §1.11 asks for a 1-px line from the point to the box. It is
   visible but short, not reaching the box, in `hover-calendar.png` and `hover-range.png`. It is not
   visible in `hover-columns.png`, `hover-stream.png` or `hover-chord.png`. No test checks the line.
6. **The searchlight stills hide the chart.** In all five `searchlight/*.png` the result list covers the
   right half and the chart slides under the lens; Calendar loses March and April, Range loses Software.
   All 26 listed results are the same generated sentence.
7. **Pulse wall mode cuts its second row in half** ("2 agents", "50,022" cut through the glyphs,
   `pulse/pulse-wall-1440.png` and the film). The layout check covers 1000 and 1440 px, not the wall.
8. **Lineage stays thin.** Five nearly empty boxes, capital titles cut inside words, two nodes named
   "LET'S PAUSE HERE. WHAT IS STI…" (`range/lineage-front.png`).
9. **The Wheel does not use the category colours.** Building is violet and Writing pink there; the footer
   says the opposite. Business is white, Medical green, "Not in a space" violet
   (`watermark/watermark-wheel.png`, `watermark.mp4`). This breaks D-096 ("colours by category
   everywhere") in a phase-5 proof.
10. **Smaller ones.** Eight groups share about five hues (Writing and Home both violet; Building and
    Money both pink), most visible in Clock and Waves. Paper and Blueprint look nearly the same on a view.
    The Bars legend ("one slice per month … then Apr 2026") cannot name a slice. The Brain view says
    "7 sources" while Tables say "6 sources". Origins keeps a legend (Kept, Revised, Followed, Rejected)
    for data it does not have.

## Checklist of round-1 items

### List lines (spec 10, phase 5)

| # | Line | R2 status | Proof |
|---|---|---|---|
| 1 | Check dates | fixed | `phase5-review-date/*.png`; `tests/predictions.rs` t1–t10 |
| 2 | All 17 ANSWERS | fixed, look mostly good | `<view>/<view>-front.png`, `-turned.png`; `answer-*.mp4` |
| 3 | Plain-text Q and A | partly (new odd sentences, rank 2) | every still; `spec09_answers_against_sql_references.log` |
| 4 | Table builder, six forms, Saved Tables, CSV/PNG/SVG | fixed (CSV waived) | `tables/*`; `export-csv-needs-touch-id.png` |
| 5 | Themes and palettes | fixed | `themes/*`, `palettes/*` (7), `pulse/pulse-{paper,blueprint,crt}.png`, `tables/tables-*.png` |
| 6 | Watermark, hover path, searchlight in all views | partly | `chord/`, `clock/`, `watermark/`; `hover/` (line weak); `searchlight/` (5 views) |
| 7 | All views rotatable with depth | partly (Pulse tiles) | `*-turned.png`; `spec16_test1_phase5_views_round2_s.log` |
| 8 | Pulse view, `⌘5`, hero, grid, ticker, wall | fixed (wall cuts a row) | `pulse/cmd5-*.png`, `pulse-1440.png`, `pulse-wall-1440.png` |
| 9 | Pulse tiles, source in hover | fixed | `pulse-hover-source-1440.png`, `-1000.png`; `pulse_layout_check.log` |
| 10 | `pulse_minutely`, `cortex pulse`, `usage_summary` | fixed | `spec12_pulse_tests.log` |
| 11 | Theme Blueprint | fixed | `themes/blueprint-*.png`; `spec14_themes_tests_13_15.log` |
| 12 | Theme CRT | fixed | `themes/crt-*.png`, `pulse-crt.png`, `tables-crt.png` |
| 13 | Range views, fields, bubbles | partly (Lineage, 23 of 26 fields) | `range/*`, `range-*.mp4` |
| A | Numbers against SQL | fixed | `spec09_answers_against_sql_references.log` |
| A | Critic ≥ 8 | not met | this file |
| A | Spec 19 tests 1–7, 9 | fixed | `spec19_tests_1-7_9.log` |
| A | Pulse tests 1, 3, 4, 8–10, 13, 14, 17, 18, 20 | fixed | `spec12_pulse_tests.log` (test 1: 132 ms cold) |
| A | Themes tests 13 and 15 | fixed | `spec14_themes_tests_13_15.log` |
| A | Spec 16 test 1 for all views | fixed for ANSWERS, Range, tables | 28 of 28 in both spec 16 logs; Pulse tiles not in it |

### Findings 1–12

| # | Finding | R2 status | Proof |
|---|---|---|---|
| 1 | Proofs older than the code | fixed | git log of the proof folders: only round-2 commits |
| 2 | Shots mid-animation | fixed | no scramble in any still; the Pulse "$" is white |
| 3 | ANSWERS look | mostly fixed | Balance, Chord, Clock, Calendar, Returns, Seals, Quiet, Columns, Directions fixed; Flow labels unchanged; Waves label offset is new |
| 4 | Numbers and words | partly | round-1 items fixed; new items in rank 2 |
| 5 | Motion | mostly fixed | depth turning in every film; Columns, Seals, Directions no dip; Returns and Lineage dark |
| 6 | Table builder | fixed | `tables/table-front.png` (21,519), selects, scale, Bars key, exports |
| 7 | Themes and palettes | fixed | `themes.mp4` (one-frame cuts, as S measured), `themes/crt-signin.png` |
| 8 | Pulse | mostly fixed | wall-mode cut and three totals remain |
| 9 | Range views | partly | labels fixed; Lineage, field count, turned collisions remain |
| 10 | Check dates | fixed | date, prefill, overdue edge, lifeline, PREDICTION head, "Open the entry", "80%" |
| 11 | Staged states and privacy | fixed | DEMO CORPUS badge, Pulse demo caption; no real name or private path in any still, frame, log or phase-5 doc I searched |
| 12 | Docs | fixed | `docs/PROGRESS.md`, `docs/CHECKLIST.md`, D-062's lost file named |

### (a) items 1–14

| # | Item | R2 status | Proof |
|---|---|---|---|
| 1 | Retake all proofs on one record, no scramble | fixed, one exception | the record changed once (Review badge 3 → 103, disclosed by S). S says all Range stills were retaken after that, but `range/bubbles-2d.png` and `bubbles-3d-turned.png` still show 3 |
| 2 | Balance | fixed | `balance/balance-front.png` |
| 3 | Pulse at 1000, weekdays, hover | fixed | `pulse/pulse-1000.png`, `pulse-hover-source-*.png` |
| 4 | Depth when turned | fixed for ANSWERS, Range, tables | `*-turned.png`; Pulse tiles open |
| 5 | Clock and Chord, watermark | fixed | `clock/clock-front.png`, `chord/chord-front.png`; CSS `125cqh`, `translate(-18cqw, 18cqw)` |
| 6 | Use the canvas | partly | Returns, Seals, Quiet, Bars, table forms fixed; Lineage not |
| 7 | One number, one colour | partly | Strata = Directions, Range = Fields × Time, speaker colours fixed; Wheel colours, 23 of 26 fields, 6 vs 7 sources, three Pulse totals |
| 8 | Theme switch, CRT sign-in, views in themes and palettes | fixed | `themes.mp4`, `themes/*`, `palettes/*` |
| 9 | Range labels | partly | front views fixed; Transfers arcs still cross their labels; turned collisions; Lineage titles |
| 10 | Dim frames in morphs | partly | Columns, Seals, Directions fixed; Returns, Lineage dark |
| 11 | Tables details and exports | fixed (CSV waived) | `tables/heatmap-front.png`, `bars-front.png`, `export-*.png` |
| 12 | Spec 24 details | fixed | `phase5-review-date/*.png` |
| 13 | Fixture wording; 6.10–6.17 on 50,000 | fixed | 50,028 entries in every view; demo text plain, though repetitive |
| 14 | PROGRESS, CHECKLIST, hover path, `⌘5` | mostly fixed | docs and `⌘5` fixed; hover line weak (rank 5) |

### (b) items from round 1

Decided by the main session: real depth (built), the 09 §9.18 watermark (built), solid Tables marks
(kept, owner later), the Pulse hero (phase 6). Still open for the owner: a look with his own record, and
whether to accept below 8.

## New defects (not in round 1)

1. Waves front: band labels shifted one band down for the top three bands.
2. Stream front leaves out the Home label; Quiet front leaves out the Medical label.
3. Strata sentence "grew from 5,788 … to 3".
4. Bubbles sentence mixes fields with the spaces count.
5. Range treemap shows 23 of 26 fields; the sentence and Fields × Time say 26.
6. Turned views: axes and marks part at depth (Quiet, Columns running total, Clock hour ring).
7. Turned Fields × Time: the key lies across the data. Turned Transfers and Range: label collisions.
8. Pulse wall mode cuts the second row of tiles.
9. Wheel colours differ from the category colours of the footer.
10. Searchlight stills: the chart is half hidden under the lens and the list.
11. The Pulse film shows 22,804 tokens and 16 recalls; the stills show 21,520 and 15. These are live
    numbers, likely changed by the shot script's own recall, but no caption says so.
12. The cleanup SQL of the duplicate rule compares `lower(trim(text))`, while `same_words` also folds
    inner spacing. Old rows that differ only in inner spaces are kept. This is minor and has no visible
    effect.

## What cannot be judged

Frame rates on an M1 (waived). The CSV file (waived). The owner's own record (waived). VoiceOver.
Searchlight and hover path in views that are not pictured; no test covers "in all views".
