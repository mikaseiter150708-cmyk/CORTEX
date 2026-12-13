// Flow on the form (D-115, owner: "it should stay in the model"): the signals of a band, a column and a
// round group travel on the form and never leave its silhouette; only a few percent travel.
import { describe, expect, it } from 'vitest'
import { flowShareOf } from '../engine/Engine'
import { cpuStep, type SimState } from '../engine/sim/cpuRef'
import type { SimUniforms } from '../engine/sim/Sim'
import { formFlowPaths } from './flowPaths'

const U: SimUniforms = {
  time: 10,
  morphT0: -100,
  k: 60,
  c: 13.9,
  friction: 0.6,
  restAmp: 0,
  restFreq: 1.8,
  restTime: 0.05,
  morphAmp: 0,
  morphFreq: 0.9,
  morphTime: 0.25,
  curlSign: 1,
  mouse: [0, 0, 0, 0],
  mouseRadius: 1,
  shocks: new Float32Array(32),
  shockParams: new Float32Array(32),
  shockCount: 0,
  breath: 1,
  breathCenter: [0, 0, 0],
  sway: 0,
  swaySpeed: 1,
  springScale: 1,
  omega: 9,
  bow: 0,
  glow: 0,
  mouseDir: [0, 0, 1],
  flowAmt: 1,
  // every point a signal here, so the test sees all of them travel
  flowShare: 1,
  flowLen: 1,
  flowSpeed: 0.5,
  flowMode: 0,
  flowCenter: [0, 0, 0],
}

/** run 3 s of the CPU reference on a settled form with the form's own flow paths */
function run(form: string, target: Float32Array, group: Uint32Array, mode = 0): SimState {
  const n = target.length / 4
  const fp = formFlowPaths(form, target, group, n)
  expect(fp).not.toBeNull()
  const meta = new Uint32Array(n * 4)
  for (let i = 0; i < n; i++) meta[i * 4] = i
  let s: SimState = {
    pos: target.slice(),
    vel: new Float32Array(n * 4),
    tA: target.slice(),
    tB: target.slice(),
    meta,
    ...(fp !== null ? { flowP: fp.flowP, paths: fp.paths } : {}),
  }
  for (let k = 0; k < 360; k++) {
    const out = { pos: new Float32Array(n * 4), vel: new Float32Array(n * 4) }
    cpuStep(s, 1 / 120, { ...U, flowMode: mode, time: 10 + k / 120 }, out)
    s = { ...s, pos: out.pos, vel: out.vel }
  }
  return s
}

describe('Flow on the form', () => {
  it('only a few percent of the points travel (Strong 5 %, Gentle under 3 %)', () => {
    expect(flowShareOf(1)).toBeCloseTo(0.05, 6)
    expect(flowShareOf(0.55)).toBeLessThan(0.03)
    expect(flowShareOf(0)).toBe(0)
    // a large record keeps about 1,500 signals at most
    expect(flowShareOf(1, 100_000) * 100_000).toBeCloseTo(1500, 0)
  })

  it('a wave band: its signals run along the band, left to right, and stay inside it', () => {
    // two bands, y = 0.4 sin(2x) ± 0.05 and y = −1 + 0.3 sin(3x) ± 0.05, x in −2 … 2
    const n = 800
    const t = new Float32Array(n * 4)
    const g = new Uint32Array(n)
    const band = (k: number, x: number): number =>
      k === 0 ? 0.4 * Math.sin(2 * x) : -1 + 0.3 * Math.sin(3 * x)
    for (let i = 0; i < n; i++) {
      const k = i % 2
      const x = -2 + (4 * Math.floor(i / 2)) / (n / 2)
      t.set([x, band(k, x) + (((i * 37) % 11) / 10 - 0.5) * 0.1, 0, 1], i * 4)
      g[i] = k
    }
    const s = run('waves', t, g, 2)
    let forward = 0
    for (let i = 0; i < n; i++) {
      const x = s.pos[i * 4] ?? 0
      const y = s.pos[i * 4 + 1] ?? 0
      // inside its own band (half width 0.05, plus the bin's smoothing of the centre line)
      expect(Math.abs(y - band(i % 2, x))).toBeLessThan(0.16)
      expect(x).toBeGreaterThan(-2.1)
      expect(x).toBeLessThan(2.1)
      if (x > (t[i * 4] ?? 0) + 1e-3) forward++
    }
    expect(forward).toBeGreaterThan(n * 0.2)
  })

  it('a sphere group: its signals turn around its centre on its own shell', () => {
    const n = 400
    const t = new Float32Array(n * 4)
    const g = new Uint32Array(n)
    for (let i = 0; i < n; i++) {
      // a Fibonacci sphere of radius 0.5 about (1, 0.5, 0)
      const y = 1 - (2 * (i + 0.5)) / n
      const r = Math.sqrt(1 - y * y)
      const a = i * 2.399963
      t.set([1 + 0.5 * r * Math.cos(a), 0.5 + 0.5 * y, 0.5 * r * Math.sin(a), 1], i * 4)
    }
    const s = run('spheres', t, g)
    let moved = 0
    for (let i = 0; i < n; i++) {
      const d = Math.hypot((s.pos[i * 4] ?? 0) - 1, (s.pos[i * 4 + 1] ?? 0) - 0.5, s.pos[i * 4 + 2] ?? 0)
      expect(Math.abs(d - 0.5)).toBeLessThan(0.03)
      moved += Math.hypot(
        (s.pos[i * 4] ?? 0) - (t[i * 4] ?? 0),
        (s.pos[i * 4 + 2] ?? 0) - (t[i * 4 + 2] ?? 0),
      )
    }
    expect(moved / n).toBeGreaterThan(0.05)
  })

  it('a ring: each signal turns about the centre inside the sector of its own group', () => {
    // three sectors of a ring (radius 0.6–1), 100° each with 20° gaps
    const n = 900
    const t = new Float32Array(n * 4)
    const g = new Uint32Array(n)
    for (let i = 0; i < n; i++) {
      const k = i % 3
      const a = ((k * 120 + 10 + (((i * 7919) % 1000) / 1000) * 100) * Math.PI) / 180
      const r = 0.6 + (((i * 104729) % 997) / 997) * 0.4
      t.set([r * Math.cos(a), r * Math.sin(a), 0, 1], i * 4)
      g[i] = k
    }
    const s = run('wheel', t, g, 1)
    let moved = 0
    for (let i = 0; i < n; i++) {
      const k = i % 3
      const x = s.pos[i * 4] ?? 0
      const y = s.pos[i * 4 + 1] ?? 0
      let deg = (Math.atan2(y, x) * 180) / Math.PI
      if (deg < 0) deg += 360
      // inside its own sector (a degree of slack for the spring), never in a gap
      expect(deg).toBeGreaterThan(k * 120 + 10 - 1.5)
      expect(deg).toBeLessThan(k * 120 + 110 + 1.5)
      expect(Math.abs(Math.hypot(x, y) - Math.hypot(t[i * 4] ?? 0, t[i * 4 + 1] ?? 0))).toBeLessThan(0.02)
      moved += Math.hypot(x - (t[i * 4] ?? 0), y - (t[i * 4 + 1] ?? 0))
    }
    expect(moved / n).toBeGreaterThan(0.05)
  })

  it('a grid holds still: a form without a way has no travelling points', () => {
    expect(formFlowPaths('grid', new Float32Array(400), new Uint32Array(100), 100)).toBeNull()
  })
})
