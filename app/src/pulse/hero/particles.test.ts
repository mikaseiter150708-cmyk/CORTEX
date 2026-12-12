// The hero scenes on the particle engine (12 §4, phase 6): every scene places all particles (a morph
// never shows an empty frame, 12 test 15), the numbers drive the scenes, Auto changes every 45 s.
import { describe, expect, it } from 'vitest'
import { HERO_DEMO } from './heroDemo'
import {
  AUTO_SCENES,
  HERO_N,
  HERO_SCENES,
  autoScene,
  coreShare,
  heroLayout,
  move,
  terrainPeaks,
} from './particles'

describe('hero scenes on the particle engine', () => {
  it('every scene places every particle at a finite place', () => {
    for (const sc of HERO_SCENES) {
      const l = heroLayout(sc, HERO_DEMO, 3)
      expect(l.count).toBe(HERO_N)
      for (let i = 0; i < l.target.length; i++) expect(Number.isFinite(l.target[i])).toBe(true)
    }
  })
  it('the numbers drive the scenes: tokens fill the core, a taller beam for more tokens', () => {
    expect(coreShare({ ...HERO_DEMO, core: { ...HERO_DEMO.core, tokens_per_min: 0 } })).toBeLessThan(
      coreShare(HERO_DEMO),
    )
    const out = new Float32Array(HERO_N * 4)
    move('beams', HERO_DEMO, 0, out)
    const top = (b: number): number => {
      let m = -Infinity
      for (let i = b; i < HERO_N; i += HERO_DEMO.beams.length) m = Math.max(m, out[i * 4 + 1] ?? 0)
      return m
    }
    // Claude Code (48,200 tokens) stands taller than Windsurf (4,300)
    expect(top(0)).toBeGreaterThan(top(4) + 1)
    expect(terrainPeaks(HERO_DEMO).map((p) => p.text)).toEqual(['Atlas', 'Kiln', 'Pebble'])
  })
  it('flow moves on: the targets change with time', () => {
    const a = new Float32Array(HERO_N * 4)
    const b = new Float32Array(HERO_N * 4)
    move('flow', HERO_DEMO, 0, a)
    move('flow', HERO_DEMO, 0.5, b)
    let moved = 0
    for (let i = 0; i < HERO_N; i++) if (Math.abs((a[i * 4] ?? 0) - (b[i * 4] ?? 0)) > 1e-3) moved++
    expect(moved).toBeGreaterThan(HERO_N * 0.9)
  })
  it('Auto: Core → Flow → Beams → Terrain, 45 s each', () => {
    expect(AUTO_SCENES).toEqual(['core', 'flow', 'beams', 'terrain'])
    expect([0, 44.9, 45, 90, 135, 180].map((t) => autoScene(t))).toEqual([
      'core',
      'core',
      'flow',
      'beams',
      'terrain',
      'core',
    ])
  })
})
