# Phase 6 rework, agent A — anatomy polish and Pulse hero scenes

Branch `p6/rework-anat`. Decisions D-083 (anatomy polish) and D-084 (hero scenes, owner item b7).
All pictures and films come from one build of this branch, on an invented record (demo corpus, 50,000
entries) under `target/a-home`, through `scripts/p6a_service.sh` and `scripts/p6a_shots.mjs` (film
mode: a virtual clock, the quality governor fixed at its top level). Stills are 2880 × 1800, films
1440 × 900 at 30 fps.

| Critic item | What changed | Proof file |
|---|---|---|
| 18 anatomy polish: light and depth of the structure nodes | Per-node normal, part, furrow depth and region in a shader texture; rim light, furrows, far side and depth dimming; DOF stays on | `docs/screenshots/phase6/anatomy/01-anatomy-polish.png` |
| 18: AgX-like tone curve | Max-channel shoulder from 0.6, path to white, Anatomy only (other forms keep exact colours) | `app/src/canvas/layouts/anatomyFx.test.ts` (tone test), same still |
| 18: LOD cross-fade on zoom (folia, fascicles, neuron bodies) | Fine level fades in over 350 ms below 55 % of the start distance: cerebellum folia, fibre bundles along cord and nerves, data nodes as neuron bodies with dendrites | `08-lod-fascicles.png`, `docs/videos/phase6/anatomy-lod-zoom.mp4`, `docs/logs/phase6/spec16_test19_lod_crossfade.log` (measured 0.334 s) |
| 18: hover and click on regions and nerves | Tooltip headed by anatomical name, folder or source, count; region lifts; click pins the card | `02-hover-region.png` ("Cuneus · Occipital lobe / orbit / 109 conversations"), `03-click-nerve.png` ("Brachial plexus · C5–T1 / Claude Code / 10,429 records") |
| 18: cut plane sagittal / coronal / axial | VIEW → Drawn → Section and "Cut at"; only the brain is cut; section nodes of grey and white matter on the plane | `04-cut-sagittal.png`, `05-cut-coronal.png`, `06-cut-axial.png`, `anatomy-cut-sagittal.mp4`, `anatomy-cut-coronal.mp4`, `anatomy-cut-axial.mp4` |
| 18: explosion `X` | Lobes, cerebellum, brainstem, cord, nerves apart on a spring and back | `07-explosion.png`, `anatomy-explode.mp4`; overlap test in `spec16_tests_1_11_14_15_17-21.log` |
| 18: particle streams and recall firing along the real paths | Streams up the cord and in along the nerves; recall pulses over the brain's net of gyri, or nerve → cord → brainstem | `09-streams-near.png`, `10-recall-firing.png`, `anatomy-streams-near.mp4`, `anatomy-recall-firing.mp4` |
| 18: fallback on weak hardware with one message | Q1 or lower for 6 s in the Anatomy → simpler brain and one status-line message | test 20 in the spec 16 log; `11-fallback-note.png` (played with `#weak` in film mode, which never falls back on its own); seen live once on this loaded Mac in an early run |
| 18: Constellation, Code Swarm, Mind Map rotatable | `Orbit3D` around the three views (call sites only; V owns the content) | `app/src/canvas/orbit/orbit.test.ts` in the spec 16 log; no picture |
| 12 hero band on the particle engine (b7) | `HeroScene`: own engine, Core, Flow, Beams, Terrain, Burst, Clock; Auto every 45 s with the morph; the 2D band removed | `docs/screenshots/phase6/pulse-hero/hero-*.png`, `docs/videos/phase6/hero-*.mp4` |
| 3 hero scenes and the Auto morph as video | One film per scene, the Auto morph in Full (6-s slots for the film), Calm and Off | `hero-core.mp4` … `hero-clock.mp4`, `hero-auto-morph.mp4`, `hero-auto-calm.mp4`, `hero-auto-off.mp4` |
| Pulse test 2 (60 fps) not measured | Measured with frame times and load average; found the brain drawing behind the Pulse page and stopped it | `docs/logs/phase6/spec16_test7_and_pulse_test2_frame_times.log` |
| Spec 16 tests, no log | Tests 1, 11, 14, 15, 17–21 run without a GPU; 7 measured in the browser | `docs/logs/phase6/spec16_tests_1_11_14_15_17-21.log` |

## Not done, or only partly

- Spec 16 test 7 asks for 200,000 particles on an M1 in the WebGPU path. Measured: 175,719 particles
  (the demo record's 51,900 data nodes plus the anatomy's structure), WebGL2, on an M2 Pro under a load
  average of 35–43. 60 fps at the median, p95 18.3 ms.
- Tests 10 (critic's realism ≥ 8/10) and 24 (five people) need people. Not claimed.
- Test 11: by D-033 the layout draws no 31 root pairs. The test checks the cord's segment map and that
  the arm branch leaves in C5–T1; the nerve card names it.
- The cut face shows grey matter mostly as a thin dimmer rim. The inside of a node brain is a slice of
  dots, not an MRI picture.
- The cortex close-up stays sparse: the fine level adds most where there are nerves and the cerebellum.
- The hero films and stills use seeded demo numbers (`#herodemo`); the band says "Demo numbers" on
  screen. The record behind them has no AI usage, so the live band would show quiet scenes.
- The fallback picture is played (`#weak`), not caught on a slow Mac.
- The Orbit3D wrapper has unit tests but no picture of a turned Constellation, Swarm or Mind Map.
