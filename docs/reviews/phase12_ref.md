# Phase 12, reference style: the "window + one quote" template

Branch `p12/ref`. One test video in the look of the owner's reference TikToks (format A in
`STIL_ANALYSE.md`), made by a new Promo Studio template. Script: `promo/scripts/ref-forgets.yaml`.
No new decision was needed (it stays inside D-107 and D-108).

## What the references measure (full-size frames of ref8, ref9, ref6; ref4 and ref5 for the wordmark)

| Item | ref9 (1080 × 1920) | ref8 (1664 × 1080) | Ours |
|---|---|---|---|
| App picture | whole window, x 14–1067, y 627–1289: 97.5 % of the width, 34.5 % of the height, centred; 1 px grey border, three window buttons | the app fills the frame | 9:16: x 14, w 1052, h 658 (34.3 %), centred, 1 px border, window buttons. Landscape: 1664 × 1040 on black (the app's own black, 20 px above and below) |
| Quote | one line, curly quotes, white, medium weight, centred on the window; x-height 16 px, cap height ≈ 23 px, font ≈ 30 px | same; cap height 37 px, font ≈ 51 px (4.7 % of the height), centred on the frame | Inter 500, curly quotes, 31 px in 9:16, 51 px landscape, centred on the app picture, the whole video except the wordmark |
| Cuts | a new view every ≈ 0.5–1.0 s, a longer last shot | same | 18 shots of 0.6, 0.8 or 1.0 s on the eighth notes of a 150 BPM grid |
| Colour | one palette (red) | one palette (green) | Forest palette, every entry in one colour (colour by: none) |
| Wordmark | – (ref4, ref5: large, centred, font ≈ 14 % of the window's height, ≈ 40 % of its width for a ten-letter name, the line steps aside, ≈ 2 s) | – | "cortex" (bold "cor") at the same letter size as ref4/ref5 (font ≈ 15 % of the window's height; the word is shorter, so ≈ 27 % of the width), 6.4–8.0 s, letters come in left to right; the quote steps aside meanwhile |
| Length, end | 15.8 s, no end card, loops | 13.0 s, same | 14.4 s, no end card; the track is exactly 9 bars and loops seamlessly |

## Choices

- **Line:** “my ai forgets everything”. It reads best in one glance, it is the problem CORTEX solves, and it
  has no product name (“claude, remember me” names a product; the studio's honest-words test refuses it).
- **Views (18 shots, the app's own view switching):** brain with spinal cord → clock → chord → wheel
  (rings) → stream → spheres (bubbles) → waves → columns → ribbon → range → lineage → Pulse (Flow scene)
  → calendar → flow → ranks → clusters → folders → the brain from another side. The lens panel stays
  open, so its FORM buttons change with every cut, as in the references.
- **Motion:** every view moves a little (`creep`: the camera's goal is pushed in, sometimes turned; the
  app's camera spring follows), so no frame repeats. An earlier version moved the camera itself and lost
  the views' own framing (views too big); seen on the sheets and replaced.
- **Sound:** two files per format: no audio stream at all (for a sound added in TikTok), and the
  project's own procedural track at −20 LUFS (a quiet bed). No song is in any file.

## Checks

- `cortex promo check`: all four files pass (no black frames, no repeated frame, quote inside the safe
  zones, quote size, a cut every 0.6–1.0 s, cuts and text on the grid; silent files have no audio
  stream, music files −20 LUFS, true peak −8.7 dBTP). Logs: `docs/logs/phase12/ref_check_*.log`.
- The stall check now compares a frame only with frames of its own shot (next to a hard cut the other
  shot's motion made a moving frame look like a stall).
- Promo Studio tests: 34 passed (`docs/logs/phase12/vitest_promo_ref.log`); new: the template's
  timeline, band and quote size against the measured numbers, the loop length, the `creep` word. The
  stand-in page of the demo-record test got the engine `step` the recorder calls (it failed on main too).
- Take: 864 frames, step median 2.3 ms, p95 14.5 ms, load average 27.1 while recording.
- The two silent sidecars were given the track's seed after the render (the report needs it); the
  videos are the same.

## What still differs from the references

- Our views are brighter and greener (teal) than ref8's dim green, and the chord view fills with a
  violet second colour of the palette.
- The opening brain is larger (the app's start view): ref8 shows a small brain with the whole cord.
- The rival's app shows a different panel and legend; ours is the CORTEX lens and sidebar (as it must be).
- No camera turn or open dropdown mid-shot, which the references sometimes show.
- The landscape cut is 1664 × 1080 like ref6 and ref8 (the brief said 1666; both are near, 1664 is what
  the references measure).
- The quote steps aside for the 1.6 s of the wordmark, as in ref4 and ref5, so it is not on screen for
  the whole video.
