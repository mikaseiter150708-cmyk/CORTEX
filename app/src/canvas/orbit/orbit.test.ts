// Spec 16 tests 1, 3 and 4 for the flat views turned in space (phase 6: Constellation, Code Swarm,
// Mind Map): mouse drag and arrow keys turn them, `0` brings back the front view, the swing stops
// within 1.0–1.5 s (Off at once), the pitch never passes ±89°.
import { describe, expect, it } from 'vitest'
import {
  ORBIT_FRONT,
  PITCH_LIMIT,
  angleText,
  atRest,
  dragBy,
  keyTurn,
  release,
  stepOrbit,
  type OrbitState,
} from './orbit'

const settle = (s: OrbitState, motion: 'full' | 'calm' | 'off'): { s: OrbitState; t: number } => {
  let t = 0
  let o = s
  while (!atRest(o) && t < 5) {
    o = stepOrbit(o, 1 / 60, motion)
    t += 1 / 60
  }
  return { s: o, t }
}

describe('turning a flat view (16 tests 1, 3, 4)', () => {
  it('a drag turns it, arrow keys turn it by 15° (⇧ 90°), 0 brings back the front view', () => {
    let s = dragBy(ORBIT_FRONT, 100, -40)
    expect(s.yaw).toBeCloseTo(35)
    expect(s.pitch).toBeCloseTo(14)
    s = settle(keyTurn(s, 'ArrowRight', false) ?? s, 'full').s
    expect(s.yaw).toBeCloseTo(50, 0)
    s = settle(keyTurn(s, 'ArrowLeft', true) ?? s, 'full').s
    expect(s.yaw).toBeCloseTo(-40, 0)
    s = settle(keyTurn(s, '0', false) ?? s, 'full').s
    expect(Math.abs(s.yaw) % 360).toBeCloseTo(0, 0)
    expect(s.pitch).toBeCloseTo(0, 0)
    expect(angleText(s)).toBe('Front view')
    expect(keyTurn(s, 'a', false)).toBeNull()
  })
  it('after letting go the swing comes to rest in 1.0–1.5 s; Calm half the swing; Off at once', () => {
    const go = release(dragBy(ORBIT_FRONT, 10, 0), 400, 0, 'full')
    const full = settle(go, 'full')
    expect(full.t).toBeGreaterThanOrEqual(1.0)
    expect(full.t).toBeLessThanOrEqual(1.5)
    const calm = release(dragBy(ORBIT_FRONT, 10, 0), 400, 0, 'calm')
    expect(calm.vYaw).toBe(200)
    const off = release(dragBy(ORBIT_FRONT, 10, 0), 400, 0, 'off')
    expect(stepOrbit(off, 1 / 60, 'off')).toEqual({
      ...off,
      yaw: off.goalYaw,
      pitch: off.goalPitch,
      vYaw: 0,
      vPitch: 0,
    })
  })
  it('the pitch never passes ±89°', () => {
    let s = dragBy(ORBIT_FRONT, 0, -10_000)
    expect(s.pitch).toBe(PITCH_LIMIT)
    s = release(s, 0, 900, 'full')
    for (let i = 0; i < 200; i++) {
      s = stepOrbit(s, 1 / 60, 'full')
      expect(Math.abs(s.pitch)).toBeLessThanOrEqual(PITCH_LIMIT)
    }
    for (let i = 0; i < 12; i++) s = keyTurn(s, 'ArrowDown', true) ?? s
    expect(s.goalPitch).toBe(-PITCH_LIMIT)
  })
})
