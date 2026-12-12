import { describe, expect, it } from 'vitest'
import {
  along,
  arc,
  beam,
  catmullRom,
  crystalPoints,
  flicker,
  flickerKeyframes,
  FlickerGate,
  flightPath,
  idle,
  pickHubs,
  proofFold,
  quoteAt,
  sealPhase,
} from './motion'

describe('9.23 error flicker', () => {
  it('follows the opacity series of the spec', () => {
    expect(flicker(0, 'full')).toBe(1)
    expect(flicker(40, 'full')).toBeCloseTo(0.2)
    expect(flicker(90, 'full')).toBeCloseTo(0.9)
    expect(flicker(150, 'full')).toBeCloseTo(0.1)
    expect(flicker(260, 'full')).toBeCloseTo(0.7)
    expect(flicker(420, 'full')).toBeNull()
    expect(flicker(100, 'calm')).toBe(0.4)
    expect(flicker(0, 'off')).toBeNull()
    expect(flickerKeyframes('full')?.duration).toBe(420)
    expect(flickerKeyframes('off')).toBeNull()
  })
  it('repeats at most every 10 s per source', () => {
    const g = new FlickerGate()
    expect(g.allow('stamp', 0)).toBe(true)
    expect(g.allow('stamp', 9_999)).toBe(false)
    expect(g.allow('net', 5_000)).toBe(true)
    expect(g.allow('stamp', 10_000)).toBe(true)
  })
})

describe('9.12 time-stamp beam', () => {
  it('grows, holds, fades from the bottom', () => {
    expect(beam(0, 'full')?.height).toBe(0)
    expect(beam(280, 'full')?.height).toBe(1)
    expect(beam(1000, 'full')?.fadeFrom).toBeGreaterThan(0)
    expect(beam(1000, 'full')?.confirmed).toBe(true)
    expect(beam(1280, 'full')).toBeNull()
    expect(beam(0, 'calm')?.height).toBe(1)
    expect(beam(0, 'off')).toBeNull()
  })
})

describe('9.13 proof folds', () => {
  it('lifts, folds both thirds, becomes a seal and flies', () => {
    expect(proofFold(150, 'full')?.phase).toBe('lift')
    expect(proofFold(600, 'full')?.top).toBe(-180)
    expect(proofFold(900, 'full')?.bottom).toBe(180)
    expect(proofFold(1200, 'full')?.seal).toBe(1)
    expect(proofFold(1500, 'full')?.phase).toBe('fly')
    expect(proofFold(1800, 'full')?.phase).toBe('done')
    expect(proofFold(300, 'calm')?.fly).toBeNull()
    expect(proofFold(0, 'off')).toBeNull()
    expect(arc([0, 0], [100, 0], 0)).toEqual([0, 0])
    expect(arc([0, 0], [100, 0], 1)).toEqual([100, 0])
    expect(arc([0, 0], [100, 0], 0.5)[1]).toBeLessThan(0)
  })
})

describe('9.11 seal crystallisation', () => {
  it('runs its five phases in 4.2 s, 1.2 s calm', () => {
    expect(sealPhase(100, 'full')?.phase).toBe('glow')
    expect(sealPhase(1600, 'full')?.phase).toBe('crystal')
    expect(sealPhase(2500, 'full')?.phase).toBe('chain')
    expect(sealPhase(4200, 'full')?.phase).toBe('done')
    expect(sealPhase(700, 'calm')?.phase).toBe('chain')
    expect(sealPhase(0, 'off')).toBeNull()
    const pts = crystalPoints(36)
    expect(pts).toHaveLength(36)
    for (const [x, y, z] of pts) {
      expect(Math.abs(y)).toBeLessThanOrEqual(0.18 + 1e-9)
      expect(Math.hypot(x, z)).toBeLessThanOrEqual(0.14 + 1e-9)
    }
  })
})

describe('9.22 screensaver', () => {
  it('starts after 120 s, never in Off, quotes every 12 s for 6 s', () => {
    expect(idle(119_999, 'full', true)).toBe(false)
    expect(idle(120_000, 'full', true)).toBe(true)
    expect(idle(500_000, 'off', true)).toBe(false)
    expect(idle(500_000, 'full', false)).toBe(false)
    expect(quoteAt(5_000)).toBeNull()
    expect(quoteAt(12_500)).toBe(0)
    expect(quoteAt(19_000)).toBeNull()
    expect(quoteAt(24_100)).toBe(1)
  })
  it('flies through 8 hubs picked by hub score, the same each day', () => {
    const hubs = Array.from({ length: 20 }, (_, i) => ({ id: i, hub: i === 0 ? 0 : i / 20 }))
    const a = pickHubs(hubs, 20261203)
    expect(a).toHaveLength(8)
    expect(new Set(a.map((h) => h.id)).size).toBe(8)
    expect(a.every((h) => h.hub > 0)).toBe(true)
    expect(pickHubs(hubs, 20261203)).toEqual(a)
    const path = catmullRom(
      [
        [0, 0, 0],
        [1, 0, 0],
        [1, 1, 0],
      ],
      8,
    )
    expect(path[0]).toEqual([0, 0, 0])
    expect(path[path.length - 1]).toEqual([1, 1, 0])
    expect(along(path, 0)).toEqual([0, 0, 0])
    const f = flightPath(path, 1000)
    expect(Math.hypot(...f.eye)).toBeCloseTo(0.08, 2)
  })
})
