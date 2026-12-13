# Phase 12, motion film — the cortex showreel

Branch `p12/motion`. A 15.75 s motion-design film for TikTok/Reels and the website, made in the spirit
of the owner's reference `ref1` (a showreel seen on a laptop screen): the same structure, timing and
energy, but only cortex — the particle C with the pink spark, the "cortex" wordmark, the app's colours
(black, violet `#7b5cff`, lilac `#b266ff`, pink `#FF3B6B`), Inter, and real pictures of the app.

## How it is made

- `promo/motion/capture.mjs` takes the real app pictures: one debug build of this branch, the
  invented demo record (`promo/studio.sh seed`, neutral folder), the app in film mode (fixed clock and
  seed), 1440 × 900 at 2x, the panels around the canvas hidden for the canvas shots. It refuses to
  capture unless the service says `demo: true`. Parts the film shows large are cut at 6x with the
  DevTools clip scale, so the app's text stays sharp.
- `promo/motion/scene.js` draws every frame as a pure function of the frame number (no wall clock, no
  animation loop, one seed). `promo/motion/render.mjs` opens it in headless Chrome (own throw-away
  profile, killed by its PID), steps frame by frame and pipes PNG frames into ffmpeg: no dropped or
  doubled frames, no temp frames on disk.
- Music: the Promo Studio's own engine (`promo/lib/music.mjs`, D-108), seed 108, 128 BPM,
  `intro:1 build:1 drop:4 build:1 drop:1`, cut at 15.75 s, −14 LUFS. Every cut sits on a beat of that
  grid (one beat = 0.46875 s = 28.125 frames; cuts land on the nearest frame).

## Shot list (ours ← ref1)

