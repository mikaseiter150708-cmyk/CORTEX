// Spec 16 §1.1 for the flat views (D-095): seen from the front an ANSWERS or Range view is the flat,
// readable chart; tilted, its depth grows in. The camera scales world z about its target in viewProj.
import { describe, expect, it } from 'vitest'
import { Camera, flatDepth, FLAT_TILT_FULL, FLAT_TILT_NONE } from './Camera'

const DEG = Math.PI / 180
const home = {
  target: [0, 0, 0] as [number, number, number],
  distance: 5,
  yaw: 0,
  pitch: 0,
  fovY: 35 * DEG,
  panX: 0,
  panY: 0,
}
const project = (m: Float32Array, p: [number, number, number]): [number, number] => {
  const x = (m[0] ?? 0) * p[0] + (m[4] ?? 0) * p[1] + (m[8] ?? 0) * p[2] + (m[12] ?? 0)
  const y = (m[1] ?? 0) * p[0] + (m[5] ?? 0) * p[1] + (m[9] ?? 0) * p[2] + (m[13] ?? 0)
  const w = (m[3] ?? 0) * p[0] + (m[7] ?? 0) * p[1] + (m[11] ?? 0) * p[2] + (m[15] ?? 0)
  return [x / w, y / w]
}

describe('a flat view gains depth as it is tilted (spec 16 §1.1, D-095)', () => {
  it('no depth from the front, all of it from 22° on, smooth in between', () => {
    expect(flatDepth(0, 0)).toBe(0)
    expect(flatDepth(FLAT_TILT_NONE * 0.9, 0)).toBe(0)
    expect(flatDepth(FLAT_TILT_FULL, 0)).toBeCloseTo(1, 9)
    expect(flatDepth(38 * DEG, -24 * DEG)).toBeCloseTo(1, 9)
    const mid = flatDepth(12 * DEG, 0)
    expect(mid).toBeGreaterThan(0.2)
    expect(mid).toBeLessThan(0.8)
    // the back side and the sides count as tilted too
    expect(flatDepth(Math.PI, 0)).toBeCloseTo(1, 9)
  })

  it('from the front a point keeps its place whatever its depth: the chart is exactly flat', () => {
    const c = new Camera(home)
    c.flatPlane = true
    c.update(0, 0, 1440, 900)
    expect(c.depthScale).toBeLessThan(0.01)
    const a = project(c.viewProj, [0.6, 0.3, 0])
    const b = project(c.viewProj, [0.6, 0.3, 0.4])
    expect(Math.hypot(a[0] - b[0], a[1] - b[1])).toBeLessThan(1e-3)
  })

  it('tilted, depth separates on screen; other forms never change', () => {
    const c = new Camera({ ...home, yaw: 38 * DEG, pitch: -24 * DEG })
    c.flatPlane = true
    c.update(0, 0, 1440, 900)
    expect(c.depthScale).toBeCloseTo(1, 6)
    const a = project(c.viewProj, [0.6, 0.3, 0])
    const b = project(c.viewProj, [0.6, 0.3, 0.4])
    expect(Math.hypot(a[0] - b[0], a[1] - b[1])).toBeGreaterThan(0.05)
    const brain = new Camera(home)
    brain.update(0, 0, 1440, 900)
    expect(brain.depthScale).toBe(1)
  })
})
