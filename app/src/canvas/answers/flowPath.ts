// The path of one entry through the Flow view (09 §6.2): space node → project node → kind node. A
// path is one combination of the three; its anchor carries the stations as numbers so the page can
// move the particles along it every frame (`u_i(t) = frac(hash01(oid) + t / T)`) without the worker.
// Pure and shared by the worker (the standing picture, Off) and the page (the flowing one).
import { hash01 } from '../layouts/anatomy'

/** `[x0, s0, s1, x1, p0, p1, q0, q1, x2, k0, k1, z]`: the column x and the band [a, b] of this path
 *  at the space node (s), entering (p) and leaving (q) the project node, and at the kind node (k);
 *  z is the depth of the path in 3D. Two-stage flows (no projects) have x1 = NaN. */
export type FlowStations = number[]

/** The lane of an entry inside its path's band, 0–1. */
export const lane = (oid: number): number => 0.04 + 0.92 * hash01(oid * 7 + 3)
/** Where on its path an entry stands when nothing moves (Off): 0–1. */
export const rest = (oid: number): number => hash01(oid * 11 + 5)

const ease = (t: number): number => t * t * (3 - 2 * t)

/** Position on a path at u ∈ [0, 1): the first half from the space to the project node, a short
 *  passage through the node, the second half on to the kind. Writes x, y, z into out[o..o+2]. */
export function along(
  st: FlowStations,
  oid: number,
  u: number,
  out: Float32Array,
  o: number,
  threeD: boolean,
): void {
  const l = lane(oid)
  const x0 = st[0] ?? 0
  const x1 = st[3] ?? NaN
  const x2 = st[8] ?? 0
  const ys = (st[1] ?? 0) + ((st[2] ?? 0) - (st[1] ?? 0)) * l
  const yk = (st[9] ?? 0) + ((st[10] ?? 0) - (st[9] ?? 0)) * l
  const z = threeD ? (st[11] ?? 0) + (l - 0.5) * 0.14 : 0
  let x: number
  let y: number
  if (Number.isNaN(x1)) {
    const e = ease(u)
    x = x0 + (x2 - x0) * u
    y = ys + (yk - ys) * e
  } else {
    const yp = (st[4] ?? 0) + ((st[5] ?? 0) - (st[4] ?? 0)) * l
    const yq = (st[6] ?? 0) + ((st[7] ?? 0) - (st[6] ?? 0)) * l
    if (u < 0.47) {
      const v = u / 0.47
      x = x0 + (x1 - x0) * v
      y = ys + (yp - ys) * ease(v)
    } else if (u < 0.53) {
      const v = (u - 0.47) / 0.06
      x = x1
      y = yp + (yq - yp) * ease(v)
    } else {
      const v = (u - 0.53) / 0.47
      x = x1 + (x2 - x1) * v
      y = yq + (yk - yq) * ease(v)
    }
  }
  out[o] = x
  out[o + 1] = y
  out[o + 2] = z
}
