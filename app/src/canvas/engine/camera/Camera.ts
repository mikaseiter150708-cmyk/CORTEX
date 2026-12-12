// One camera for all forms, every parameter on its own critically damped spring (09 §2.2–2.4), freely
// rotatable everywhere (16 §1): orbit with inertia, roll, pan along the screen axes, zoom onto the point
// under the cursor, pitch limited to ±89°, never inside the form's hull sphere, fixed views and a
// spring back to the readable start view.
import { clamp, lookAt, multiply, perspective, springStep, type Mat4, type Vec3 } from '../math'

export interface CameraState {
  target: Vec3
  distance: number
  yaw: number
  pitch: number
  fovY: number
  panX: number
  panY: number
  /** roll around the view axis (16 §1.2, rotate gesture); 0 when omitted */
  roll?: number
}

// `frame` = visible height at the target = 2·d·tan(fov/2); springing it instead of the distance keeps
// the picture steady while the field of view changes (dolly compensation, 09 §3.7)
const KEYS = ['tx', 'ty', 'tz', 'frame', 'yaw', 'pitch', 'fovY', 'panX', 'panY', 'roll'] as const
type Key = (typeof KEYS)[number]

const DEG = Math.PI / 180
export const PITCH_MAX = 89 * DEG

/** Fixed views (16 §1.2, ⌥1–6): yaw/pitch of the eye; anatomical names for the brain (anterior = −x). */
export const FIXED_VIEWS = {
  front: { yaw: -90 * DEG, pitch: 0, anatomy: 'Anterior' },
  back: { yaw: 90 * DEG, pitch: 0, anatomy: 'Posterior' },
  left: { yaw: 0, pitch: 0, anatomy: 'Lateral left' },
  right: { yaw: 180 * DEG, pitch: 0, anatomy: 'Lateral right' },
  top: { yaw: 0, pitch: -PITCH_MAX, anatomy: 'Superior' },
  bottom: { yaw: 0, pitch: PITCH_MAX, anatomy: 'Inferior' },
} as const
export type FixedView = keyof typeof FIXED_VIEWS

export class Camera {
  private cur: Record<Key, number>
  private vel: Record<Key, number>
  private goal: Record<Key, number>
  private home: CameraState
  /** direct control (dragging) bypasses the springs and keeps inertia */
  private spin = { yaw: 0, pitch: 0 }
  private dragging = false
  /** Turning (09 §2.4): rad/s around world y; 0 = off */
  turning = 0
  /** pan spring: 40 Full; Calm 160 (re-centring ≤ 600 ms, 09 §8.5) */
  panStiffness = 40
  /** Off: springs are skipped, the camera lands on its goal at once */
  instant = false
  /** inertia after a drag: 1 Full, 0.5 Calm, 0 Off (16 §1.2) */
  inertia = 1
  /** radius of the form's hull sphere: the eye never comes closer than 1.05 of it */
  hull = 1
  /** A flat view lying as a plane in space (spec 16 §1.1: the ANSWERS and Range views): seen from the
   *  front it is the readable flat chart; tilted, its depth grows in (columns become cuboids, lines
   *  bands, circles rings). The world's z is scaled about the target by `depthScale` in `viewProj`
   *  only (`view` stays the plain look-at for picking planes and the cube). D-095. */
  flatPlane = false
  /** 0 (front) … 1 (tilted ≥ FLAT_TILT_FULL): how much of a flat view's depth shows */
  depthScale = 1
  private lastInput = -1e9

  /** Any pointer movement counts as input: the idle turning pauses and resumes 1.5 s later. */
  noteInput(now: number): void {
    this.lastInput = now
  }
  eye: Vec3 = [0, 0, 4]
  view: Mat4 = new Float32Array(16)
  proj: Mat4 = new Float32Array(16)
  viewProj: Mat4 = new Float32Array(16)
  aspect = 1
  heightPx = 1

  constructor(home: CameraState) {
    const f = Camera.flat(home)
    this.home = home
    this.cur = { ...f }
    this.goal = { ...f }
    this.vel = Object.fromEntries(KEYS.map((k) => [k, 0])) as Record<Key, number>
  }

  private static flat(s: CameraState): Record<Key, number> {
    return {
      tx: s.target[0],
      ty: s.target[1],
      tz: s.target[2],
      frame: 2 * s.distance * Math.tan(s.fovY / 2),
      yaw: s.yaw,
      pitch: s.pitch,
      fovY: s.fovY,
      panX: s.panX,
      panY: s.panY,
      roll: s.roll ?? 0,
    }
  }

