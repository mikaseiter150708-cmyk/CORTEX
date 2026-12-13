// The cortex motion film (promo/motion): its edit sits on the track's beat grid, it uses the real logo,
// and its track is the Promo Studio's own engine at the film's length.
import { describe, expect, it } from "vitest";
import { beatsOf } from "../lib/music.mjs";
import { MUSIC, cmark } from "../motion/render.mjs";
import { CUTS, DURATION, FPS, SPB } from "../motion/timeline.mjs";

describe("motion film", () => {
  it("cuts every shot on a beat of its own track (±1 frame) and leaves no gap", () => {
    const grid = beatsOf(MUSIC);
    expect(grid.spb).toBeCloseTo(SPB, 9);
    for (let i = 0; i < CUTS.length; i++) {
      const c = CUTS[i];
      const onBeat = grid.beats.some(
        (t) => Math.abs(Math.round(c.a * FPS) - t * FPS) <= 1,
      );
      expect(onBeat, `${c.name} starts on a beat`).toBe(true);
      if (i > 0) expect(c.a).toBe(CUTS[i - 1].b);
    }
    expect(CUTS[0].a).toBe(0);
    expect(CUTS.at(-1).b).toBe(DURATION);
    // the track's eight bars end before the film does (the last bar rings out under the lockup)
    expect(grid.bars * 4 * SPB).toBeLessThanOrEqual(DURATION);
  });

  it("draws the particle C of the logo, every dot and the spark", () => {
    const c = cmark();
    expect(c.dots.length).toBeGreaterThan(3000);
    expect(c.spark).toEqual([750, 512]);
    for (const d of c.dots.slice(0, 50)) expect(d[3]).toHaveLength(3);
  });
});
