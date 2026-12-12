# Phase 5 "Answers" — critic A

Date: 2026-12-06. Branch: main (a149708). I built nothing and ran nothing.
I read the specs, the decisions (D-061, D-062, D-076), the docs, 60+ screenshots and frames of all 36 films.
Frame sheets and crops are in `/private/tmp/critic5/`.

## Verdict

**Overall: 6.3 / 10. Not a pass (needs 8). Below the owner's line (7).**

The work is broad and mostly honest. The numbers I could add up agree. Spec 24 and the table builder are good.
But many proofs are older than the rework they are meant to prove, several views are small, empty or overexposed,
Pulse breaks at 1000 px, and three list lines have no proof at all.

## Scores per area

| Area | Score | One line |
|---|---|---|
| Check dates for hypotheses (spec 24) | 8.0 | Clear, honest count with its base. Small wording and format defects. |
| ANSWERS, look (17 views) | 6.3 | Six good views, six weak ones, five in between. |
| ANSWERS, motion | 6.0 | Morphs work. Nine films are from before the rework. Dim frames remain. |
| Plain-text questions and answers | 7.0 | Sentences match the pictures. Some clumsy or too long. |
| Table builder, Saved Tables, export | 7.5 | Six forms, real depth when turned. Raw numbers and native controls. |
| Themes (8) and palettes (7) | 6.5 | All exist. Shown on three screens only. The switch shows a half-themed frame. |
| Watermark, hover path, searchlight | 4.5 | Old proofs. No proof of the hover path. Searchlight on one view only. |
| All views rotatable with depth (16) | 5.5 | Tables get depth. ANSWERS turn as flat sheets. |
| Pulse | 6.0 | Fine at 1440. Overlapping text at 1000. No hover proof. Half the page is empty. |
| Range views (19) | 5.5 | All five exist. Shots are pre-merge, two show scrambled text, labels collide. |
| Docs and proof hygiene | 4.5 | PROGRESS has no entry for most of the phase. CHECKLIST is unticked and two lines short. |

## The list, line by line

| # | Line (spec 10, 168–181) | State | Proof |
|---|---|---|---|
| 1 | Check dates for hypotheses | present | `docs/screenshots/phase5-review-date/*.png`; `crates/cortex-core/tests/predictions.rs` (t1–t10 exist) |
| 2 | All 17 ANSWERS | present, quality mixed | `docs/screenshots/phase5/<view>/`, `docs/videos/phase5/answer-*.mp4` |
| 3 | Plain-text question and answer per view | present | every screenshot shows both; `answers_reference.rs`, `answersB.test.ts` |
| 4 | Table builder, six forms, Saved Tables, CSV/PNG/SVG | partly | six forms and Saved Tables shown; only the SVG export is visible (`tables/saved-and-export.png`) |
| 5 | Themes (6) and palettes (7) | partly | `themes/crt-settings-appearance.png` shows 8 + 7; no view in any palette but Default except Range/Sunset |
| 6 | Watermark, hover path, searchlight in all views | partly | watermark: Chord, Clock, Wheel; searchlight: Strata only; hover path: no proof found |
| 7 | All views rotatable, depth on tilt | partly | Tables yes (`tables/*-turned.png`); ANSWERS flat (`answer-columns.mp4` 5.6 s); Pulse tiles: no proof |
| 8 | Pulse view, sidebar, hero band, grid, ticker, wall | present | `pulse/pulse-1440.png`, `pulse-wall-1440.png`; `⌘5` not visible in any picture |
| 9 | Pulse tiles from local data, source in hover | partly | all 15 tiles shown; `pulse-hover-source.png` shows **no hover** |
| 10 | `pulse_minutely`, `cortex pulse`, MCP `usage_summary` | present (code and tests) | `V0007__pulse.sql`, `tests/pulse.rs` (minutely job, 13 months, CLI = JSON, usage_summary) |
| 11 | Theme Blueprint | present | `themes/blueprint-*.png` |
| 12 | Theme CRT | present | `themes/crt-*.png`; flicker cannot be judged from stills |
| 13 | Range views, fields, bubbles | partly | `range/*.png`, `range-*.mp4`; shots are from the branch before the merge |
| A | Acceptance: numbers checked against SQL | tests exist | I cannot see that they ran. No test log is in the repo. |
| A | Critic ≥ 8 | **not met** | this file |
| A | Spec 19 tests 1–7, 9 | partly visible | `tests/range.rs` has 1, 3, 4, 5, 6, 7; its header says 2 and 9 are in vitest; I did not find them by name |
| A | Pulse tests 1, 3, 4, 8–10, 13, 14, 17, 18, 20 | partly visible | `tests/pulse.rs` covers 1, 3, 8, 9, 10, 13, 18, 20 by name; 4, 14, 17 not found there |
| A | Themes tests 13 and 15 | exist | `app/src/design/themes.test.ts` lines 153, 300, 312 |
| A | Spec 16 test 1 for all views | partly | `tables/scene.test.ts`, `answersB.test.ts:97` claims cuboids; the film does not show them |