  /** Spring toward a new home (form change, focus). A full state also becomes the start view. */
  goTo(s: Partial<CameraState>, asHome = false): void {
    if (s.target !== undefined) {
      this.goal.tx = s.target[0]
      this.goal.ty = s.target[1]
      this.goal.tz = s.target[2]
    }
    const fov = s.fovY ?? this.goal.fovY
    if (s.distance !== undefined) this.goal.frame = 2 * s.distance * Math.tan(fov / 2)
    if (s.yaw !== undefined) this.goal.yaw = this.nearestAngle(s.yaw)
    if (s.pitch !== undefined) this.goal.pitch = clamp(s.pitch, -PITCH_MAX, PITCH_MAX)
    if (s.fovY !== undefined) this.goal.fovY = s.fovY
    if (s.panX !== undefined) this.goal.panX = s.panX
    if (s.panY !== undefined) this.goal.panY = s.panY
    if (s.roll !== undefined) this.goal.roll = s.roll
    this.spin = { yaw: 0, pitch: 0 }
    if (asHome && s.target !== undefined && s.distance !== undefined && s.fovY !== undefined)
      this.home = { roll: 0, ...(s as CameraState) }
  }

  /** The same angle as `a`, wound to the turn nearest the current yaw (no spinning the long way). */
  private nearestAngle(a: number): number {
    const t = 2 * Math.PI
    return a + Math.round((this.goal.yaw - a) / t) * t
  }

  /** Back to the readable start view with a spring (16 §1.1: key 0, double-click on empty space). */
  resetToHome(): void {
    this.goTo({ ...this.home, roll: 0 })
  }

  /** Fixed view (16 §1.2): keeps target and distance, turns the eye. Anatomy uses anatomical directions
   *  (anterior = −x); every other form calls its readable start side "front". */
  fixedView(v: FixedView, anatomical = true): void {
    const f = FIXED_VIEWS[v]
    const yaw = anatomical ? f.yaw : { front: 0, back: 180, left: -90, right: 90, top: 0, bottom: 0 }[v] * DEG
    this.goTo({ yaw, pitch: f.pitch, roll: 0 })
  }

  /** Orbit in steps (arrow keys: 15°, with ⇧ 90°). */
  orbitStep(dyawDeg: number, dpitchDeg: number, now: number): void {
    this.goal.yaw += dyawDeg * DEG
    this.goal.pitch = clamp(this.goal.pitch + dpitchDeg * DEG, -PITCH_MAX, PITCH_MAX)
    this.spin = { yaw: 0, pitch: 0 }
    this.lastInput = now
  }

  /** Focus a world point: fly there and come closer (F, double-click on an object; 700 ms spring). */
  focus(p: Vec3, closer = 0.55): void {
    this.goTo({ target: p, panX: 0, panY: 0 })
    this.goal.frame = Math.max(this.minFrame(), this.goal.frame * closer)
  }

  /** Jump without animation (reduced motion, context restore, bookmarks). */
  set(s: CameraState): void {
    this.cur = Camera.flat(s)
    this.goal = { ...this.cur }
    for (const k of KEYS) this.vel[k] = 0
    this.spin = { yaw: 0, pitch: 0 }
  }

  get state(): CameraState {
    return {
      target: [this.cur.tx, this.cur.ty, this.cur.tz],
      distance: this.cur.frame / (2 * Math.tan(this.cur.fovY / 2)),
      yaw: this.cur.yaw,
      pitch: this.cur.pitch,
      fovY: this.cur.fovY,
      panX: this.cur.panX,
      panY: this.cur.panY,
      roll: this.cur.roll,
    }
  }

  /** Where the camera is heading (for bookmarks: the state it settles in). */
  get goalState(): CameraState {
    return {
      target: [this.goal.tx, this.goal.ty, this.goal.tz],
      distance: this.goal.frame / (2 * Math.tan(this.goal.fovY / 2)),
      yaw: this.goal.yaw,
      pitch: this.goal.pitch,
      fovY: this.goal.fovY,
      panX: this.goal.panX,
      panY: this.goal.panY,
      roll: this.goal.roll,
    }
  }

  beginDrag(now: number): void {
    this.dragging = true
    this.spin = { yaw: 0, pitch: 0 }
    this.lastInput = now
  }

