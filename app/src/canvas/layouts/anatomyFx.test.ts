// Spec 16 acceptance tests of the anatomy polish (phase 6) that run without a GPU: the 31 spinal
// segments (test 11), streams on the nerve paths (14), firing along the brain's net (15), the cut plane
// (17), the explosion with its spring and without overlap (18), the level-of-detail cross-fade (19),
// the fallback on weak hardware (20) and the tone curve (2.4). The atlas files are read as they are.
import { describe, expect, it } from 'vitest'
import { parseBrainPaths } from '../../boot/filmPlan'
import { branchSlot, cordPoint, cordRadius, sampleCrown } from './anatomy'
import {
  EXPLODE_GLSL,
  Fade,
  LOD_FADE,
  PART,
  SPINAL_SEGMENTS,
  TONE_KNEE,
  WEAK_SECONDS,
  auxBytes,
  explodeOffset,
  explodeSpring,
  lobeOf,
  lodGoal,
  nearestOnNet,
  nerveName,
  netRoute,
  octDecode,
  octEncode,
  polyDistance,
  regionCode,
  sectionPlane,
  segmentAt,
  streamPositions,
  toneAgx,
  weakStep,
  type StreamPath,
  type V3,
} from './anatomyFx'

const FS = 'node:fs'
const fs = (await import(/* @vite-ignore */ FS)) as {
  readFileSync: (
    p: URL,
    enc?: 'utf8',
  ) => { buffer: ArrayBuffer; byteOffset: number; byteLength: number } & string
}
// the files beside the app (vitest may hand this module a non-file URL, so build the path from cwd)
const CWD = (globalThis as unknown as { process: { cwd: () => string } }).process.cwd()
const at = (f: string): URL => new URL(f, `file://${CWD}/src/canvas/layouts/`)
const bytes = (f: string): ArrayBuffer => {
  const b = fs.readFileSync(at(f))
  return b.buffer.slice(b.byteOffset, b.byteOffset + b.byteLength)
}
const atlasJson = JSON.parse(fs.readFileSync(at('../../../../assets/anatomy/anatomy.json'), 'utf8')) as {
  regions: { name: string; group: string }[]
  samples: { count: number; sets: { group: string; start: number; count: number }[] }
}

describe('spec 16 test 11: 31 spinal nerve pairs at their segments', () => {
  it('the cord carries the 31 segments in order, top to bottom', () => {
    expect(SPINAL_SEGMENTS).toHaveLength(31)
    const seen: number[] = []
    for (let u = 0; u <= 1.0001; u += 0.0005) {
      const s = segmentAt(u)
      if (s >= 0 && seen[seen.length - 1] !== s) seen.push(s)
    }
    expect(seen).toEqual(Array.from({ length: 31 }, (_, i) => i))
    expect(segmentAt(0.03)).toBe(-1) // the brainstem has no spinal segment
  })
  it('the arm branch leaves the cord in the brachial plexus (C5–T1)', () => {
    const arm = branchSlot(0).u
    const seg = SPINAL_SEGMENTS[segmentAt(arm)] ?? ''
    expect(['C5', 'C6', 'C7', 'C8', 'T1']).toContain(seg)
    expect(nerveName(arm, 'arm')).toBe('Brachial plexus · C5–T1')
    expect(nerveName(branchSlot(5).u, 'trunk')).toMatch(/^Intercostal nerve · T\d+$/)
  })
})

describe('spec 16 test 14: streams follow the nerve paths', () => {
  it('every stream particle stays within the radius of its path', () => {
    const cord: number[] = []
    for (let u = 1; u >= 0; u -= 0.01) cord.push(...cordPoint(u))
    const paths: StreamPath[] = [
      { poly: Float32Array.from(cord), radius: cordRadius(1), part: PART.cord, weight: 1 },
      {
        poly: Float32Array.from([0.4, -1, 0, -0.4, -1.3, 0.05, -1.1, -1.8, 0.1]),
        radius: 0.006,
        part: PART.nerve,
        weight: 0.5,
      },
    ]
    const out = new Float32Array(4 * 4000)
    const parts = new Uint8Array(4000)
    for (const t of [0, 1.7, 12.3, 60]) {
      const n = streamPositions(paths, t, out, 18, parts)
      expect(n).toBeGreaterThan(50)
      for (let i = 0; i < n; i++) {
        const path = parts[i] === PART.cord ? paths[0] : paths[1]
        if (path === undefined) throw new Error('no path')
        const q: V3 = [out[i * 4] ?? 0, out[i * 4 + 1] ?? 0, out[i * 4 + 2] ?? 0]
        expect(polyDistance(path.poly, q)).toBeLessThanOrEqual(path.radius + 1e-6)
      }
    }
  })
  it('the particles move along the path as time runs (old end → new end)', () => {
    const p: StreamPath = {
      poly: Float32Array.from([0, -4, 0, 0, 0, 0]),
      radius: 0.01,
      part: PART.cord,
      weight: 1,
    }
    const a = new Float32Array(400)
    const b = new Float32Array(400)
    streamPositions([p], 1, a)
    streamPositions([p], 1.1, b)
    // most particles rose (towards the brain); a few wrapped round to the start
    let up = 0
    for (let i = 0; i < 50; i++) if ((b[i * 4 + 1] ?? 0) > (a[i * 4 + 1] ?? 0)) up++
    expect(up).toBeGreaterThan(40)
  })
})

