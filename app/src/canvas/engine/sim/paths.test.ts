// Flow paths (D-115): the anatomy's cord and nerve branches give their points a curve to travel along,
// so a comet follows each bend of a branch instead of a straight line from the junction.
import { describe, expect, it } from 'vitest'
import { anatomy, sampleCrown } from '../../layouts/anatomy'
import { LAYER, NONE16, type Columns, type VizMeta } from '../../data/columns'
import { cpuStep, type SimState } from './cpuRef'
import { pathAt, pathWindow, PATH_N, resamplePath } from './paths'
import type { SimUniforms } from './Sim'

/** A record of `n` originals from three sources over 200 days (no crown). */
function record(n: number): { c: Columns; meta: VizMeta } {
  const u16 = (): Uint16Array => new Uint16Array(n).fill(NONE16)
  const c: Columns = {
    n,
    ref: new Float64Array(n),
    layer: new Uint8Array(n).fill(LAYER.record),
    t: Float32Array.from({ length: n }, (_, i) => (i * 200) / n),
    hour: new Uint8Array(n),
    weekday: new Uint8Array(n),
    space: u16(),
    project: u16(),
    folder: u16(),
    conversation: new Uint32Array(n),
    source: Uint8Array.from({ length: n }, (_, i) => i % 3),
    speaker: new Uint8Array(n),
    kind: new Uint8Array(n),
    author: new Uint8Array(n),
    reaction: new Uint8Array(n),
    seal: new Uint8Array(n),
    tokens: new Uint16Array(n),
    hub: new Uint16Array(n),
    strength: new Uint16Array(n),
    lens: new Float32Array(n * 3).fill(Number.NaN),
    cluster: new Uint16Array(n),
  }
  const meta = {
    version: 1,
    t0: 0,
    count: n,
    records: n,
    conversations: 0,
    sources: [0, 1, 2].map((k) => ({ id: `s${String(k)}`, kind: null, label: `Source ${String(k)}` })),
    spaces: [],
    projects: [],
    speakers: [],
    authors: [],
    kinds: [],
    reactions: [],
    conversation_sizes: [],
  } satisfies VizMeta
  return { c, meta }
}

/** distance from a point to a resampled path */
function distToPath(paths: Float32Array, p: number, at: [number, number, number]): number {
  let best = Infinity
  const v = (o: number): number => paths[o] ?? 0
  for (let k = 0; k < PATH_N - 1; k++) {
    const o = (p * PATH_N + k) * 4
    const ax = v(o)
    const ay = v(o + 1)
    const az = v(o + 2)
    const bx = v(o + 4) - ax
    const by = v(o + 5) - ay
    const bz = v(o + 6) - az
    const l2 = Math.max(1e-12, bx * bx + by * by + bz * bz)
    const t = Math.min(1, Math.max(0, ((at[0] - ax) * bx + (at[1] - ay) * by + (at[2] - az) * bz) / l2))
    best = Math.min(best, Math.hypot(at[0] - ax - bx * t, at[1] - ay - by * t, at[2] - az - bz * t))
  }
  return best
}

