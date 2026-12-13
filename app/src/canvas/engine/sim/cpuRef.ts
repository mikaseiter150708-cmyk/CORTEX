// CPU reference of one simulation step (09 §1.8, test §13.8): the same math as SIM_FS (WebGL2) and
// SIM_WGSL (WebGPU), particle by particle, so the backends can be compared over 240 steps.
import type { SimUniforms } from './Sim'
import { curlNoise, snoiseGrad } from './noise'

export interface SimState {
  pos: Float32Array // 4 per particle
  vel: Float32Array
  tA: Float32Array
  tB: Float32Array
  meta: Uint32Array // 4 per particle
}

export function hashU(x0: number): number {
  let x = x0 >>> 0
  x = (x ^ (x >>> 16)) >>> 0
  x = Math.imul(x, 0x7feb352d) >>> 0
  x = (x ^ (x >>> 15)) >>> 0
  x = Math.imul(x, 0x846ca68b) >>> 0
  x = (x ^ (x >>> 16)) >>> 0
  return x
}
export const hash01 = (x: number): number => (hashU(x) & 0x00ffffff) / 16777216

export function halfToFloat(h: number): number {
  const s = h & 0x8000 ? -1 : 1
  const e = (h >> 10) & 0x1f
  const m = h & 0x3ff
  if (e === 0) return s * Math.pow(2, -14) * (m / 1024)
  if (e === 31) return m === 0 ? s * Infinity : NaN
  return s * Math.pow(2, e - 15) * (1 + m / 1024)
}

const PI = 3.14159265

const smooth = (e0: number, e1: number, x: number): number => {
  const t = Math.min(Math.max((x - e0) / (e1 - e0), 0), 1)
  return t * t * (3 - 2 * t)
}
const fract = (x: number): number => x - Math.floor(x)
const norm = (x: number, y: number, z: number): [number, number, number] => {
  const l = Math.max(Math.hypot(x, y, z), 1e-4)
  return [x / l, y / l, z / l]
}

/** A point moved `s` along the flow (flowMove of SIM_FS): an arc about the centre for rings. */
export function flowMove(
  at: [number, number, number],
  dir: [number, number, number],
  s: number,
  u: SimUniforms,
): [number, number, number] {
  if ((u.flowMode ?? 0) === 1) {
    const c = u.flowCenter ?? [0, 0, 0]
    const dx = at[0] - c[0]
    const dy = at[1] - c[1]
    const ang = s / Math.max(Math.hypot(dx, dy), 0.05)
    const cs = Math.cos(ang)
    const sn = Math.sin(ang)
    return [c[0] + cs * dx - sn * dy, c[1] + sn * dx + cs * dy, at[2]]
  }
  return [at[0] + dir[0] * s, at[1] + dir[1] * s, at[2] + dir[2] * s]
}

/** The flow direction at a point (flowDir of SIM_FS). */
export function flowDir(
  at: [number, number, number],
  flags: number,
  u: SimUniforms,
): [number, number, number] {
  const mode = u.flowMode ?? 0
  const c = u.flowCenter ?? [0, 0, 0]
  if (mode === 1) return norm(-(at[1] - c[1]) + 1e-5, at[0] - c[0], 0)
  if (mode === 2) return [1, 0, 0]
  if (mode === 4) return [0, 1, 0]
  if (mode === 3) {
    if ((flags & 64) !== 0) {
      const dx = at[0] - 0.45
      if (Math.abs(dx) < 0.09) return [0, 1, 0]
      return norm(dx, at[1] + 1.05, 0)
    }
    const sw = norm(-(at[2] - c[2]) + 1e-5, 0, at[0] - c[0])
    const t = u.time * 0.03
    const cu = curlNoise(at[0] * 1.4 + t, at[1] * 1.4 + t, at[2] * 1.4 + t)
    const cl = Math.max(Math.hypot(cu[0], cu[1], cu[2]), 1e-4)
    return norm(sw[0] + (0.6 * cu[0]) / cl, sw[1] + (0.6 * cu[1]) / cl, sw[2] + (0.6 * cu[2]) / cl)
  }
  const t = u.time * 0.04
  const cu = curlNoise(at[0] * 1.2 + t, at[1] * 1.2 + t, at[2] * 1.2 + t)
  return norm(cu[0], cu[1], cu[2])
}