describe('spec 16 test 15: recall firing runs along the brain’s paths', () => {
  // the page's fit of the atlas into the old brain's box, as the layout worker makes it
  const old = sampleCrown(4096)
  const box = (get: (i: number, k: number) => number, n: number): [V3, V3] => {
    const lo: V3 = [Infinity, Infinity, Infinity]
    const hi: V3 = [-Infinity, -Infinity, -Infinity]
    for (let i = 0; i < n; i++)
      for (let k = 0; k < 3; k++) {
        lo[k] = Math.min(lo[k] ?? 0, get(i, k))
        hi[k] = Math.max(hi[k] ?? 0, get(i, k))
      }
    return [lo, hi]
  }
  const [olo, ohi] = box((i, k) => old[i * 4 + k] ?? 0, old.length / 4)
  const sb = bytes('../../../../assets/anatomy/samples.bin')
  const ap = new Float32Array(sb, 0, 90000 * 3)
  const [alo, ahi] = box((i, k) => ap[i * 3 + k] ?? 0, 90000)
  const mid = (l: V3, h: V3): V3 => [(l[0] + h[0]) / 2, (l[1] + h[1]) / 2, (l[2] + h[2]) / 2]
  const fit = { s: (ohi[0] - olo[0]) / (ahi[0] - alo[0]), from: mid(alo, ahi), to: mid(olo, ohi) }
  const net = parseBrainPaths(bytes('../../boot/brain_paths.bin'), fit)
  it('the route is a chain of points of the net, each step one spacing along a path or onto its parent', () => {
    const a: V3 = [-0.6, 0.4, 0.5]
    const b: V3 = [0.7, 0.2, -0.4]
    const r = netRoute(net, a, b)
    expect(r.length).toBeGreaterThan(30)
    // every point of the route is a point of the net
    const onNet = new Set<string>()
    for (let i = 0; i < net.pts.length; i += 8)
      onNet.add(`${String(net.pts[i])},${String(net.pts[i + 1])},${String(net.pts[i + 2])}`)
    for (let i = 0; i < r.length; i += 3)
      expect(onNet.has(`${String(r[i])},${String(r[i + 1])},${String(r[i + 2])}`)).toBe(true)
    // it starts and ends at the net points nearest the two regions
    const [pa, ja] = nearestOnNet(net, a)
    const [pb, jb] = nearestOnNet(net, b)
    const first = ((net.first[pa] ?? 0) + ja) * 8
    const last = ((net.first[pb] ?? 0) + jb) * 8
    expect([r[0], r[1], r[2]]).toEqual([net.pts[first], net.pts[first + 1], net.pts[first + 2]])
    expect([r[r.length - 3], r[r.length - 2], r[r.length - 1]]).toEqual([
      net.pts[last],
      net.pts[last + 1],
      net.pts[last + 2],
    ])
    // it runs along the paths: almost all of its length is steps of one spacing; the few hops from a
    // path's start onto its parent (the net's own joins) are short and a small share of the route
    let total = 0
    let hops = 0
    let maxStep = 0
    for (let i = 3; i < r.length; i += 3) {
      const d = Math.hypot(
        (r[i] ?? 0) - (r[i - 3] ?? 0),
        (r[i + 1] ?? 0) - (r[i - 2] ?? 0),
        (r[i + 2] ?? 0) - (r[i - 1] ?? 0),
      )
      total += d
      maxStep = Math.max(maxStep, d)
      if (d > 0.06) hops += d
    }
    expect(hops / total).toBeLessThan(0.15)
    expect(maxStep).toBeLessThan(0.35)
  })
})

