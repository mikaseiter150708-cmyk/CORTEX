// The start film's plan (spec 21 §2 act A, §3): real lines only, a net that grows outward from one seed
// as a front (heads still moving at 1.5 s, the last lines closing by 2.4 s).
import { describe, expect, it } from 'vitest'
import text from './codelines.txt?raw'
import {
  actAInstances,
  hubNet,
  Instances,
  KIND,
  netImpulses,
  planPaths,
  seeded,
  T,
  unwarp,
  warp,
  type BrainPaths,
} from './filmPlan'

/** A small net: 72 paths, each growing from an earlier one, with their distance from the seed. */
function net(): BrainPaths {
  const count = 72
  const n = new Uint16Array(count).fill(20)
  const first = Uint32Array.from({ length: count }, (_, i) => i * 20)
  const flags = new Uint8Array(count)
  const parent = new Int16Array(count)
  const parentPt = new Uint16Array(count)
  const dist = new Float32Array(count)
  const rand = seeded(3)
  for (let p = 0; p < count; p++) {
    if (p === 0) parent[p] = -1
    else {
      parent[p] = Math.floor(rand() * p)
      parentPt[p] = Math.floor(rand() * 20)
      dist[p] = (dist[parent[p] ?? 0] ?? 0) + (parentPt[p] ?? 0) * 0.02
    }
  }
  const pts = new Float32Array(count * 20 * 8)
  for (let i = 0; i < count * 20; i++) pts[i * 8] = (i % 20) * 0.02
  return { count, first, n, flags, parent, parentPt, dist, spacing: new Float32Array(count).fill(0.02), pts }
}

describe('start film plan (21 act A)', () => {
  const lines = text.split('\n').filter((l) => l !== '')
  const b = net()
  const plans = planPaths(
    b,
    72,
    lines,
    seeded(7),
    380,
    (p) => (p % 3 === 0 ? -1 : 1),
    (p) => p / 71,
  )

  it('draws only real lines of codelines.txt', () => {
    const real = new Set(lines)
    for (const p of plans) expect(real.has(p.line)).toBe(true)
  })

  it('grows as a front: a path starts no earlier than the one it grows from', () => {
    for (const p of plans) {
      expect(p.start).toBeGreaterThanOrEqual(T.linesFrom - 1e-9)
      const par = b.parent[p.path] ?? -1
      const pp = plans.find((q) => q.path === par)
      if (pp !== undefined) expect(p.start).toBeGreaterThanOrEqual(pp.start - 0.031)
    }
  })

  it('keeps heads moving outward at 1.5 s and closes the net by 2,400 ms', () => {
    expect(plans.some((p) => p.start <= 1.5 && p.end >= 1.5)).toBe(true)
    expect(plans.some((p) => p.start > 1.5)).toBe(true)
    const last = Math.max(...plans.map((p) => p.end))
    expect(last).toBeLessThanOrEqual(2.4)
    expect(last).toBeGreaterThan(2.0)
  })

  it('lays right-to-left paths backwards so they read left to right', () => {
    expect(plans.filter((p) => p.rev).length).toBeGreaterThan(0)
    const inst = actAInstances(plans, (ch) => (ch === ' ' ? -1 : 1), seeded(1))
    expect(inst.glyphs).toBe(plans.reduce((s, p) => s + p.line.replace(/ /g, '').length, 0))
    expect(inst.data[0]).toBe(KIND.glyph)
  })

  it('maps A and B into 1.2 s in the short form and back', () => {
    expect(warp(0.8, true)).toBeCloseTo(T.aEnd)
    expect(warp(1.2, true)).toBeCloseTo(T.bEnd)
    expect(unwarp(warp(0.5, true), true)).toBeCloseTo(0.5)
    expect(warp(3, false)).toBe(3)
  })
})

describe('start film net (21 act B, critic round 2: a net of nodes, not a starfield)', () => {
  // 3,000 nodes in a unit ball
  const rand = seeded(5)
  const N = 3000
  const pos = new Float32Array(N * 4)
  for (let i = 0; i < N; i++) {
    let x = 0
    let y = 0
    let z = 0
    do {
      x = rand() * 2 - 1
      y = rand() * 2 - 1
      z = rand() * 2 - 1
    } while (x * x + y * y + z * z > 1)
    pos.set([x, y, z, 1], i * 4)
  }
  const cell = 0.25
  const net = hubNet(pos, N, cell, 0.75, seeded(9), (i) => (pos[i * 4 + 1] ?? 0) > -0.8)

  it('keeps at most one hub per cell, only where hubs are allowed', () => {
    const cells = new Set(
      net.idx.map((i) => [0, 1, 2].map((k) => Math.floor((pos[i * 4 + k] ?? 0) / cell)).join()),
    )
    expect(cells.size).toBe(net.idx.length)
    expect(net.idx.length).toBeGreaterThan(50)
    for (const i of net.idx) expect(pos[i * 4 + 1]).toBeGreaterThan(-0.8)
  })

  it('joins each hub to near hubs only, every fibre once', () => {
    const seen = new Set<string>()
    for (const [a, b] of net.edges) {
      expect(a).toBeLessThan(b)
      expect(seen.has(`${String(a)}-${String(b)}`)).toBe(false)
      seen.add(`${String(a)}-${String(b)}`)
      const ia = net.idx[a] ?? 0
      const ib = net.idx[b] ?? 0
      const d = Math.hypot(...[0, 1, 2].map((k) => (pos[ia * 4 + k] ?? 0) - (pos[ib * 4 + k] ?? 0)))
      expect(d).toBeLessThan(2.4 * cell)
      expect(net.nbr[a]).toContain(b)
      expect(net.nbr[b]).toContain(a)
    }
    expect(net.edges.length).toBeGreaterThan(net.idx.length)
  })

  it('sends impulses along fibres, hop after hop', () => {
    const inst = new Instances(64)
    netImpulses(inst, net, pos, 20, T.beat, seeded(2))
    expect(inst.count).toBeGreaterThan(20)
    for (let k = 0; k < inst.count; k++) {
      const o = k * 12
      expect(inst.data[o]).toBe(KIND.impulse)
      // the hop's start lies on a hub
      const at = [1, 2, 3].map((j) => inst.data[o + j] ?? 0)
      expect(
        net.idx.some((i) => [0, 1, 2].every((j) => Math.abs((pos[i * 4 + j] ?? 0) - (at[j] ?? 0)) < 1e-6)),
      ).toBe(true)
    }
  })
})
