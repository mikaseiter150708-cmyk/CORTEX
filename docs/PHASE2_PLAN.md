# Phase 2 – The fog · working plan

Source of truth: `spec/10_phasen.md` (Phase 2), `spec/09_visualisierung_animation.md` (engine, forms,
morph, director, signatures, demos, tests), `spec/08_design_bildschirme.md` (lens panel, detail column,
histogram, settings drawer, tokens). This file only orders the work; it is updated at each stage.

Acceptance (10 Phase 2): 100k demo points at 60 fps (M1), 200k on the WebGPU path, no frame > 16.7 ms
in the standard mode, every animation recorded as video, critic ≥ 8/10 for look **and** motion.

## Stages

| # | Stage | Spec | Done when |
|---|---|---|---|
| 2.1 | Engine core: backend detect, WebGL2 ping-pong sim (springs, curl noise, fixed h = 1/120), instanced sprite points (additive, size/alpha rules, twinkle), HDR target, bloom, composite (soft clip, grain, chroma), frame loop, quality governor, spring camera + controls | 09 §1.1–1.9, 1.13, 1.15, §2 | 100k points render and breathe at 60 fps in WebKit; CPU reference test of the sim |
| 2.2 | Data path: daemon `GET /api/viz/snapshot` (CXV1 columns, 65,536-row blocks), `viz/text` for tooltips, `viz-store.worker` (columns, filters, counts), layout worker pool with versioned requests | 09 §1.3–1.4 | demo corpus streams in progressively; text never in the store |
| 2.3 | Forms: Grid, Anatomy (SDF brain, marching cubes, weighted sample elimination, cord + nerve branches as procedural targets, breathing, pendulum), Ribbon, Wheel, Spheres/Bubbles, Shells, Clusters 2D/3D, Folders | 09 §5 | each form within its worker budget; plain-text question/answer per form |
| 2.4 | Morph system (identity, parking, stagger from cause, anchor path a(τ), flow envelope, redirect), ARRANGEMENT slider (lens coords: PCA until UMAP), 2D ↔ 3D with vertigo camera, director (channels, priorities, abort, undo as rewind), motion Full/Calm/Off + reduced motion | 09 §3, §4, §8 | morph timeline marks match §3.5; redirect has no jumps |
| 2.5 | Picking (ID pass, async readback), hover tooltip with hover path, boxed labels with collision avoidance, LOD/aggregation | 09 §1.11, §1.12, §1.14 | hover latency ≤ 2 frames at 100k |
| 2.6 | UI: lens panel with all sections, detail column D (note, evidence, versions), mini histogram with brush + time scrubbing, settings drawer | 08 §4.4, §4.7, 09 §9.21 | critic on screenshots |
| 2.7 | Signatures of this phase: boot, birth, morph, click shock wave, mouse magnetism, search wave, time scrubbing, panels (text scramble, split-flap, number roll); `cortex demo <name>` for each with frame stats JSON | 09 §9, §12 | deterministic demo runs, stats in budget |
| 2.8 | WebGPU compute path with identical results (CPU reference test, 1e-4) | 09 §1.2, §1.8 | 200k at 60 fps where WebGPU exists |
| 2.9 | Acceptance: perf runs, video of every animation, critic ≥ 8 for look and motion | 10 | PROGRESS phase 2 written |

## Log

- **2.1 engine core, first cut (2026-12-02):** WebGL2 ping-pong sim (springs, curl noise with analytic
  gradient, morph anchor a(τ) with swarm bow and flow envelope, mouse, 8 shock waves, breathing),
  instanced sprite points (diameter sizes, α₀ rule, twinkle + rare flash, velocity stretch, lesson
  pulse), HDR + bloom mip chain + composite (soft clip, chroma, glitch bands, grain), spring camera,
  governor, lab page `#engine&n=…`. Measured on M2 Pro (Chrome/ANGLE Metal, GPU-synced, Q4,
  2880×1800): 100k → 2.3 ms/frame, 262,144 → 3.3 ms at rest, 3.7 ms in a morph. Off-screen WKWebView
  runs no rAF, so engine visuals come from headless Chrome on Metal (`--use-angle=metal`).
  Open in 2.1: auto exposure, DOF, CPU-vs-GPU sim comparison test in a browser run.

