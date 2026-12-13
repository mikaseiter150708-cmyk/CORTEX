# Phase 12, reference style round 2: the window + quote cut that moves

Branch `p12/ref2`. The owner rejected the first test ("it looks like screenshots, no movement,
boring"). Test 2 keeps the frame he accepted and changes the motion.

## Test 2 (`promo/scripts/ref-correct.yaml`)

- **Line:** “i only correct it once”. **Palette:** Lava, coloured by kind (red, coral, salmon).
- **Kept:** the whole window as a band on black in 9:16, the 1664 × 1080 landscape cut, one quote in
  curly quotes, "cortex" large once (6.4–8.0 s), 14.4 s, a loop of 9 bars, a file without sound and
  one with our own track.
- **Live:** every shot is cut while its morph is still running (0.05 s before the click to at most
  1.6 s after it). The app runs 2× faster than the film (`take.speed`).
- **A visible pointer** (`promo/lib/cursor.mjs`): it glides to the lens's form buttons and clicks
  them with real browser input, opens the "Clusters by" dropdown and picks "Source", and sweeps over
  points so the app's hover cards pop. Headless Chrome never paints a native select menu, so only
  that menu (built from the select's real options) and the arrow itself are drawn by the recorder.
- **Brain shots:** recall fires along the cord and nerves while the lobes fly apart (the app's
  explosion view); the last shot morphs the flow view back into the brain, so the loop closes.
- **Camera:** every shot pushes in and turns a little (`take.each`).

## Numbers

| | mean frame difference | still frames |
|---|---|---|
| ref6 | 1.677 | 11.3 % |
| ref8 | 1.070 | 29.9 % |
| ref9 | 0.867 | 29.8 % |
| first test (9:16) | 0.129 | 94.4 % |
| **test 2, 9:16** | **0.864** | **6.6 %** |
| test 2, landscape | 2.514 | 0.1 % |

Proof: `docs/logs/phase12/ref2_motion.log`. `cortex promo check` passes on all six files
(`ref2_check_*.log`). Promo tests 40/40 (`ref2_vitest_promo.log`). Sheet next to ref9 at 0.2 s:
`vergleich2.png` in the delivery folder.

## Determinism

The text scramble drew its glyphs with `Math.random` in wall-time order, so two renders showed
different letters. `app/src/design/Scramble.tsx` now takes them from a hash of text, position and
flip. Two renders keep every command on the same frame; the pixels still differ slightly
(42–49 dB), as main's earlier renders did. `ref2_determinism.log`.

## What still differs

- Our forms glow brighter and fill more of the canvas; ref9 shows many small, dim bubbles with
  labels. We keep canvas labels off (the demo record names its sources after products).
- Hover cards and the lens text show source names small (as the app does).
- The lens answer text scrambles mid-shot (the app's real animation, small in the picture).
- The landscape files are 40 MB; phone copies (`*_handy.mp4`, 22 MB) are next to them.

## Test 3: the particles flow, the camera stands still (`promo/scripts/ref-every.yaml`)

The owner: "not the camera should move, the PARTICLES should move, it should look like a flow". And:
"the cursor must not teleport".

- **Flow in the app** (VIEW drawer → MOTION → Flow: Off / Gentle / Strong, default Gentle, saved
  with the other view settings). A share of the points (Gentle 30 %, Strong 45 %) becomes tracers:
  each travels along its form, lit like a comet (bright at once, fading on its way), then starts
  again where it began; the rest hold the form, so it stays readable. Directions: rings (Wheel,
  Chord, Clock) turn about their centre on an arc; time bands (Stream, Flow, Waves, Lifelines,
  Balance, Returns, Ribbon, Strata, …) run along time; columns rise; in the brain the points stream
  up the spinal cord and out along the nerves while the crown swirls; every other form drifts in
  curl-noise currents. A morph flocks a little more when Flow is on. Calm keeps 30 %, Off (and
  reduced motion, which is Off) none. Code: `Sim.ts` (`flowDir`, `flowMove`), the same in the
  WebGPU kernel (`wgsl.ts`, `GpuSim.ts`) and the CPU reference (`cpuRef.ts`); `Engine.ts`
  (`flowLevel`), `CanvasView.tsx` (`flowOf`: the form's direction), `ViewDrawer.tsx`, `vizStore.ts`.
- **Frame time, 100k points** (engine lab, 1440 × 900 at 2x, GPU-synced): 2.5–9.1 ms per frame at
  rest and 2.5–9.0 ms in a morph for every Flow level and direction, against 4.1 / 7.5 ms with Flow
  off; 60 fps needs 16.7 ms. The load average was 12–15 (other agents); the numbers jump between
  runs. `ref3_flow_frametime_100k.log`.
- **Film:** “every chat i ever had”, Aurora, Flow Strong. The camera is fixed (`take.camera: fixed`:
  each form's own framing from its first frame, no glide, no turn, no zoom). Shots start on the click,
  so the points leave their old form in the first frame. The pointer moves on the film's clock
  (`take.cursor.continuous`): it travels to the next button in the shot before the click and stands
  still across the cut, so it never jumps; it clicks only where a morph starts (the dropdown once).

| | mean frame difference | still frames |
|---|---|---|
| ref6 | 1.677 | 11.3 % |
| ref9 | 0.867 | 29.8 % |
| **test 3, landscape** | **2.064** | **0.0 %** |
| test 3, 9:16 | 0.706 | 5.4 % |
| a settled Wheel, fixed camera: Flow off / Gentle / Strong | 0.031 / 0.347 / 0.607 | 100 / 0 / 0 % |

The landscape file passes the ref6 aim (≥ 1.2, ≤ 15 % still). The 9:16 file does not reach 1.2:
the app picture is only a third of the portrait frame, so its number is about a third of the
landscape one (inside the app band alone, ref9 moves 2.60 and test 3 moves 2.14). Brighter points would raise it, but the
quote then sat on white blobs; the quote got a soft shadow instead. `ref3_motion.log`; strips of 2 s
at 0.1 s: `test3_streifen_gehirn*.png`, `test3_streifen_ringe*.png`; sheet next to ref6:
`vergleich3.png`. `cortex promo check` passes on all six files (`ref3_check_*.log`); app: tsc,
eslint, prettier clean, vitest 803/803; promo tests 43/43.

### What still differs

- In a still picture the flow reads as moving dashes and sparkle, not as long visible streams; the
  comets are short (the form must stay readable). Real comet trails (a fading after-image) are not
  built.
- The flow directions are per form family, not per point's real neighbour: nerve branches stream out
  from the junction in a straight line, not along each curved branch.
- The new setting needs a decision number from the main session (no range was given).
