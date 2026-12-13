// Flow on the form (D-115, the owner's feedback on test 3: "it should stay in the model"): every form
// that has a way to travel gives its points one, so a signal never leaves the silhouette.
// - bands along time (Stream, Waves, Lifelines, Ribbon …): one path per group along its band's
//   centre line, left to right (time runs on);
// - columns (Columns, Bars, Ranks, Quiet): one path per group, bottom to top;
// - round groups (Spheres, Shells, Clusters): around the group's centre on its own ellipsoid shell.
// - rings (Wheel, Chord, Clock): around the form's centre, each inside its own group's sector.
// Grids and lattices hold still.
// The anatomy makes its own (layouts/anatomy.ts). Encoding: engine/sim/paths.ts.
import { PATH_N, resamplePath } from '../engine/sim/paths'

export const ALONG_X = [
  'stream',
  'flow',
  'waves',
  'lifelines',
  'balance',
  'returns',
  'ribbon',
  'strata',
  'fieldtime',
  'spectrum',
] as const
export const ALONG_Y = ['columns', 'bars', 'ranks', 'quiet'] as const
export const ORBITS = ['spheres', 'shells', 'clusters'] as const
export const RINGS = ['wheel', 'chord', 'clock'] as const

/** rows a form may use (the WebGPU path's buffer holds MAX_PATHS) */
const MAX_ROWS = 1024
/** a group needs this many points to get a path */
const MIN_POINTS = 12

/** Write an orbit row: texel 0 = centre (w −1), texel 1 = the unit axis, texel 2 = the shell's scale,
 *  texel 3 = a ring sector (its middle angle and half its extent about the z axis; 0 = all round). */
export function orbitRow(
  out: Float32Array,
  row: number,
  c: [number, number, number],
  axis: [number, number, number],
  scale: [number, number, number],
  sector: [number, number] = [0, 0],
): void {
  const o = row * PATH_N * 4
  out.set(
    [
      c[0],
      c[1],
      c[2],
      -1,
      axis[0],
      axis[1],
      axis[2],
      0,
      scale[0],
      scale[1],
      scale[2],
      0,
      sector[0],
      sector[1],
      0,
      0,
    ],
    o,
  )
}

/** The flow paths of a form: per particle (row + 1 for a path, −(row + 1) for an orbit; arc length),
 *  and the rows. Null when the form has none. Only the first `n` particles (the data) travel. */