## Findings

### 1. Proofs older than the code they prove

- The films of 6.1–6.9 (`answer-stream|flow|chord|clock|calendar|returns|lifelines|balance|waves.mp4`, 4 Dec 01:06) are from before D-061.
  They show capital labels without swatches and other colours than the screenshots (Stream: Building is violet in the film at 4 s, magenta in `stream/stream-2d.png`).
  The commit message says so itself ("films of 6.10–6.17 after the polish"). The motion of nine views after the rework is unproven.
- All Range pictures and films (4 Dec 02:16) are from the branch. The sidebar there has no Pulse entry and says "Numbers LATER" (`range/range-front.png`). The D-061 label system is not in them.
- `searchlight/answer-searchlight-full-6.50.png` and `watermark/answer-watermark-full-4.50.png` (00:37) show a sidebar with everything "LATER".
  The watermark shot counts "1,365 entries" on top and "0 / 1,338" in the lens.
- `themes/*`, `tables/lens-saved-tables.png`: the footer says "Not in a space 50,000". The ANSWERS shots of the same 50,000 record show seven spaces. Two different record states are mixed.

### 2. Screenshots caught in the middle of an animation

- `range/sunset-range.png`: question and answer are scramble noise ("When wew B b2q<p1", "Softw<r* bm2 83y4spj…"). The file is named Range but shows a bundle picture without labels.
- `range/bubbles-2d.png`: "…50,000 entries are not ii # -p*bnU".
- `phase5-review-date/due-filter.png`, `due-narrow-1000.png`, `inbox-did-it-hold.png`: sidebar hint reads "Folders arrive in a later ph/s4B", "…lateT HY-M3A". The hint scrambles again on every page.
- `pulse/pulse-1440.png` and `pulse-wall-1440.png`: "$0." of the spend is grey, caught mid-flap.

### 3. ANSWERS — look

Good: Stream, Lifelines, Columns, Origins, Waves. Acceptable: Flow, Ranks, Bars, Strata, Directions.

Defects:
- **Balance** (`balance/balance-3d-front.png`): the "Your words" side is a white overexposed blob. The bars of Building and Writing melt together. Labels show entry counts, the bars show words. Labels have no colour swatch. The chart uses a third of the canvas.
- **Chord** (`chord/chord-3d-front.png`): the You–AI ribbon fills the whole circle as a violet disc. It reads as a pie, not as a chord. The watermark is small and centred; 09 §9.18 asks for 0.9 × height, cut off, shifted.
- **Clock** (`clock/clock-3d-front.png`): the eight group labels lie as a diagonal stack on top of the rings. Ring contours run through "Not in a space 2,941" and "Money 1,926".
- **Calendar** (`calendar/calendar-3d-front.png`): cells look warped and smeared, not like 10 × 10 px cells. No colour legend. The answer "270 days, longest run 270 days" is trivial on this corpus.
- **Returns** (`returns/returns-3d-front.png`): three rows in a strip of about 15 % of the canvas height. D-061 promises 86 %.
- **Seals** (`seals/answer-seals-full-9.40.png`): two narrow columns, about 15 % of the width, tiny glyphs. Hard to read "what is proven" at a glance.
- **Quiet** (`quiet/answer-quiet-full-9.40.png`): Work and Research overlap each other and are dimmed until invisible. "Not in a space" sits on the 30-day line. Two thirds of the plot are empty.
- **Columns** (`columns/answer-columns-full-9.40.png`): plan, error and answer are three near-equal pinks.
- **Directions** (`directions/answer-directions-full-9.40.png`): rows read "What if idea number 3 works · 4 tries". Placeholder text in a proof picture.
- **Stream, turned** (`stream/stream-3d-turned.png`): "Business 3,809" and "Home 973" touch; the month ticks float away from the sheet.
- **Flow** (`flow/flow-3d-front.png`): project labels sit on the ribbons; the picture is hazy.
- The mono zero looks like an 8 at label size (Ranks "Research 208" reads as 288 until zoomed).
- Views 6.10–6.17 are shown only with 1,338 entries. With so few dots Columns and Strata look thin. No picture shows them with 50,000.

### 4. ANSWERS — numbers and words

Checked by adding: space counts sum to 50,000 and 1,338; Columns legend sums to 1,338; Strata years sum to 1,338; Origins lanes sum to 1,338; Origins 686/1,338 = 51 %. Picture, sentence and footer agree in these.