  /** Orbit by screen pixels (drag, two-finger swipe). */
  rotateBy(dxPx: number, dyPx: number, now: number, dt: number): void {
    const dyaw = -dxPx * 0.006
    const dpitch = -dyPx * 0.006
    this.goal.yaw += dyaw
    this.cur.yaw += dyaw
    this.goal.pitch = clamp(this.goal.pitch + dpitch, -PITCH_MAX, PITCH_MAX)
    this.cur.pitch = this.goal.pitch
    // flick speed capped at 3 rad/s so the coast is ≈ 1.2 s however hard the flick (16 §1.2)
    const cap = (v: number): number => clamp(v, -3, 3)
    if (dt > 0) this.spin = { yaw: cap(dyaw / dt) * this.inertia, pitch: cap(dpitch / dt) * this.inertia }
    this.lastInput = now
  }

  /** Roll around the view axis (rotate gesture), radians. */
  rollBy(rad: number, now: number): void {
    this.goal.roll += rad
    this.cur.roll += rad
    this.lastInput = now
  }

  /** Pan by screen pixels along the camera's own right and up axes (⇧ + drag, three fingers). */
  panBy(dxPx: number, dyPx: number, now: number): void {
    const w = this.worldPerPixel()
    const v = this.view
    const r: Vec3 = [v[0] ?? 1, v[4] ?? 0, v[8] ?? 0]
    const u: Vec3 = [v[1] ?? 0, v[5] ?? 1, v[9] ?? 0]
    const dx = -dxPx * w
    const dy = dyPx * w
    this.goal.tx += r[0] * dx + u[0] * dy
    this.goal.ty += r[1] * dx + u[1] * dy
    this.goal.tz += r[2] * dx + u[2] * dy
    this.cur.tx = this.goal.tx
    this.cur.ty = this.goal.ty
    this.cur.tz = this.goal.tz
    this.lastInput = now
  }

  endDrag(now: number): void {
    this.dragging = false
    this.lastInput = now
  }

  private minFrame(): number {
    // the eye stays outside the hull sphere: distance ≥ 1.05 · hull
    return 2 * 1.05 * this.hull * Math.tan(this.goal.fovY / 2)
  }

  /** Zoom by a factor (wheel: ×1.12 per notch), limited to [hull, 12 R]. */
  zoomBy(factor: number, radius: number, now: number): void {
    this.goal.frame = clamp(this.goal.frame * factor, Math.max(this.minFrame(), 0.15 * radius), 12 * radius)
    this.lastInput = now
  }

  /** Zoom onto a world point (the point under the cursor stays under the cursor, 16 §1.2). */
  zoomAt(factor: number, p: Vec3, radius: number, now: number): void {
    const before = this.goal.frame
    this.zoomBy(factor, radius, now)
    const f = this.goal.frame / before
    // the target moves towards the point by the share the view shrank
    this.goal.tx += (p[0] - this.goal.tx) * (1 - f)
    this.goal.ty += (p[1] - this.goal.ty) * (1 - f)
    this.goal.tz += (p[2] - this.goal.tz) * (1 - f)
  }

  /** Where the screen-space pan is heading (the searchlight lean springs back to it, 09 §2.4). */
  panGoal(): [number, number] {
    return [this.goal.panX, this.goal.panY]
  }

  /** Shift the picture on screen by `dxPx` now and let it spring back to where it belongs. */
  nudgePan(dxPx: number): void {
    this.cur.panX += dxPx
  }

  worldPerPixel(): number {
    return this.cur.frame / Math.max(1, this.heightPx)
  }

