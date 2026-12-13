// Flow (VIEW → MOTION → Flow, 09 §1.6 F_signature) on the CPU reference of the simulation step: the
// points keep travelling along their form while the form stays readable; Calm keeps less, Off none.
import { describe, expect, it } from 'vitest'
import { flowLevel, trailKeep, trailsOn } from '../Engine'
import { cpuStep, flowDir, flowMove, hash01, type SimState } from './cpuRef'
import type { SimUniforms } from './Sim'

const N = 400

/** A ring of N points (radius 1 about the origin), settled: positions on their targets, at rest. */
function ring(): SimState {
  const pos = new Float32Array(N * 4)
  const tA = new Float32Array(N * 4)
  const meta = new Uint32Array(N * 4)
  for (let i = 0; i < N; i++) {
    const a = (i / N) * Math.PI * 2
    pos.set([Math.cos(a), Math.sin(a), 0, 1], i * 4)
    tA.set([Math.cos(a), Math.sin(a), 0, 1], i * 4)
    meta.set([i, 0, 0, 0], i * 4)
  }
  return { pos, vel: new Float32Array(N * 4), tA, tB: tA.slice(), meta }
}

function uniforms(flow: number, mode: number): SimUniforms {
  return {
    time: 10,
    morphT0: -100, // the form has long landed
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
    flowAmt: flow,
    flowShare: flow > 0 ? 0.12 + 0.33 * flow : 0,
    flowLen: (0.25 + 0.3 * flow) * 1,
    flowSpeed: (0.12 + 0.5 * flow) * 1,
    flowMode: mode,
    flowCenter: [0, 0, 0],
  }
}

/** Run `steps` steps of 1/120 s; returns the state and how far the points moved in all. */
function run(flow: number, mode: number, steps: number): { s: SimState; moved: number } {
  let s = ring()
  const start = s.pos.slice()
  for (let k = 0; k < steps; k++) {
    const u = { ...uniforms(flow, mode), time: 10 + k / 120 }
    const out = { pos: new Float32Array(N * 4), vel: new Float32Array(N * 4) }
    cpuStep(s, 1 / 120, u, out)
    s = { ...s, pos: out.pos, vel: out.vel }
  }
  let moved = 0
  for (let i = 0; i < N; i++)
    moved += Math.hypot(
      (s.pos[i * 4] ?? 0) - (start[i * 4] ?? 0),
      (s.pos[i * 4 + 1] ?? 0) - (start[i * 4 + 1] ?? 0),
    )
  return { s, moved: moved / N }
}

describe('Flow', () => {
  it('has a level per setting: Strong > Gentle > Off = 0; Calm keeps a third, motion Off none', () => {
    expect(flowLevel('strong', 'full')).toBe(1)
    expect(flowLevel('gentle', 'full')).toBeGreaterThan(0.3)
    expect(flowLevel('gentle', 'full')).toBeLessThan(flowLevel('strong', 'full'))
    expect(flowLevel('off', 'full')).toBe(0)
    expect(flowLevel('strong', 'calm')).toBeCloseTo(0.3, 5)
    expect(flowLevel('strong', 'off')).toBe(0)
  })

  it('Off leaves a settled form where it is; Strong keeps points travelling', () => {
    expect(run(0, 1, 120).moved).toBeLessThan(1e-4)
    expect(run(1, 1, 120).moved).toBeGreaterThan(0.01)
    expect(run(1, 1, 120).moved).toBeGreaterThan(run(0.55, 1, 120).moved)
  })

  it('a ring turns about its centre and its points stay on the ring (the form stays readable)', () => {
    const { s } = run(1, 1, 240)
    for (let i = 0; i < N; i++) {
      const r = Math.hypot(s.pos[i * 4] ?? 0, s.pos[i * 4 + 1] ?? 0)
      expect(Math.abs(r - 1)).toBeLessThan(0.06)
    }
    // a step along the flow from (1, 0) goes up (counter-clockwise), on the arc
    const p = flowMove([1, 0, 0], flowDir([1, 0, 0], 0, uniforms(1, 1)), 0.3, uniforms(1, 1))
    expect(p[1]).toBeGreaterThan(0.25)
    expect(Math.hypot(p[0], p[1])).toBeCloseTo(1, 5)
  })

  it('only a share of the points travel; the rest hold the form', () => {
    const { s } = run(1, 2, 240)
    let still = 0
    for (let i = 0; i < N; i++) {
      const d = Math.hypot(
        (s.pos[i * 4] ?? 0) - (s.tA[i * 4] ?? 0),
        (s.pos[i * 4 + 1] ?? 0) - (s.tA[i * 4 + 1] ?? 0),
      )
      if (d < 1e-3) still++
      // no point is ever further from its own place than the travel length (plus the spring's lag)
      expect(d).toBeLessThan(0.55 / 2 + 0.15)
    }
    const share = Array.from({ length: N }, (_, i) => hash01(i ^ 0x7a31) < 0.45).filter(Boolean).length / N
    expect(still / N).toBeGreaterThan(1 - share - 0.05)
  })

  it('the spinal cord carries points up, the nerves out from the junction', () => {
    const u = uniforms(1, 3)
    expect(flowDir([0.46, -1.6, 0], 64, u)).toEqual([0, 1, 0])
    const nerve = flowDir([1.2, -1.3, 0], 64, u)
    expect(nerve[0]).toBeGreaterThan(0.9)
    const left = flowDir([-0.4, -1.4, 0], 64, u)
    expect(left[0]).toBeLessThan(-0.9)
  })
})

// Trails (VIEW → MOTION → Trails, D-116): the tracers leave fading comet trails
describe('Trails', () => {
  it('belong to Flow Strong at Full motion only: Gentle, Calm and Off have none', () => {
    expect(trailsOn(true, 'strong', 'full')).toBe(true)
    expect(trailsOn(false, 'strong', 'full')).toBe(false)
    expect(trailsOn(true, 'gentle', 'full')).toBe(false)
    expect(trailsOn(true, 'off', 'full')).toBe(false)
    expect(trailsOn(true, 'strong', 'calm')).toBe(false)
    expect(trailsOn(true, 'strong', 'off')).toBe(false)
  })

  it('fade by e^(-dt/tau), faster while the camera moves, and clear on a cut', () => {
    expect(trailKeep(0.42, 0.42)).toBeCloseTo(Math.exp(-1), 6)
    expect(trailKeep(0, 0.42)).toBe(1)
    // a frame at 60 fps keeps most of the light: the trail is about half a second long
    expect(trailKeep(1 / 60, 0.42)).toBeGreaterThan(0.95)
    expect(trailKeep(1 / 60, 0.42, 0.003)).toBeLessThan(trailKeep(1 / 60, 0.42))
    expect(trailKeep(1 / 60, 0.42, 0.2)).toBe(0)
    expect(trailKeep(1 / 60, 0)).toBe(0)
  })
})