export function formFlowPaths(
  form: string,
  target: Float32Array,
  group: Uint32Array,
  n: number,
): { flowP: Float32Array; paths: Float32Array } | null {
  const axis = (ALONG_X as readonly string[]).includes(form)
    ? 0
    : (ALONG_Y as readonly string[]).includes(form)
      ? 1
      : (ORBITS as readonly string[]).includes(form)
        ? -1
        : (RINGS as readonly string[]).includes(form)
          ? -2
          : null
  if (axis === null) return null
  const groups = new Map<number, number[]>()
  for (let i = 0; i < n; i++) {
    if ((target[i * 4 + 3] ?? 0) <= 0) continue
    const g = group[i] ?? 0
    const l = groups.get(g)
    if (l === undefined) groups.set(g, [i])
    else l.push(i)
  }
  const list = [...groups.values()].filter((l) => l.length >= MIN_POINTS).sort((a, b) => b.length - a.length)
  const rows = Math.min(MAX_ROWS, list.length)
  if (rows === 0) return null
  const flowP = new Float32Array(n * 2)
  const paths = new Float32Array(rows * PATH_N * 4)
  const v = (i: number, k: number): number => target[i * 4 + k] ?? 0
  // a ring's centre: the middle of the whole form's box
  let rcx = 0
  let rcy = 0
  if (axis === -2) {
    let x0 = Infinity
    let x1 = -Infinity
    let y0 = Infinity
    let y1 = -Infinity
    for (const l of list)
      for (const i of l) {
        x0 = Math.min(x0, v(i, 0))
        x1 = Math.max(x1, v(i, 0))
        y0 = Math.min(y0, v(i, 1))
        y1 = Math.max(y1, v(i, 1))
      }
    rcx = (x0 + x1) / 2
    rcy = (y0 + y1) / 2
  }
  for (let r = 0; r < rows; r++) {
    const idx = list[r] ?? []
    if (axis === -2) {
      // the group's sector: its mean direction and the widest angle from it
      let sx = 0
      let sy = 0
      for (const i of idx) {
        const a = Math.atan2(v(i, 1) - rcy, v(i, 0) - rcx)
        sx += Math.cos(a)
        sy += Math.sin(a)
      }
      const mid = Math.atan2(sy, sx)
      let half = 0
      for (const i of idx) {
        let rel = Math.atan2(v(i, 1) - rcy, v(i, 0) - rcx) - mid
        rel -= 2 * Math.PI * Math.floor((rel + Math.PI) / (2 * Math.PI))
        half = Math.max(half, Math.abs(rel))
      }
      orbitRow(paths, r, [rcx, rcy, 0], [0, 0, 1], [1, 1, 1], [mid, Math.max(half, 1e-3)])
      for (const i of idx) flowP[i * 2] = -(r + 1)
      continue
    }
    if (axis < 0) {
      // round: the centre and half-extent of the group; flat groups turn in their plane
      const lo = [Infinity, Infinity, Infinity]
      const hi = [-Infinity, -Infinity, -Infinity]
      const c = [0, 0, 0]
      for (const i of idx)
        for (let k = 0; k < 3; k++) {
          c[k] = (c[k] ?? 0) + v(i, k) / idx.length
          lo[k] = Math.min(lo[k] ?? 0, v(i, k))
          hi[k] = Math.max(hi[k] ?? 0, v(i, k))
        }
      const ext = [0, 1, 2].map((k) => Math.max(1e-3, ((hi[k] ?? 0) - (lo[k] ?? 0)) / 2))
      const big = Math.max(...ext)
      const flat = (ext[2] ?? 0) < big * 0.05
      // the shell's scale: its extents relative to the largest (a round group stays round)
      const sc = ext.map((e) => Math.max(e / big, flat ? 1 : 0.2)) as [number, number, number]
      orbitRow(paths, r, [c[0] ?? 0, c[1] ?? 0, c[2] ?? 0], flat ? [0, 0, 1] : [0, 1, 0], sc)
      for (const i of idx) flowP[i * 2] = -(r + 1)
      continue
    }
    // a band or a column: the group's centre line along the axis, from bins of equal count
    const sorted = [...idx].sort((a, b) => v(a, axis) - v(b, axis))
    const bins = Math.max(2, Math.min(24, Math.floor(sorted.length / 8)))
    const pts: number[] = []
    const at: number[] = []
    for (let b = 0; b < bins; b++) {
      const from = Math.floor((b * sorted.length) / bins)
      const to = Math.floor(((b + 1) * sorted.length) / bins)
      const m = [0, 0, 0]
      for (let j = from; j < to; j++)
        for (let k = 0; k < 3; k++) m[k] = (m[k] ?? 0) + v(sorted[j] ?? 0, k) / (to - from)
      pts.push(m[0] ?? 0, m[1] ?? 0, m[2] ?? 0)
      at.push(m[axis] ?? 0)
    }
    // arc length at each bin centre, then each point's place by its coordinate along the axis
    const cum = [0]
    for (let b = 1; b < bins; b++)
      cum.push(
        (cum[b - 1] ?? 0) +
          Math.hypot(
            (pts[b * 3] ?? 0) - (pts[b * 3 - 3] ?? 0),
            (pts[b * 3 + 1] ?? 0) - (pts[b * 3 - 2] ?? 0),
            (pts[b * 3 + 2] ?? 0) - (pts[b * 3 - 1] ?? 0),
          ),
      )
    resamplePath(pts, paths, r)
    for (const i of idx) {
      const x = v(i, axis)
      let b = 0
      while (b < bins - 2 && (at[b + 1] ?? 0) < x) b++
      const span = (at[b + 1] ?? 0) - (at[b] ?? 0)
      const t = span > 1e-9 ? Math.min(1, Math.max(0, (x - (at[b] ?? 0)) / span)) : 0
      flowP[i * 2] = r + 1
      flowP[i * 2 + 1] = (cum[b] ?? 0) + ((cum[b + 1] ?? 0) - (cum[b] ?? 0)) * t
    }
  }
  return { flowP, paths }
}
