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
    const px = s.pos[o] ?? 0
    const py = s.pos[o + 1] ?? 0
    const pz = s.pos[o + 2] ?? 0
    const vx = s.vel[o] ?? 0
    const vy = s.vel[o + 1] ?? 0
    const vz = s.vel[o + 2] ?? 0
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
      (1 + u.glow * Math.sin(Math.PI * a))
    out.vel[o] = nvx
    out.vel[o + 1] = nvy
    out.vel[o + 2] = nvz
    out.vel[o + 3] = (s.vel[o + 3] ?? 0) * Math.exp(-h * 3)
  }
}
