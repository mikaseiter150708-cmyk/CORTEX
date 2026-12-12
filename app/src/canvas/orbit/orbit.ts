// Turning a flat view in space (16 §1.1–1.2, phase 6: Constellation, Code Swarm, Mind Map): the view
// lies as a plane and can be tilted and turned. Pure state: drag and keys set the goal, a spring brings
// the angles there, inertia after a drag, pitch held within ±89°, `0` back to the readable front view.

export interface OrbitState {
  yaw: number
  pitch: number
  vYaw: number
  vPitch: number
  goalYaw: number
  goalPitch: number
}

export const PITCH_LIMIT = 89
/** a drag of one pixel turns this many degrees */
export const DEG_PER_PX = 0.35

export const ORBIT_FRONT: OrbitState = { yaw: 0, pitch: 0, vYaw: 0, vPitch: 0, goalYaw: 0, goalPitch: 0 }

const clampPitch = (p: number): number => Math.max(-PITCH_LIMIT, Math.min(PITCH_LIMIT, p))

/** A drag by (dx, dy) pixels: the angles follow the pointer at once. */
export function dragBy(s: OrbitState, dx: number, dy: number): OrbitState {
  const yaw = s.yaw + dx * DEG_PER_PX
  const pitch = clampPitch(s.pitch - dy * DEG_PER_PX)
  return { ...s, yaw, pitch, goalYaw: yaw, goalPitch: pitch }
}

/** Let go with a speed (degrees per second): Full keeps the swing, Calm half, Off none (16 §1.2). */
export function release(
  s: OrbitState,
  vYaw: number,
  vPitch: number,
  motion: 'full' | 'calm' | 'off',
): OrbitState {
  const k = motion === 'full' ? 1 : motion === 'calm' ? 0.5 : 0
  return { ...s, vYaw: vYaw * k, vPitch: vPitch * k }
}

/** Arrow keys: 15° (with ⇧ 90°); `0`: back to the front view. */
export function keyTurn(s: OrbitState, key: string, shift: boolean): OrbitState | null {
  const step = shift ? 90 : 15
  if (key === 'ArrowLeft') return { ...s, goalYaw: s.goalYaw - step }
  if (key === 'ArrowRight') return { ...s, goalYaw: s.goalYaw + step }
  if (key === 'ArrowUp') return { ...s, goalPitch: clampPitch(s.goalPitch + step) }
  if (key === 'ArrowDown') return { ...s, goalPitch: clampPitch(s.goalPitch - step) }
  if (key === '0') return { ...s, goalYaw: Math.round(s.yaw / 360) * 360, goalPitch: 0, vYaw: 0, vPitch: 0 }
  return null
}

/** One step of `dt` seconds: the swing decays (still within about 1.2 s), the spring pulls to the goal. */
export function stepOrbit(s: OrbitState, dt: number, motion: 'full' | 'calm' | 'off'): OrbitState {
  if (motion === 'off') return { ...s, yaw: s.goalYaw, pitch: s.goalPitch, vYaw: 0, vPitch: 0 }
  const h = Math.min(0.05, Math.max(0, dt))
  // inertia: the goal coasts with the swing and slows (time constant 0.18 s: still after ≈ 1.2 s)
  const decay = Math.exp(-h / 0.18)
  const goalYaw = s.goalYaw + s.vYaw * h
  const goalPitch = clampPitch(s.goalPitch + s.vPitch * h)
  const vYaw = Math.abs(s.vYaw * decay) < 1 ? 0 : s.vYaw * decay
  const vPitch = Math.abs(s.vPitch * decay) < 1 ? 0 : s.vPitch * decay
  // the angles follow the goal on a critically damped spring (no overshoot)
  const w = motion === 'calm' ? 14 : 10
  const f = 1 - Math.exp(-w * h)
  return {
    yaw: s.yaw + (goalYaw - s.yaw) * f,
    pitch: clampPitch(s.pitch + (goalPitch - s.pitch) * f),
    vYaw,
    vPitch,
    goalYaw,
    goalPitch,
  }
}

/** At rest: no swing, at the goal. */
export function atRest(s: OrbitState): boolean {
  return (
    s.vYaw === 0 &&
    s.vPitch === 0 &&
    Math.abs(s.yaw - s.goalYaw) < 0.05 &&
    Math.abs(s.pitch - s.goalPitch) < 0.05
  )
}

/** What VoiceOver says about the angle (16 §1.2). */
export function angleText(s: OrbitState): string {
  const y = Math.round(((s.goalYaw % 360) + 540) % 360) - 180
  const p = Math.round(s.goalPitch)
  return y === 0 && p === 0 ? 'Front view' : `Turned ${String(y)}° sideways, ${String(p)}° up`
}