Open points:
- **Strata** says "7 directions". **Directions** on the same record shows 8 ideas (3 + 1 + 2 + 1 + 1). One of the two is wrong or the difference is unexplained.
- **Range** says "15 fields"; **Fields × Time** says "16 fields" (`range/range-front.png`, `fieldtime-front.png`). Bridges says 11 fields; the eleventh blob has no label.
- **Clusters** at the end of the phase-5 films (`answer-columns.mp4` 11.9 s): "5 themes. The largest is Not in a space, 516 entries; 516 entries are not in a space." Doubled, and D-061 says this group is never the hero.
  Colours there differ from the footer (Work pink ring, green dot in the footer; "Not in a space" violet, not grey).
- **Tables** colour You violet and Assistant pink (`tables/columns-front.png`). D-061 says human white, AI violet.
- Bridges and Lineage answers have three sentences and end in `”.` (09 §7: never more than two).
- Waves: "answers are steady" beside the label "Answer". Balance: "Machine" lane, "the AI" in the sentence.

### 5. ANSWERS — motion

- Each ~11 s film spends the first 2.5 s on the start and the brain. About 8 s show the view.
- Dim or near-black frames remain: `answer-columns.mp4` 10.6 s (morph to Clusters), `answer-seals.mp4` 3.0 s (fingerprints before any glyph), `answer-directions.mp4` 3.0 s. D-061 says a morph never goes dark.
- Turned ANSWERS are flat sheets: `answer-columns.mp4` 5.6 s, `stream-3d-turned.png`, chord and clock in their films. No cuboids, bands or rings. The list line asks for depth.
- The morph from the brain passes through a shapeless haze for about half a second (flow, chord, clock at ~2.5 s).

### 6. Table builder

Good: six forms, clear sentence, real depth when turned, Saved Tables in the builder and in the lens, toast with "Show file".

Defects:
- Counts in "Show or hide" have no thousands separator ("21491", "10630").
- Native white select boxes break the hairline look. "What it is" barely fits.
- Placeholder cut: "Name this tabl". Saved name cut: "Projects …".
- Heatmap has no scale. Bars form stacks two violets without a legend.
- Table, heatmap and dots use the top 45 % of the page; the rest is black.
- `waves-turned.png`: series labels float over the bands.
- Only an SVG export is shown. CSV and PNG have no picture.

### 7. Themes and palettes

Good: eight themes and seven palettes in Settings. Blueprint and CRT are distinct. CRT title in a pixel font, scanlines, no curvature with Motion Off.

Defects:
- `themes.mp4` 9.3–9.5 s: panels still Ember, canvas already Paper, the search field a black bar. A half-themed state for several frames.
- `themes/crt-signin.png`: the tube frame covers only the canvas; a blank dark strip stands where the sidebar would be.
- Paper and Blueprint: the cortex of the brain is very pale, the stem nearly gone on sign-in. D-062 lists the particle size as open.
- Themes are shown on Brain, Ledger and sign-in only. No ANSWERS view, no Pulse, no table in any other theme. "Works with all palettes" is proven for Sunset on Range only, and that picture is broken (finding 2).
- Settings shows 16 of 20 sections as "LATER".

### 8. Pulse

Good: plain titles, mono numbers, ticker, wall mode, estimate badge, honest empty states.

Defects:
- `pulse/pulse-hover-source.png` shows no hover. The list line "source and calculation in the hover" has no picture. Only a test name claims it.
- `pulse/pulse-1000.png`: text runs into text in five tiles (Models "56,931 tokens" under the legend, Top tools "recall" over the subtitle, Brain health, Spend by agent, Context saved "5,586 today" cut). The Cache hits ring is cut at the tile edge.
- Cut sentences at 1440 too: "Only calls CORTEX makes are counted until the proxy exists…", "of prompt tokens · 30…", "no bridge between fiel…".
- "When you work": seven weekday letters, but the grid ends at the fifth; S and S stand below empty air. The text says "busiest: Sundays".
- Recall time and Memory growth are tall tiles that are four fifths empty. Five tiles say "No data yet".
- "Entries per minute 0 · 50,000 in 60 min" and "13,480 entries" beside "50,000" need an explanation a first user does not get.
- `pulse.mp4`: numbers count up for one second, then the page stands still for ten.
- The numbers are an invented AI day (commit 9c8c178). That is fine, but no caption says so.

### 9. Range views

