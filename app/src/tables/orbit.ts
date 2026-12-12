// The camera of the table plane (spec 16 §1.2): drag to orbit, ⇧-drag to pan, wheel to zoom on the
// point under the cursor, arrows in 15° steps (⇧: 90°), `0` or a double-click springs back to the front.
// Inertia after letting go: Full stops in about 1.2 s, Calm with half the swing, Off none. Pure stepping
// (no clock of its own), so film mode and tests drive it frame by frame.
import { FRONT, type Cam } from './scene'

export type Motion = 'full' | 'calm' | 'off'

export interface Orbit {
  cam: Cam
  /** Angular speed after letting go, degrees per second. */
  vYaw: number
  vPitch: number
  /** Where a spring is taking the camera (reset, arrow keys), or null. */
  goal: Cam | null
  /** Spring speed of the camera towards the goal. */
  vel: Cam
  dragging: boolean
}

export const DEG_PER_PX = 0.35
export const PITCH_MAX = 89
export const ZOOM_MIN = 0.4
export const ZOOM_MAX = 4

export function orbit(): Orbit {
  return { cam: { ...FRONT }, vYaw: 0, vPitch: 0, goal: null, vel: { ...ZERO }, dragging: false }
}
const ZERO: Cam = { yaw: 0, pitch: 0, zoom: 0, panX: 0, panY: 0 }

const clampPitch = (p: number): number => Math.max(-PITCH_MAX, Math.min(PITCH_MAX, p))

/** Yaw kept in −180…180 so the way back to the front is the short one. */
function wrap(y: number): number {
  let x = ((y + 180) % 360) - 180
  if (x < -180) x += 360
  return x
}

/** Drag by (dx, dy) pixels over `dt` seconds. */
export function drag(o: Orbit, dx: number, dy: number, dt: number, pan: boolean): void {
  o.goal = null
  o.dragging = true
  if (pan) {
    o.cam.panX += dx
    o.cam.panY += dy
    o.vYaw = 0
    o.vPitch = 0
    return
  }
  const dyaw = dx * DEG_PER_PX
  const dpitch = dy * DEG_PER_PX
  o.cam.yaw = wrap(o.cam.yaw + dyaw)
  o.cam.pitch = clampPitch(o.cam.pitch + dpitch)
  if (dt > 0) {
    // smoothed speed, so the last jitter of the hand does not decide the swing
    o.vYaw = 0.6 * (dyaw / dt) + 0.4 * o.vYaw
    o.vPitch = 0.6 * (dpitch / dt) + 0.4 * o.vPitch
  }
}

/** Let go: keep the swing (Full), half of it (Calm) or none (Off). */
export function release(o: Orbit, motion: Motion): void {
  o.dragging = false
  const k = motion === 'full' ? 1 : motion === 'calm' ? 0.5 : 0
  o.vYaw *= k
  o.vPitch *= k
  const cap = 720
  o.vYaw = Math.max(-cap, Math.min(cap, o.vYaw))
  o.vPitch = Math.max(-cap, Math.min(cap, o.vPitch))
}

/** Zoom by `factor` keeping the point (px, py) of the view (relative to its centre) where it is. */
export function zoomAt(o: Orbit, factor: number, px: number, py: number): void {
  const z0 = o.cam.zoom
  const z1 = Math.max(ZOOM_MIN, Math.min(ZOOM_MAX, z0 * factor))
  const k = z1 / z0
  // the point under the cursor: p = pan + q·z0 → keep p: pan' = p − (p − pan)·k
  o.cam.panX = px - (px - o.cam.panX) * k
  o.cam.panY = py - (py - o.cam.panY) * k
  o.cam.zoom = z1
}

/** Spring to a camera (Off: there at once). */
export function goTo(o: Orbit, to: Cam, motion: Motion): void {
  o.vYaw = 0
  o.vPitch = 0
  const target = { ...to, pitch: clampPitch(to.pitch) }
  // turn the short way round
  target.yaw = o.cam.yaw + wrap(target.yaw - o.cam.yaw)
  if (motion === 'off') {
    o.cam = { ...target, yaw: wrap(target.yaw) }
    o.goal = null
    return
  }
  o.goal = target
}

/** Back to the readable front view (`0`, double-click). */
export function reset(o: Orbit, motion: Motion): void {
  goTo(o, FRONT, motion)
}

/** Arrow keys: 15° steps, 90° with ⇧. */
export function nudge(o: Orbit, dyaw: number, dpitch: number, motion: Motion): void {
  const base = o.goal ?? o.cam
  goTo(o, { ...base, yaw: base.yaw + dyaw, pitch: base.pitch + dpitch }, motion)
}

/** Advance `dt` seconds. True while the camera still moves. */
export function step(o: Orbit, dt: number, motion: Motion): boolean {
  if (dt <= 0) return o.goal !== null || Math.abs(o.vYaw) + Math.abs(o.vPitch) > 0.5
  if (o.goal !== null) {
    // critically damped spring: about 0.6 s to settle (Full), quicker and without swing in Calm
    const w = motion === 'calm' ? 14 : 9
    let moving = false
    const keys = ['yaw', 'pitch', 'zoom', 'panX', 'panY'] as const
    for (const k of keys) {
      const x = o.cam[k]
      const g = o.goal[k]
      const v = o.vel[k]
      const a = w * w * (g - x) - 2 * w * v
      const v2 = v + a * dt
      const x2 = x + v2 * dt
      o.vel[k] = v2
      o.cam[k] = x2
      const eps = k === 'zoom' ? 1e-4 : 0.01
      if (Math.abs(g - x2) > eps || Math.abs(v2) > eps * 10) moving = true
    }
    if (!moving) {
      o.cam = { ...o.goal, yaw: wrap(o.goal.yaw) }
      o.goal = null
      o.vel = { ...ZERO }
    }
    return moving
  }
  if (o.dragging) return true
  const speed = Math.abs(o.vYaw) + Math.abs(o.vPitch)
  if (speed < 0.5) {
    o.vYaw = 0
    o.vPitch = 0
    return false
  }
  o.cam.yaw = wrap(o.cam.yaw + o.vYaw * dt)
  o.cam.pitch = clampPitch(o.cam.pitch + o.vPitch * dt)
  // friction: Full comes to rest in about 1.2 s; Calm in about half
  const k = motion === 'calm' ? 8 : 4
  const d = Math.exp(-k * dt)
  o.vYaw *= d
  o.vPitch *= d
  return true
}