/** One step of all particles; writes into `out` (pos, vel). */
export function cpuStep(
  s: SimState,
  h: number,
  u: SimUniforms,
  out: { pos: Float32Array; vel: Float32Array },
): void {
  const n = s.pos.length / 4
  for (let i = 0; i < n; i++) {
    const o = i * 4
    let px = s.pos[o] ?? 0
    let py = s.pos[o + 1] ?? 0
    let pz = s.pos[o + 2] ?? 0
    let vx = s.vel[o] ?? 0
    let vy = s.vel[o + 1] ?? 0
    let vz = s.vel[o + 2] ?? 0
    const oid = s.meta[o] ?? 0
    const delay = halfToFloat(((s.meta[o + 2] ?? 0) >>> 16) & 0xffff)
    const tau = Math.max(0, u.time - u.morphT0 - delay)
    const a = 1 - (1 + u.omega * tau) * Math.exp(-u.omega * tau)
    const ta = [s.tA[o] ?? 0, s.tA[o + 1] ?? 0, s.tA[o + 2] ?? 0]
    let ax = (ta[0] ?? 0) + ((s.tB[o] ?? 0) - (ta[0] ?? 0)) * a
    let ay = (ta[1] ?? 0) + ((s.tB[o + 1] ?? 0) - (ta[1] ?? 0)) * a
    let az = (ta[2] ?? 0) + ((s.tB[o + 2] ?? 0) - (ta[2] ?? 0)) * a
    if (a < 0.999 && u.bow > 0) {
      const seed = [
        5.3 + hash01(oid) * 0.15,
        1.7 + hash01(oid ^ 0x9e37) * 0.15,
        9.1 + hash01(oid ^ 0x85eb) * 0.15,
      ]
      const l = curlNoise(
        (ta[0] ?? 0) * 0.9 + (seed[0] ?? 0),
        (ta[1] ?? 0) * 0.9 + (seed[1] ?? 0),
        (ta[2] ?? 0) * 0.9 + (seed[2] ?? 0),
      )
      const len = Math.max(Math.hypot(l[0], l[1], l[2]), 1e-4)
      const w = (u.bow * Math.sin(PI * a)) / len
      ax += l[0] * w
      ay += l[1] * w
      az += l[2] * w
    }
    const flags = (s.meta[o + 1] ?? 0) >>> 16
    if ((flags & 64) !== 0) {
      const pvx = 0.45
      const pvy = -1.05
      const k = Math.min(Math.max((pvy - ay) / 0.6, 0), 7)
      const amp = (((2.5 + k * 0.7) * Math.PI) / 180) * u.sway
      const t = u.time * u.swaySpeed
      const phi =
        amp * (Math.sin((6.2831853 * t) / 7.5 - 0.35 * k) + 0.3 * snoiseGrad(t * 0.1 + k, 1.7, 0)[3])
      const dx = ax - pvx
      const dy = ay - pvy
      const c = Math.cos(phi)
      const sn = Math.sin(phi)
      ax = pvx + c * dx - sn * dy
      ay = pvy + sn * dx + c * dy
    } else {
      const [cx, cy, cz] = u.breathCenter
      ax = cx + (ax - cx) * u.breath
      ay = cy + (ay - cy) * u.breath
      az = cz + (az - cz) * u.breath
    }
    let flowFade = 1
    const flowAmt = u.flowAmt ?? 0
    if (
      flowAmt > 0 &&
      (s.tB[o + 3] ?? 0) > 0 &&
      (flags & 1024) === 0 &&
      hash01(oid ^ 0x7a31) < (u.flowShare ?? 0)
    ) {
      const pace = 0.7 + 0.6 * hash01(oid ^ 0x51ed)
      const len = u.flowLen ?? 0
      const rate = (pace * (u.flowSpeed ?? 0)) / Math.max(len, 1e-3)
      const ph = hash01(oid ^ 0x2c1b)
      const life = fract(ph + u.time * rate)
      const before = fract(ph + (u.time - h) * rate)
      const dir = flowDir([ax, ay, az], flags, u)
      ;[ax, ay, az] = flowMove([ax, ay, az], dir, (life - 0.5) * len, u)
      flowFade = 1 + (smooth(0, 0.1, life) * (1 - smooth(0.6, 1, life)) * 2.0 - 1) * flowAmt
      if (life < before && a >= 0.999) {
        px = ax
        py = ay
        pz = az
        const sp = (u.flowSpeed ?? 0) * pace
        vx = dir[0] * sp
        vy = dir[1] * sp
        vz = dir[2] * sp
      }
    }
    const kk = u.k * u.springScale
    const cc = u.c * Math.sqrt(u.springScale)
    let fx = -kk * (px - ax) - cc * vx
    let fy = -kk * (py - ay) - cc * vy
    let fz = -kk * (pz - az) - cc * vz
    const env = Math.pow(Math.sin(PI * Math.min(Math.max(tau / 0.7, 0), 1)), 1.5)
    const rt = u.time * u.restTime
    const r = curlNoise(px * u.restFreq + rt, py * u.restFreq + rt, pz * u.restFreq + rt)
    fx += u.restAmp * r[0]
    fy += u.restAmp * r[1]
    fz += u.restAmp * r[2]
    if (env > 0.001) {
      const mt = u.time * u.morphTime
      const m = curlNoise(px * u.morphFreq + mt, py * u.morphFreq + mt, pz * u.morphFreq + mt)
      const g = u.curlSign * u.morphAmp * env
      fx += g * m[0]
      fy += g * m[1]
      fz += g * m[2]
    }
    if (u.mouse[3] !== 0) {
      let dx = u.mouse[0] - px
      let dy = u.mouse[1] - py
      let dz = u.mouse[2] - pz
      const md = u.mouseDir
      const along = dx * md[0] + dy * md[1] + dz * md[2]
      dx -= md[0] * along
      dy -= md[1] * along
      dz -= md[2] * along
      const rr = Math.hypot(dx, dy, dz)
      const fall = Math.pow(Math.max(0, 1 - rr / u.mouseRadius), 2)
      const g = (u.mouse[3] * fall) / Math.max(rr, 1e-3)
      fx += g * dx
      fy += g * dy
      fz += g * dz
    }
    for (let si = 0; si < Math.min(8, u.shockCount); si++) {
      const q = si * 4
      const age = u.time - (u.shocks[q + 3] ?? 0)
      const dur = u.shockParams[q + 3] ?? 0
      if (age < 0 || age > dur) continue
      const dx = px - (u.shocks[q] ?? 0)
      const dy = py - (u.shocks[q + 1] ?? 0)
      const dz = pz - (u.shocks[q + 2] ?? 0)
      const rr = Math.hypot(dx, dy, dz)
      const front = (u.shockParams[q] ?? 0) * (1 - Math.exp(-age / 0.14))
      const band = Math.exp(-Math.pow((rr - front) / (u.shockParams[q + 2] ?? 1), 2))
      const g = ((u.shockParams[q + 1] ?? 0) * band * (1 - age / dur)) / Math.max(rr, 1e-3)
      fx += g * dx
      fy += g * dy
      fz += g * dz
    }
    const damp = Math.exp(-h * u.friction)
    const nvx = (vx + h * fx) * damp
    const nvy = (vy + h * fy) * damp
    const nvz = (vz + h * fz) * damp
    out.pos[o] = px + h * nvx
    out.pos[o + 1] = py + h * nvy
    out.pos[o + 2] = pz + h * nvz
    out.pos[o + 3] =
      ((s.tA[o + 3] ?? 0) + ((s.tB[o + 3] ?? 0) - (s.tA[o + 3] ?? 0)) * a) *
      (1 + u.glow * Math.sin(Math.PI * a)) *
      flowFade
    out.vel[o] = nvx
    out.vel[o + 1] = nvy
    out.vel[o + 2] = nvz
    out.vel[o + 3] = (s.vel[o + 3] ?? 0) * Math.exp(-h * 3)
  }
}
