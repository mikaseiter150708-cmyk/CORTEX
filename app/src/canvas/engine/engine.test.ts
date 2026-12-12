// CPU-side checks of the engine math (09 §13): curl field is divergence-free, springs are stable and
// settle as the presets promise, half-float packing round-trips, governor steps down on slow frames.
import { describe, expect, it } from 'vitest'
import { staggerDelays, toHalf, type Layout } from './Engine'
import { springStep } from './math'
import { parseColor } from './palette'
import { Governor } from './quality/Governor'
import { damping, SPRINGS } from './sim/Sim'
import { curlNoise, snoiseGrad } from './sim/noise'

function fromHalf(h: number): number {
  const s = h & 0x8000 ? -1 : 1
  const e = (h >> 10) & 0x1f
  const m = h & 0x3ff
  if (e === 0) return s * Math.pow(2, -14) * (m / 1024)
  if (e === 31) return m === 0 ? s * Infinity : NaN
  return s * Math.pow(2, e - 15) * (1 + m / 1024)
}

describe('noise', () => {
  it('gradient matches finite differences', () => {
    const p: [number, number, number] = [0.37, -1.21, 2.05]
    const [gx, gy, gz] = snoiseGrad(...p)
    const e = 1e-4
    const f = (x: number, y: number, z: number): number => snoiseGrad(x, y, z)[3]
    const nx = (f(p[0] + e, p[1], p[2]) - f(p[0] - e, p[1], p[2])) / (2 * e)
    const ny = (f(p[0], p[1] + e, p[2]) - f(p[0], p[1] - e, p[2])) / (2 * e)
    const nz = (f(p[0], p[1], p[2] + e) - f(p[0], p[1], p[2] - e)) / (2 * e)
    expect(gx).toBeCloseTo(nx, 3)
    expect(gy).toBeCloseTo(ny, 3)
    expect(gz).toBeCloseTo(nz, 3)
  })

  it('curl field has no divergence (swarms, not clumps)', () => {
    const e = 1e-3
    for (const p of [
      [0.1, 0.2, 0.3],
      [1.7, -0.4, 0.9],
      [-2.2, 3.1, -0.6],
    ] as [number, number, number][]) {
      const dx = (curlNoise(p[0] + e, p[1], p[2])[0] - curlNoise(p[0] - e, p[1], p[2])[0]) / (2 * e)
      const dy = (curlNoise(p[0], p[1] + e, p[2])[1] - curlNoise(p[0], p[1] - e, p[2])[1]) / (2 * e)
      const dz = (curlNoise(p[0], p[1], p[2] + e)[2] - curlNoise(p[0], p[1], p[2] - e)[2]) / (2 * e)
      expect(Math.abs(dx + dy + dz)).toBeLessThan(1e-2)
    }
  })
})

describe('springs', () => {
  it('every preset is stable at h = 1/120 (k·h² ≪ 1)', () => {
    for (const s of Object.values(SPRINGS)) expect(s.k / 14_400).toBeLessThan(0.03)
  })

  it('morph preset overshoots about 4 % and settles', () => {
    const { k, zeta } = SPRINGS.morph
    const c = damping(SPRINGS.morph)
    let x = 0
    let v = 0
    let peak = 0
    for (let i = 0; i < 240; i++) {
      const a = -k * (x - 1) - c * v
      v += a / 120
      x += v / 120
      peak = Math.max(peak, x)
    }
    expect(zeta).toBeCloseTo(0.72)
    expect(peak - 1).toBeGreaterThan(0.02)
    expect(peak - 1).toBeLessThan(0.06)
    expect(Math.abs(x - 1)).toBeLessThan(1e-3)
  })

  it('camera spring reaches 5 % in about 0.75 s (09 §2.2: ≈ 4/(ζ√k))', () => {
    let x = 0
    let v = 0
    let t = 0
    while (Math.abs(x - 1) > 0.05 && t < 3) {
      ;[x, v] = springStep(x, v, 1, 40, 1, 1 / 120)
      t += 1 / 120
    }
    expect(t).toBeGreaterThan(0.4)
    expect(t).toBeLessThan(0.9)
  })
})

describe('packing and stagger', () => {
  it('half floats round-trip sizes and delays', () => {
    for (const f of [0, 0.35, 1, 1.9, 2.6, 0.05]) expect(fromHalf(toHalf(f))).toBeCloseTo(f, 2)
  })

  it('delays grow with distance from the cause and stay within 350 ms', () => {
    const n = 1000
    const target = new Float32Array(n * 4)
    for (let i = 0; i < n; i++) target.set([i / n, 0, 0, 1], i * 4)
    const l: Layout = {
      count: n,
      target,
      color: new Uint8Array(n),
      size: new Float32Array(n).fill(1),
      baseSize: 2,
      radius: 1,
      home: { target: [0, 0, 0], distance: 1, yaw: 0, pitch: 0, fovY: 1, panX: 0, panY: 0 },
    }
    const d = staggerDelays(l, n, [0, 0, 0], false)
    expect(Math.max(...d)).toBeLessThanOrEqual(0.35)
    expect((d[0] ?? 1) < (d[n - 1] ?? 0)).toBe(true)
  })
})

describe('palette and governor', () => {
  it('parses token colours', () => {
    expect(parseColor(['#', '7b5cff'].join(''))).toEqual([123, 92, 255, 255])
    expect(parseColor('rgba(255, 255, 255, 0.5)')).toEqual([255, 255, 255, 128])
  })

  it('steps down after slow frames and never below Q0', () => {
    const g = new Governor()
    let t = 0
    for (let i = 0; i < 200; i++) {
      t += 16.7
      g.onFrame(16.7, t)
    }
    expect(g.current.name).toBe('Q4')
    for (let i = 0; i < 2000; i++) {
      t += 40
      g.onFrame(40, t)
    }
    expect(g.current.name).toBe('Q0')
  })
})

describe('memory pressure and quality (spec 20 §3.6)', () => {
  it('takes one level off only while the pressure is critical', async () => {
    const { Governor } = await import('./quality/Governor')
    const g = new Governor()
    const before = g.current.name
    g.pressureDrop = 1
    expect(g.current.name).not.toBe(before)
    g.pressureDrop = 0
    expect(g.current.name).toBe(before)
    // never below the lowest level
    g.cap = 0
    g.pressureDrop = 1
    expect(g.current.name).toBe('Q0')
  })
})