describe('flow paths', () => {
  it('resamples a polyline evenly by arc length and finds points and directions on it', () => {
    const out = new Float32Array(PATH_N * 4)
    // an L: 1 along x, then 1 along y
    const L = resamplePath([0, 0, 0, 1, 0, 0, 1, 1, 0], out, 0)
    expect(L).toBeCloseTo(2, 6)
    expect(out[(PATH_N - 1) * 4 + 3]).toBeCloseTo(2, 6)
    const mid = pathAt(out, 0, 0.5)
    expect(mid.at[0]).toBeCloseTo(0.5, 3)
    expect(mid.dir[0]).toBeCloseTo(1, 3)
    const up = pathAt(out, 0, 1.5)
    expect(up.at[0]).toBeCloseTo(1, 2)
    expect(up.at[1]).toBeCloseTo(0.5, 2)
    expect(up.dir[1]).toBeCloseTo(1, 3)
    // the travel window lies on the path and holds the point's place
    expect(pathWindow(0.1, 2, 1)).toEqual({ w0: 0, w: 1 })
    expect(pathWindow(1.9, 2, 1)).toEqual({ w0: 1, w: 1 })
    expect(pathWindow(1, 2, 5)).toEqual({ w0: 0, w: 2 })
  })

  it('the anatomy gives the cord and every nerve point a path through its own place', () => {
    const { c, meta } = record(3000)
    const a = anatomy(c, meta, sampleCrown(64))
    const flowP = a.flowP as Float32Array
    const paths = a.paths as Float32Array
    expect(paths.length % (PATH_N * 4)).toBe(0)
    let cord = 0
    let nerve = 0
    let worst = 0
    for (let i = 0; i < c.n; i++) {
      const p1 = flowP[i * 2] ?? 0
      if (p1 < 0.5) continue
      const p = Math.round(p1) - 1
      if (p === 0) cord++
      else nerve++
      // its place on the path lies where the point is (up to the bundle's width)
      const on = pathAt(paths, p, flowP[i * 2 + 1] ?? 0).at
      const at: [number, number, number] = [
        a.target[i * 4] ?? 0,
        a.target[i * 4 + 1] ?? 0,
        a.target[i * 4 + 2] ?? 0,
      ]
      const off = Math.hypot(at[0] - on[0], at[1] - on[1], at[2] - on[2])
      worst = Math.max(worst, off)
      expect(distToPath(paths, p, at)).toBeLessThan(0.15)
    }
    expect(cord).toBeGreaterThan(0)
    expect(nerve).toBeGreaterThan(0)
    expect(worst).toBeLessThan(0.15)
    // the cord's path runs up: from its tip to the brainstem
    const start = pathAt(paths, 0, 0).at
    const end = pathAt(paths, 0, 1e9).at
    expect(end[1]).toBeGreaterThan(start[1] + 3)
  })

  it('a tracer on a bent branch stays on the branch while it travels (CPU reference)', () => {
    // one path with a right-angle bend; 200 points on it, settled
    const N = 200
    const paths = new Float32Array(PATH_N * 4)
    const L = resamplePath([0, 0, 0, 1, 0, 0, 1, 1, 0], paths, 0)
    const pos = new Float32Array(N * 4)
    const meta = new Uint32Array(N * 4)
    const flowP = new Float32Array(N * 2)
    for (let i = 0; i < N; i++) {
      const s0 = (i / (N - 1)) * L
      const on = pathAt(paths, 0, s0).at
      pos.set([on[0], on[1], on[2], 1], i * 4)
      meta.set([i, 0, 0, 0], i * 4)
      flowP.set([1, s0], i * 2)
    }
    const u: SimUniforms = {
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
      flowShare: 1,
      // as fast as the anatomy's comets in the app (radius ≈ 5): on the spring alone they lagged
      // 0.7 units behind and cut the bend
      flowLen: 1.2,
      flowSpeed: 3,
      flowMode: 3,
      flowCenter: [0, 0, 0],
      pathsOn: true,
    }
    let s: SimState = {
      pos,
      vel: new Float32Array(N * 4),
      tA: pos.slice(),
      tB: pos.slice(),
      meta,
      flowP,
      paths,
    }
    let moved = 0
    for (let k = 0; k < 240; k++) {
      const out = { pos: new Float32Array(N * 4), vel: new Float32Array(N * 4) }
      cpuStep(s, 1 / 120, { ...u, time: 10 + k / 120 }, out)
      s = { ...s, pos: out.pos, vel: out.vel }
    }
    for (let i = 0; i < N; i++) {
      const at: [number, number, number] = [s.pos[i * 4] ?? 0, s.pos[i * 4 + 1] ?? 0, s.pos[i * 4 + 2] ?? 0]
      // on the bent path (the spring lags a little at the corner), never on the straight line
      // from the start through the corner
      expect(distToPath(paths, 0, at)).toBeLessThan(0.04)
      moved += Math.hypot(at[0] - (pos[i * 4] ?? 0), at[1] - (pos[i * 4 + 1] ?? 0))
    }
    expect(moved / N).toBeGreaterThan(0.05)
  })
})
