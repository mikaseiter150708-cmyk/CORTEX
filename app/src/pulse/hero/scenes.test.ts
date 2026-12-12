import { describe, expect, it } from 'vitest'
import {
  AUTO_MS,
  BURST_MS,
  MORPH_MS,
  POINTS,
  SCENES,
  autoAt,
  burstAt,
  mix,
  peakLabels,
  scenePoints,
  type Hero,
} from './scenes'

const HERO: Hero = {
  core: { tokens_per_min: 1200, sessions_live: 2, recalls_last_min: 1 },
  flow: { ingest_per_min: 3, growth_7d: 300, growth_prev_7d: 150 },
  beams: [
    { agent: 'claude_code', label: 'Claude Code', tokens_5m: 900 },
    { agent: 'codex_cli', label: 'Codex CLI', tokens_5m: 300 },
  ],
  terrain: {
    days: ['2026-12-01', '2026-12-02', '2026-12-03'],
    spaces: ['Work', 'Unsorted'],
    cells: [3, 0, 1, 0, 2, 0],
    peaks: [
      { day: '2026-12-01', total: 3, label: 'Work' },
      { day: '2026-12-02', total: 2, label: 'Unsorted' },
    ],
  },
  events: [{ kind: 'lesson', at: 10_000, line: 'NEW LESSON · Ask first' }],
  cursor: 10_000,
  auto_seconds: 45,
}

describe('Auto', () => {
  it('changes scene every 45 s with a morph at the end of each slot (12 test 15)', () => {
    expect(autoAt(0)).toEqual({ from: 'core', to: 'core', k: 0 })
    expect(autoAt(AUTO_MS - MORPH_MS - 1).k).toBe(0)
    const mid = autoAt(AUTO_MS - MORPH_MS / 2)
    expect([mid.from, mid.to]).toEqual(['core', 'flow'])
    expect(mid.k).toBeCloseTo(0.5)
    expect(autoAt(AUTO_MS).from).toBe('flow')
    expect(autoAt(4 * AUTO_MS).from).toBe('core')
  })

  it('never draws an empty frame: every scene and every morph holds all points', () => {
    for (const a of SCENES) {
      const pa = scenePoints(a, HERO)
      expect(pa.length).toBe(POINTS * 2)
      expect(pa.every((v) => Number.isFinite(v))).toBe(true)
      for (const b of SCENES) {
        const m = mix(pa, scenePoints(b, HERO), 0.37)
        expect(m.length).toBe(POINTS * 2)
        expect(m.every((v) => Number.isFinite(v) && v > -0.5 && v < 1.5)).toBe(true)
      }
    }
  })
})

describe('scenes from the numbers', () => {
  it('beams are as tall as the agents’ tokens', () => {
    const p = scenePoints('beams', HERO)
    let top0 = 0
    let top1 = 0
    for (let i = 0; i < POINTS; i++) {
      const y = p[i * 2 + 1] ?? 0
      if (i % 2 === 0) top0 = Math.max(top0, y)
      else top1 = Math.max(top1, y)
    }
    expect(top0).toBeGreaterThan(top1)
  })

  it('labels the peaks with the day’s most frequent space (12 test 16)', () => {
    const l = peakLabels(HERO)
    expect(l.map((x) => x.text)).toEqual(['Work', 'Unsorted'])
    expect(l[0]?.x).toBeLessThan(l[1]?.x ?? 0)
  })

  it('lays a Burst over the scene within a second of an event (12 test 11)', () => {
    expect(burstAt(HERO.events, 9_999)).toBeNull()
    expect(burstAt(HERO.events, 10_500)?.line).toBe('NEW LESSON · Ask first')
    expect(burstAt(HERO.events, 10_000 + BURST_MS)).toBeNull()
  })
})