  update(dt: number, now: number, widthPx: number, heightPx: number): void {
    this.aspect = widthPx / Math.max(1, heightPx)
    this.heightPx = heightPx
    if (!this.dragging) {
      // inertia after a drag (friction 5/s, cut at 0.02 rad/s: standstill after ≈ 1.2 s)
      const decay = Math.exp(-5 * dt)
      this.spin.yaw *= decay
      this.spin.pitch *= decay
      if (Math.abs(this.spin.yaw) < 0.02) this.spin.yaw = 0
      if (Math.abs(this.spin.pitch) < 0.02) this.spin.pitch = 0
      this.goal.yaw += this.spin.yaw * dt
      this.goal.pitch = clamp(this.goal.pitch + this.spin.pitch * dt, -PITCH_MAX, PITCH_MAX)
      // Turning resumes 1.5 s after the last input
      // Off: no turning either (09 §8.5 "Off: still")
      if (this.turning !== 0 && !this.instant && now - this.lastInput > 1.5) {
        const ramp = clamp((now - this.lastInput - 1.5) / 1.5, 0, 1)
        this.goal.yaw += this.turning * ramp * dt
      }
    }
    for (const k of KEYS) {
      if (this.instant && !this.dragging) {
        this.cur[k] = this.goal[k]
        this.vel[k] = 0
        continue
      }
      const stiff = k === 'panX' || k === 'panY' ? this.panStiffness : 40
      const [x, v] = springStep(this.cur[k], this.vel[k], this.goal[k], stiff, 1, dt)
      this.cur[k] = x
      this.vel[k] = v
    }
    this.cur.pitch = clamp(this.cur.pitch, -PITCH_MAX, PITCH_MAX)
    const c = this.cur
    const dist = c.frame / (2 * Math.tan(c.fovY / 2))
    const cp = Math.cos(c.pitch)
    const eye: Vec3 = [
      c.tx + dist * cp * Math.sin(c.yaw),
      c.ty + dist * Math.sin(-c.pitch),
      c.tz + dist * cp * Math.cos(c.yaw),
    ]
    this.eye = eye
    // roll: turn the up vector around the view direction
    let up: Vec3 = [0, 1, 0]
    if (Math.abs(c.roll) > 1e-5) {
      const fx = c.tx - eye[0]
      const fy = c.ty - eye[1]
      const fz = c.tz - eye[2]
      const fl = Math.hypot(fx, fy, fz) || 1
      const f: Vec3 = [fx / fl, fy / fl, fz / fl]
      // right = f × worldUp, trueUp = right × f
      let rx = -f[2]
      let rz = f[0]
      const rl = Math.hypot(rx, rz) || 1
      rx /= rl
      rz /= rl
      const ux = -rz * f[1]
      const uy = rz * f[0] - rx * f[2]
      const uz = rx * f[1]
      const cr = Math.cos(c.roll)
      const sr = Math.sin(c.roll)
      up = [ux * cr + rx * sr, uy * cr, uz * cr + rz * sr]
    }
    this.view = lookAt(eye, [c.tx, c.ty, c.tz], up)
    const near = Math.max(0.001, dist * 0.05)
    const far = dist * 40 + 20
    const p = perspective(c.fovY, this.aspect, near, far)
    // screen-space pan (searchlight lean): shift the projection in NDC
    // positive panX moves the picture right, positive panY moves it down (w = -z_view flips the sign)
    p[8] = (p[8] ?? 0) - (2 * c.panX) / Math.max(1, widthPx)
    p[9] = (p[9] ?? 0) + (2 * c.panY) / Math.max(1, heightPx)
    this.proj = p
    // spec 16 §1.1: a flat view gains its depth as it is tilted away from the front (D-095)
    this.depthScale = this.flatPlane ? flatDepth(c.yaw, c.pitch) : 1
    if (this.depthScale < 0.9999) {
      const d = Math.max(0.002, this.depthScale)
      const sz = new Float32Array([1, 0, 0, 0, 0, 1, 0, 0, 0, 0, d, 0, 0, 0, c.tz * (1 - d), 1])
      this.viewProj = multiply(p, multiply(this.view, sz))
    } else this.viewProj = multiply(p, this.view)
  }

  /** Camera distance that frames a sphere of radius r so it fills `fill` of the shorter side. */
  static frameDistance(r: number, fovY: number, aspect: number, fill = 0.6): number {
    const fovShort = aspect >= 1 ? fovY : 2 * Math.atan(Math.tan(fovY / 2) * aspect)
    return r / fill / Math.tan(fovShort / 2)
  }
}

export const DEG_TO_RAD = DEG

/** Tilt (rad) below which a flat view shows no depth, and from which it shows all of it. */
export const FLAT_TILT_NONE = 2 * DEG
export const FLAT_TILT_FULL = 22 * DEG

/** How much depth a flat view shows at this yaw and pitch: the angle between the line of sight and the
 *  plane's normal (+z), eased from FLAT_TILT_NONE to FLAT_TILT_FULL. */
export function flatDepth(yaw: number, pitch: number): number {
  const tilt = Math.acos(Math.max(-1, Math.min(1, Math.cos(yaw) * Math.cos(pitch))))
  const u = Math.max(0, Math.min(1, (tilt - FLAT_TILT_NONE) / (FLAT_TILT_FULL - FLAT_TILT_NONE)))
  return u * u * (3 - 2 * u)
}