- **2.2 data path + 2.3 Anatomy, first cut:** `GET /api/viz/snapshot` (D-022), `viz.worker` parses the
  columns and computes forms; Anatomy with SDF brain, weighted sample elimination for the crown
  (proto-crown = conversations), regions by group, stem/cord with tapering radius, nerve trees per
  source in a body silhouette, brain outline (surface nets mesh, silhouette shader, 12 %); Grid as a
  second form for morphs. `scripts/cdp_shot.mjs` takes GPU screenshots and frame sequences that wait
  for the page (`window.__cortexReady`, `__cortexMesh`). Still static: cord pendulum and branch sway
  (procedural targets), labels, mesh cache in `viz_cache`.

- **Motion, first cut:** morph Anatomy ↔ Grid works (staggered release, curl-flow arcs, snap);
  camera springs the frame height (no zoom jump between 35° and 1.2°); virtual-clock stepping
  (`Engine.step`, `cdp_shot.mjs --virtual`) gives frame-exact sequences; cord and branches swing as a
  pendulum wave (09 §5.1.5), only the crown breathes, Turning on in Anatomy.
  Next: labels + tooltip/picking (2.5), the other forms (2.3), lens panel (2.6), signatures + demos
  (2.7), auto exposure, DOF, mesh cache.

- **2.5–2.7 (2026-12-02):** picking, tooltip, boxed labels, all eight forms, lens panel, histogram,
  VIEW drawer, director with engine-time timers, every signature of the phase, film-mode demo
  runner (`cortex demo <name>`, D-024), birth from nothing, search lights every hit
  (`/api/search/nums`) with the list as a right-hand panel, split-flap counter, panel springs and line
  draw, inspector CONTEXT and HISTORY, forms framed from their bounds and the lens inset.
- **2.8 WebGPU:** WGSL compute sim + point pass, detection, CPU reference; backend equality
  (`scripts/simtest.sh`) WebGL2 = WebGPU, both within 2.3·10⁻⁶ of the CPU. App renderer stays WebGL2
  for now (D-025).
- **Post:** DOF (3D only, scatter-as-gather, D-027); auto exposure measured but not applied (D-026).
- **Perf (M2 Pro, GPU-synced, 2880×1800):** WebGL2 full engine 100k 2.2 ms, 200k 2.7 ms (2.6 ms in a
  morph); WebGPU 200k 1.8 ms; real-time demos p95 17.4 ms, 0 missed frames.

## Notes carried in

- Open polish from phase 1 (PROGRESS): snippet window before the first hit, scrollbar thumb on hover
  only, `text-transform` for capitals, seal vs. day block line in the inspector.
- The front end talks to the daemon over HTTP (token, 127.0.0.1); the spec's Tauri channel for the
  snapshot is replaced by a binary HTTP response with the same CXV1 block format (record in DECISIONS).
- Screenshots and videos: headless Chrome for quick checks; the WebKit render (`scripts/webkit_shot.swift`)
  is the reference for the Tauri engine; the owner's window is never brought forward.

- **Anatomy (2026-12-03):** after several owner iterations (D-031 … D-033) the original layout stays and
  only the brain is the real atlas brain, made of ~65k lit structure nodes.
- **2.9 acceptance (2026-12-03):** eight critic rounds (round table in PROGRESS); fixes D-034 … D-040.
  Closed by the owner after round 8 (look 6, motion 6), bar not met (D-041). 20 videos in
  `docs/videos/phase2/`, 13 stills in `docs/screenshots/phase2/`.