describe('spec 16 test 17: the cut plane', () => {
  const box = { min: [-1, -0.7, -0.9] as V3, max: [1.2, 0.8, 0.9] as V3 }
  it('sagittal, coronal and axial cut across the brain where the slider says', () => {
    expect(sectionPlane('sagittal', 0, box)).toEqual([0, 0, 1, 0])
    const [nx, , , d] = sectionPlane('coronal', 0, box)
    expect(nx).toBe(-1) // the front (anterior −x) goes
    expect(-d).toBeCloseTo(0.1)
    const ax = sectionPlane('axial', 1, box)
    expect(ax[1]).toBe(1)
    expect(ax[3]).toBeLessThan(0.8)
    expect(ax[3]).toBeGreaterThan(0.6)
  })
})

describe('spec 16 test 18: explosion with a spring, and back, without overlap', () => {
  it('springs out to 1 and back to 0 within about a second (Full a little overshoot, Off at once)', () => {
    let x = 0
    let v = 0
    let peak = 0
    let t = 0
    for (; t < 3 && !(t > 0.2 && Math.abs(x - 1) < 0.01 && Math.abs(v) < 0.05); t += 1 / 60) {
      ;[x, v] = explodeSpring(x, v, 1, 1 / 60, 'full')
      peak = Math.max(peak, x)
    }
    expect(t).toBeLessThan(1.5)
    expect(peak).toBeGreaterThan(1.005) // a spring, not a linear fade
    expect(peak).toBeLessThan(1.15)
    for (t = 0; t < 3 && Math.abs(x) > 0.005; t += 1 / 60) [x, v] = explodeSpring(x, v, 0, 1 / 60, 'calm')
    expect(t).toBeLessThan(1.5)
    expect(explodeSpring(0, 0, 1, 1 / 60, 'off')).toEqual([1, 0])
  })
  it('lobes, cerebellum, brainstem and cord move apart: parts that touch at rest no longer touch', () => {
    const buf = bytes('../../../../assets/anatomy/samples.bin')
    const n = atlasJson.samples.count
    const pos = new Float32Array(buf, 0, n * 3)
    const region = new Uint16Array(buf, n * 16, n)
    const cortex = atlasJson.samples.sets.find((x) => x.group === 'cortex')
    if (cortex === undefined) throw new Error('no cortex')
    // in the page's scale (the brain about 2.3 units long, as the layout fits it)
    let lo = Infinity
    let hi = -Infinity
    for (let s = cortex.start; s < cortex.start + cortex.count; s++) {
      lo = Math.min(lo, pos[s * 3] ?? 0)
      hi = Math.max(hi, pos[s * 3] ?? 0)
    }
    const sc = 2.3 / (hi - lo)
    const pts: { p: V3; part: number }[] = []
    for (let s = cortex.start; s < cortex.start + cortex.count; s += 4) {
      const part = lobeOf(atlasJson.regions[region[s] ?? 0]?.name ?? '')
      if (part === PART.limbic) continue
      pts.push({ p: [(pos[s * 3] ?? 0) * sc, (pos[s * 3 + 1] ?? 0) * sc, (pos[s * 3 + 2] ?? 0) * sc], part })
    }
    const contacts = (k: number): number => {
      const moved = pts.map(({ p, part }) => {
        const o = explodeOffset(part, p[2], k)
        return { p: [p[0] + o[0], p[1] + o[1], p[2] + o[2]] as V3, part }
      })
      const cell = 0.03
      const grid = new Map<string, number[]>()
      moved.forEach((m, i) => {
        const key = m.p.map((v) => Math.floor(v / cell)).join(',')
        const l = grid.get(key)
        if (l === undefined) grid.set(key, [i])
        else l.push(i)
      })
      let c = 0
      moved.forEach((m) => {
        const base = m.p.map((v) => Math.floor(v / cell))
        for (let dx = -1; dx <= 1; dx++)
          for (let dy = -1; dy <= 1; dy++)
            for (let dz = -1; dz <= 1; dz++)
              for (const j of grid.get(
                `${String((base[0] ?? 0) + dx)},${String((base[1] ?? 0) + dy)},${String((base[2] ?? 0) + dz)}`,
              ) ?? []) {
                const o = moved[j]
                if (o === undefined || o.part === m.part) continue
                if (Math.hypot(o.p[0] - m.p[0], o.p[1] - m.p[1], o.p[2] - m.p[2]) < cell) c++
              }
      })
      return c
    }
    const rest = contacts(0)
    const apart = contacts(1)
    expect(rest).toBeGreaterThan(500)
    expect(apart).toBe(0)
  })
  it('the shader carries the same table', () => {
    expect(EXPLODE_GLSL).toContain('const vec3 EXPLODE_DIR[10]')
    expect(explodeOffset(PART.cord, 0, 1)[1]).toBeLessThan(0)
  })
})

