// Spec 16 test 21 (hover over a region shows its anatomical name and the folder with its count) and
// the firing route through the nerves and the cord (test 15, the part off the brain's net).
import { describe, expect, it, vi } from 'vitest'
import { PART, polyDistance, type StreamPath } from '../layouts/anatomyFx'
import { vizIndex } from '../vizIndex'
import { useViz } from '../vizStore'
import type { Layout } from '../engine/Engine'
import { cardFor, routeBetween, upToHub } from './anatomyView'

// the canvas store asks for "reduce motion" when it loads; jsdom has no matchMedia
vi.hoisted(() => {
  window.matchMedia = ((q: string) => ({
    matches: false,
    media: q,
    addEventListener: () => undefined,
    removeEventListener: () => undefined,
  })) as unknown as typeof window.matchMedia
})

const layout = (groups: number[]): Layout => ({
  count: groups.length,
  dataCount: groups.length,
  target: new Float32Array(groups.length * 4),
  color: new Uint8Array(groups.length),
  size: new Float32Array(groups.length),
  group: Uint32Array.from(groups),
  home: { target: [0, 0, 0], distance: 4, yaw: 0, pitch: 0, fovY: 0.6, panX: 0, panY: 0 },
  baseSize: 2.6,
  radius: 2.4,
})

describe('spec 16 test 21: the region card', () => {
  it('names the region anatomically and its folder with the count; a nerve names its source', () => {
    vizIndex.layout = layout([0, 0, 1000, 1001])
    vizIndex.layers = Uint8Array.from([3, 3, 0, 0])
    useViz.setState({
      form: 'anatomy',
      anchors: [
        {
          key: 's1',
          label: 'Business',
          x: 0,
          y: 0,
          z: 0,
          count: 4049,
          kind: 'region',
          g: 0,
          anat: 'Superior frontal gyrus · Frontal lobe',
          part: PART.frontal,
        },
        {
          key: 'branch0',
          label: 'Claude Code',
          x: 0,
          y: 0,
          z: 0,
          count: 1203,
          kind: 'branch',
          g: 1001,
          anat: 'Brachial plexus · C5–T1',
          part: PART.nerve,
        },
      ],
    })
    expect(cardFor(1)).toEqual({
      anat: 'Superior frontal gyrus · Frontal lobe',
      label: 'Business',
      count: 4049,
      // a region's count is its entries, the number Numbers shows (D-119)
      unit: 'entries',
    })
    expect(cardFor(3)).toEqual({
      anat: 'Brachial plexus · C5–T1',
      label: 'Claude Code',
      count: 1203,
      unit: 'entries',
    })
    expect(cardFor(2)?.anat).toBe('Spinal cord · C1–Co1')
    expect(cardFor(2)?.count).toBe(1)
    useViz.setState({ form: 'grid' })
    expect(cardFor(1)).toBeNull()
  })
})

describe('spec 16 test 15: firing through nerve, cord and back', () => {
  const cord = Float32Array.from([0.4, -4, 0, 0.42, -2, 0, 0.45, -1, 0, 0.4, -0.55, 0])
  const branch = Float32Array.from([-1.2, -1.6, 0.1, -0.5, -1.15, 0.05, 0.44, -1.1, 0])
  const streams: StreamPath[] = [
    { poly: cord, radius: 0.04, part: PART.cord, weight: 1, g: 1000 },
    { poly: branch, radius: 0.006, part: PART.nerve, weight: 1, g: 1001, rootU: 0.12 },
  ]
  it('from a nerve it runs in along the nerve and up the cord to the brainstem', () => {
    const r = upToHub(1001, [-1.2, -1.6, 0.1], streams, null)
    expect(r).not.toBeNull()
    if (r === null) return
    for (let i = 0; i < r.length; i += 3) {
      const q: [number, number, number] = [r[i] ?? 0, r[i + 1] ?? 0, r[i + 2] ?? 0]
      expect(Math.min(polyDistance(branch, q), polyDistance(cord, q))).toBeLessThan(1e-6)
    }
    expect([r[r.length - 3], r[r.length - 2]]).toEqual([cord[9], cord[10]])
  })
  it('between a nerve and the cord it goes up one and down the other, along the paths', () => {
    const r = routeBetween(1001, [-1.2, -1.6, 0.1], 1000, [0.42, -2, 0], streams, null)
    expect(r).not.toBeNull()
    if (r === null) return
    expect(r[r.length - 3]).toBeCloseTo(0.42)
    expect(r[r.length - 2]).toBeCloseTo(-2)
  })
})