| # | Time (s) | Beat | Ours | ref1 |
|---|---|---|---|---|
| 1 | 0.00–2.81 | 0–6 | dust and the pink spark; streaks; a tilted vortex that fills the frame, speeds up and collapses into the particle C, each of its 3,100 dots flying to its own place; the spark travels to its spot | dust, warm glow, streak vortex, collapse |
| 2 | 2.81–3.75 | 6–8 | the spark lights (ring, flash); the C slides left and "cortex" writes in (cor bold, tex regular) | mark → logo lockup |
| 3 | 3.75–4.22 | 8–9 | 3D extruded "Remember." — letters flip in one by one, the word turns (impact on the drop) | 3D "Think." |
| 4 | 4.22–4.69 | 9–10 | "Recall." typed with a caret on solid violet | "Write." typed on orange |
| 5 | 4.69–5.16 | 10–11 | outline rows "Every chat." sliding, one solid gradient row | outline rows "Build." |
| 6 | 5.16–5.63 | 11–12 | "Kept." punches in, then zooms through the camera (zoom smear) | "Ship" zoom blur |
| 7 | 5.63–9.38 | 12–20 | dotted grid; the ask box rises and types "what did I say about long renders?" with "Only my record"; "Searching your record…"; the app's real answer (extract, no model ran) builds line by line, its source numbers light up; the real source list; then the real app cards fly in (particle brain, Pulse "Entries", "When you work", the lesson card, the seal crystal; 9:16 also the Ledger tile) — 16:9 pulls back to a collage, 9:16 scrolls down a column; whip pan out | prompt box, product cards assembling, whip |
| 8 | 9.38–10.31 | 20–22 | word tunnel (remember, recall, learn, lesson, seal, proof, chat, fix, idea …) around the C | word spiral around the mark |
| 9 | 10.31–11.25 | 22–24 | a grid of small C marks, pill "every chat" → light: "sealed on your Mac" | mark grid, "every idea" → "at any scale" |
| 10 | 11.25–13.13 | 24–28 | particle sphere turns and flies apart → the real particle brain and nervous system (the app's own camera flight) → its own paths (brain contours, cord, nerves) draw themselves as lines exactly on it → the spark lights in the brain, rays, white flash (riser of the build bar) | sphere → mark → line bulb → rays |
| 11 | 13.13–15.75 | 28–end | ray burst on the drop, dust thrown out; the C forms out of the burst; "cortex"; "Your AI remembers."; small line "MADE IN CODE FROM THE REAL APP"; spark pulse on the last beat; fade | burst → lockup + tagline |

The portrait version is composed for 9:16, not cropped: the lockup stands as C over the word,
"Remember." gets sliding outline echoes above and below, the ask scene sits in the middle and the
app's cards come as a column the camera scrolls down, the tunnel, the grid and the nervous system
fill the height.

## Honest words

Every line is something cortex does on the demo record: it keeps chats, recalls them, answers from
the record with numbered sources (this answer is the extract mode: "no model ran"), turns a
correction into a lesson, seals entries on the Mac. No numbers are invented: the numbers on the cards
(50,004 entries, 11,237) are the demo record's own.

## Quality loop (what was looked at and fixed)

Frame sheets at every shot and at 0.25 s steps were made after each of five full renders (both
formats) and looked at next to ref1's sheets (`render.mjs sheets`, `render.mjs compare`). Fixed on the
way, each seen in a picture before and after:

- vortex blown out to white, then too small: thinner, dimmer streaks, longer trails, filling the frame;
- the opening was a near-empty frame for a second: the dust is brighter and larger until the swirl;
- the C looked thin and sparse: dots 1.7× larger; C larger in the lockup;
- "Remember." read flat: wider turn, pitch, deeper and lighter extrusion;
- the solid "Every chat." row sat on a cheap black box: the outline row is cut around it instead;
- the word tunnel smeared into "barcodes" and its words were small: slower flight, light zoom smear,
  bigger and bolder words;
- motion-blur samples made doubled cards and stepped whips: replaced by a smear that follows the
  camera's own motion (horizontal whip, vertical scroll, zoom);
- the whip ended on an empty frame; the "Kept." zoom-through was a grey smudge: both shortened;
- the answer card stood empty for a moment; "Searching your record…" overlapped the rising box;
- 9:16: huge empty areas around the kinetic type and a tiny card collage: vertical lockup, echo
  rows, a scrolling card column;
- the white flash before the drop started 3.5 frames early (seen by the cut check): it now comes on
  the beat with the burst.

## Proof

| What | Result | File |
|---|---|---|
| frames, size, rate | 945 frames, 15.75 s, 60 fps, 1920×1080 and 1080×1920 | `docs/logs/phase12/motion_verify_*.log` |
| cuts on the beat | every detected hard cut within 0.88 frames of a beat or half beat (0 over one frame) | same |
| no black or repeated frames | 0 repeated frames in the masters; one black frame, the last (the fade-out) | same |
| loudness | −13.9 LUFS integrated, true peak −2.7 dBTP (phone copies −14.0 / −2.5) | `motion_music.log`, `motion_verify_*.log` |
| own music | Promo Studio engine, seed 108, no samples, no known song (D-108) | `promo/music/LICENSES.md`, `motion_music.log` |
| deterministic | six frames drawn in two separate Chrome runs: five bit-identical, one (end lockup) differs by one level in a few pixels, PSNR 97.7 dB | `motion_determinism.log` |
| render time | 230 ms median per frame (p95 330 ms), load average 8–12 | `motion_render_times.log` |
| phone copies | 21.6–22.1 MB each (< 30 MB) | `motion_finals_sizes.log` |
| tests | `promo/test/motion.test.mjs` 2 passed (beat-cut edit, logo dots and spark); the whole promo suite 29 of 30 — the one failure is the existing stand-in page of "refuses to record when the service does not say demo: true", which lacks `__cortexEngine.step` since D-107's determinism fix (not touched here) | `vitest_promo_motion.log` |
| checks | `scripts/forbidden.sh` clean; `check_no_test_unlock.sh`: no release binary on this branch, the debug capture build shows the unlock as expected | `motion_forbidden_and_test_unlock.log` |

## What still falls short of ref1

- The type is Inter only (by the brief); ref1's serif italics and the cream/peach/orange contrast cuts
  give it more warmth and variety. Ours alternates black, violet and one light lilac shot.
- The real app text on the cards is small: the app's own UI type, cut at 6× so it is sharp, but on a
  phone in 9:16 the answer lines are about 27 px high. ref1's cards are invented marketing panels
  with big type; ours are honest UI.
- "Remember." is a stack of extruded slices with affine strips, not a true 3D mesh; at steep angles
  the sides show soft banding under motion blur.
- The sphere is our own particle sphere; it cuts (with a flash) to the app's brain instead of
  morphing into it particle by particle.
- The last frame of the end lockup is not bit-identical across runs (GPU blur rounding, PSNR 97.7 dB).
- No critic score yet; the music was not listened to by a person (only measured).

## Files

Finals (not in git): `CORTEX_Promo_Videos/Motion/` — `cortex_motion_16x9.mp4`, `cortex_motion_9x16.mp4`,
both `_ohne_musik.mp4`, `Handy_Kopien/` (the four as phone copies), `vergleich_ref1.png`
(17 pairs: ref1's screen left, ours right). Code: `promo/motion/` (`capture.mjs`, `scene.js`,
`timeline.mjs`, `render.mjs`, `index.html`), `promo/test/motion.test.mjs`. To make it again: seed and run
the demo record (`promo/studio.sh`, ports 7888/5288), `capture.mjs <dir>`, stop Vite, then
`render.mjs video`, `music`, `finals`.