- `range/range-front.png`: "NO PROJECT" appears seven times; "Career 620" covers "No project 556"; the field label "Software" hangs outside the frame.
- `range/bridges-hover-evidence.png`: the card title is cut inside a word ("…about the SQLit"). Note labels on the right are capitals, cut, and run under the card. Evidence from both fields is shown word for word — good.
- `range/transfers-front.png`: arc labels overlap each other and the bands ("Marketing → Health" under "Health → Hardware"). Only 8 of 16 fields are named.
- `range/fieldtime-front.png` and `transfers-front.png` are turned, not front. Rows cannot be matched to the label column. The white bridge markers have no key.
- `range/lineage-front.png`: six nearly empty boxes in a third of the canvas.
- `range/bubbles-2d.png`: "27 themes" but 16 names; several labels are too dim to read; ring and fill colours differ.

### 10. Check dates (spec 24)

Good: count line with its base on top of Due, card line "Check by … · Holds if …", arc, modal fields, both inbox cards, "Nothing is sealed until you add it."

Defects:
- The date field shows "31.03.2027" (system format). The rule is "31 Mar 2027".
- "Holds if" is prefilled with the same sentence as the prediction, "My guess is…" included.
- "DID IT HOLD?" stands directly over "Did it hold?" on each card.
- Overdue cards (check by 4 Dec, today 6 Dec) look the same as the others.
- The 200 px lifeline is invisible; only a dot and a ring remain.
- "Open entry rec_1" shows a raw id. "80 %" has a space; 09 §6.0 writes "80%".

### 11. Staged states and privacy

- No real name and no real user path in any picture I saw. "Theo Brandt" comes from `demo/src/world.rs`.
- Fixture wording is visible in the app: "fixture entry 40 of session 1" (`searchlight.mp4`, whole film), "What if idea number 3 works".
- Every picture is an invented record. PROGRESS says this for spec 24 only.

### 12. Docs

- `docs/PROGRESS.md` "Phase 5 – Answers" describes spec 24 only. ANSWERS, Tables, Themes, Pulse, Range, watermark and searchlight have no entry, no test table, no list of proofs.
- `docs/CHECKLIST.md` phase 5: every box is open, and the lines "Prüfdatum" and "Alle Ansichten drehbar" are missing.
- D-062 names `critic-p5/verdict.md`. That file is not in the repo.

## (a) Builders can fix

1. Record all proofs again on main, on one record state: films of 6.1–6.9, all Range shots and films, watermark, searchlight. Wait for the scramble to end before every shot.
2. Balance: stop the white blow-out, separate the rows, show words in the labels.
3. Pulse: no overlapping or cut text at 1000 px; align the weekday letters with the heatmap rows; show the real hover with source and calculation.
4. Give turned ANSWERS real depth (columns to cuboids, bands, rings), or change the list line by a decision.
5. Clock and Chord: move group labels off the rings; make the chord read as a chord; watermark as in 09 §9.18 or decide otherwise.
6. Use the canvas: Returns, Seals, Quiet, Bars, Lineage and the table forms fill a small part of it.
7. One number, one colour everywhere: Strata 7 vs Directions 8; Range 15 vs 16 fields; speaker and space colours in Tables and Clusters; the doubled Clusters sentence.
8. Theme switch without a half-themed frame; CRT frame on sign-in; show at least one ANSWERS view, Pulse and a table in Paper, Blueprint, CRT and in each palette.
9. Range labels: no repeats of "No project", no overlaps in Range and Transfers, no cut inside a word in the Bridges card, names as written.
10. Remove dim frames in morphs (Columns to Clusters, Seals, Directions).
11. Tables: thousands separators, own select style, a heatmap scale, a legend for Bars; show the CSV and PNG exports.
12. Spec 24: date format, a real "Holds if" prefill, mark overdue cards, a visible lifeline, no doubled heading.
13. Replace fixture wording in demo data; show 6.10–6.17 on the 50,000 record as well.
14. Write the phase-5 section of PROGRESS with a test table and commit a test log; tick or correct CHECKLIST; show the hover path and `⌘5`.

## (b) Only the owner can supply or decide

- Whether solid marks in Tables beside particle marks in ANSWERS (D-062) are the look he wants.
- Whether the Pulse hero without the brain is acceptable until phase 6.
- Whether the small centred watermark replaces the large cut one of 09 §9.18.
- Whether flat turning of ANSWERS is enough for this phase.
- A look at the views with his own record. Every picture here is invented data.
- Whether to accept below 7. As the material stands I would not.

## What cannot be judged

- Whether any test ran. Test files exist; no log in the repo shows a run.
- Frame rate, the 400 ms Pulse opening, the offline check (Pulse tests 1, 17), wall-mode cursor and Esc (14).
- CRT flicker and bloom in motion beyond the one film; VoiceOver.
- Hover path, searchlight and watermark "in all views": only the cases named above are pictured.
- The motion of 6.1–6.9 and of the Range views after the rework.
- Colour-blind mode, the Ridgeline and Blocks variants, Clock by weekday and month, Linear/Log: no pictures.