describe('spec 16 test 19: the level of detail changes without a jump', () => {
  it('cross-fades over at least 150 ms on an S-curve, never in one frame', () => {
    expect(LOD_FADE * 1000).toBeGreaterThanOrEqual(150)
    const f = new Fade(0)
    f.set(1, 10)
    const seen: number[] = []
    for (let t = 10; t <= 10 + LOD_FADE + 0.05; t += 1 / 60) seen.push(f.at(t))
    let maxStep = 0
    for (let i = 1; i < seen.length; i++) maxStep = Math.max(maxStep, (seen[i] ?? 0) - (seen[i - 1] ?? 0))
    expect(maxStep).toBeLessThan(0.1) // ≥ 10 frames for the whole change
    expect(seen[seen.length - 1]).toBeCloseTo(1)
    const half = seen.findIndex((v) => v >= 0.5)
    expect(half / 60).toBeGreaterThanOrEqual(0.15)
  })
  it('goes fine near, coarse far, with hysteresis so it does not flicker at the edge', () => {
    expect(lodGoal(0.5, 1, 0)).toBe(1)
    expect(lodGoal(0.6, 1, 0)).toBe(0)
    expect(lodGoal(0.6, 1, 1)).toBe(1)
    expect(lodGoal(0.7, 1, 1)).toBe(0)
  })
})

describe('spec 16 test 20: weak hardware falls back once', () => {
  it('Q1 or lower for a few seconds in the anatomy switches it on, once, and it stays', () => {
    let s = { since: -1, weak: false }
    s = weakStep(s, true, 1, 0)
    expect(s.weak).toBe(false)
    s = weakStep(s, true, 1, WEAK_SECONDS - 0.1)
    expect(s.weak).toBe(false)
    s = weakStep(s, true, 0, WEAK_SECONDS)
    expect(s.weak).toBe(true)
    expect(weakStep(s, true, 5, 100).weak).toBe(true)
    // a short dip does not count, nor a slow frame outside the anatomy
    let d = weakStep({ since: -1, weak: false }, true, 1, 0)
    d = weakStep(d, true, 3, 1)
    d = weakStep(d, true, 1, 2)
    expect(weakStep(d, true, 1, 5).weak).toBe(false)
    expect(weakStep({ since: 0, weak: false }, false, 0, 50).weak).toBe(false)
  })
})

describe('16 §2.4 light and tone', () => {
  it('normals survive the two-byte encoding', () => {
    for (const n of [
      [0, 0, 1],
      [0.6, -0.8, 0],
      [-0.2, 0.3, -0.93],
    ] as V3[]) {
      const l = Math.hypot(...n)
      const [a, b] = octEncode(n[0] / l, n[1] / l, n[2] / l)
      const d = octDecode(a, b)
      expect(d[0] * (n[0] / l) + d[1] * (n[1] / l) + d[2] * (n[2] / l)).toBeGreaterThan(0.995)
    }
    const out = new Uint8Array(8)
    auxBytes(out, 1, null, PART.cerebellum, 1, regionCode(3))
    expect([out[4], out[5], out[6], out[7]]).toEqual([0, 0, PART.cerebellum | (15 << 4), 4])
  })
  it('the AgX-like curve keeps colours below the knee, never clips and keeps the hue', () => {
    expect(toneAgx([0.5, 0.2, 0.1])).toEqual([0.5, 0.2, 0.1])
    let prev = 0
    for (let m = TONE_KNEE; m < 20; m += 0.1) {
      const [r] = toneAgx([m, m * 0.5, m * 0.2])
      expect(r).toBeLessThanOrEqual(1)
      if (m < 6) expect(r).toBeLessThan(1)
      expect(r).toBeGreaterThanOrEqual(prev)
      prev = r
    }
    const [r, g] = toneAgx([0.9, 0.45, 0.1])
    expect(g / r).toBeCloseTo(0.5, 2)
  })
})
