# Phase 12: Trails, flow on the form, series 1

Branch `p12/trails` (from main 6aacb6a). Decisions D-115 (flow stays on the form) and D-116 (Trails).

## What changed in the app

- **Trails** (VIEW → MOTION → Trails, default on; only with Flow Strong at the Full motion level). A
  half-size trail target keeps the signals' light: it fades by e^(−dt/0.42 s) each frame, the signals
  are drawn into it as streaks over their way since the last frame (light spread so a slow signal does
  not pile up), and the bloom's first pass and the composite add it with a soft shoulder, so crossing
  comets never burn out to white. A camera cut clears it. Code: `post/Post.ts`, `render/Points.ts`
  (`uTracer`), `Engine.ts` (`drawTrails`, `trailKeep`, `trailsOn`).
- **On the form** (the owner's feedback on test 3, "it should stay in the model"). A few percent of the
  points travel (Strong 5 %, Gentle 2.75 %, at most about 1,500), only on the form's own ways: the cord
  from its tip up into the brainstem, each nerve branch out to each tip along its bends, the cortex
  around each hemisphere's centre on its own shell, bands along their centre line, columns upwards,
  spheres and clusters around their centre, rings inside their own sector. No curl-noise currents. The
  flow moves before the branches sway, so a signal follows its swinging branch. Code:
  `sim/paths.ts`, `layouts/flowPaths.ts`, `layouts/anatomy.ts`, the same math in `sim/Sim.ts`,
  `webgpu/wgsl.ts` and `sim/cpuRef.ts`.
- **Promo tooling:** comment cards for format B (`comments:`), a `frame` command for a closer framing
  held as a cut, the pointer's first click now lands, `promo/bandmotion.mjs`.

## Numbers

- Frame time, 100k points, 1440 × 900 at 2×: 2.4 ms with Flow off, 2.7 ms with Flow Strong and Trails
  (load 4–5). An earlier full-size trail target cost 11–15 ms (two full-size passes of 2–3 ms each), so
  the target became half size with no pass of its own. `docs/logs/phase12/trails_frametime_100k.log`.
- Resting view vs Flow Strong + Trails: the same outline; mean brightness +1.3 % (brain, spheres) to
  +7.3 % (waves). `docs/logs/phase12/trails_flow_strips.log`.
- Band motion of the six films 2.18–2.94 (test 3: 2.141; ref9: 2.615), still frames 0.1–2.6 %.
  `docs/logs/phase12/trails_motion.log`. `cortex promo check` passes on all 20 files
  (`trails_check_*.log`).
- App: tsc, eslint, prettier clean; vitest 814/814; promo tests 45/45
  (`trails_app_checks.log`, `trails_vitest_promo.log`).

## What still falls short

- In a still picture the signals are thin: the streams up the cord and along the nerves show as fine
  light lines, not as wide glowing rivers (the owner asked for few, thin signals). With few signals a
  settled view moves little, so the films get their motion from cuts inside each morph (0.6–0.8 s
  shots, the app at 1.25×).
- Film 03 only just beats test 3 in the band (2.18 vs 2.14): bands along time move less than rings and
  the brain.
- Mid-morph, dense swarms still glow white for a few frames in some palettes (Violet Nebula, Sunset).
- The trail pass does not test against the tissue layer's depth (half size); trails of signals behind
  the tissue still show. The WebGPU lab path has no trails (it is a lab path only).
- The lens text scrambles mid-shot, small in the picture (the app's own animation).
