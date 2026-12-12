// Grid (09 §5.2): records in time order on a near-orthographic plane; other layers are parked.
import { LAYER, type Columns } from '../data/columns'
import { put4 } from './put4'

export interface FormResult {
  target: Float32Array
  color: Uint8Array
  size: Float32Array
  group: Uint32Array
  sentence: Record<string, number | string>
}

export function grid(
  c: Columns,
  aspect: number,
  order: 'oldest' | 'newest' | 'size' = 'oldest',
  cube = false,
): FormResult {
  const n = c.n
  const target = new Float32Array(n * 4)
  const color = new Uint8Array(n)
  const size = new Float32Array(n).fill(1)
  const group = new Uint32Array(n)
  const recs: number[] = []
  for (let i = 0; i < n; i++) if (c.layer[i] === LAYER.record) recs.push(i)
  if (order === 'size')
    recs.sort((a, b) => (c.tokens[b] ?? 0) - (c.tokens[a] ?? 0) || (c.t[a] ?? 0) - (c.t[b] ?? 0))
  else recs.sort((a, b) => (order === 'oldest' ? 1 : -1) * ((c.t[a] ?? 0) - (c.t[b] ?? 0)))
  const N = Math.max(1, recs.length)
  const W = 3.2
  const H = W / Math.max(0.5, aspect)
  const cols = Math.ceil(Math.sqrt(N * (W / H)))
  const rows = Math.ceil(N / cols)
  const s = Math.min(W / cols, H / rows)
  // 3D: a cube with edge ⌈∛N⌉, filled row → column → layer (09 §5.2), the same order as the plane
  const e = Math.max(1, Math.ceil(Math.cbrt(N)))
  const sc = 1.9 / Math.max(1, e - 1)
  recs.forEach((i, k) => {
    if (cube) {
      const col = k % e
      const row = Math.floor(k / e) % e
      const layer = Math.floor(k / (e * e))
      put4(target, i * 4, (col - (e - 1) / 2) * sc, ((e - 1) / 2 - row) * sc, ((e - 1) / 2 - layer) * sc, 1)
    } else {
      const x = ((k % cols) - (cols - 1) / 2) * s
      const y = ((rows - 1) / 2 - Math.floor(k / cols)) * s
      put4(target, i * 4, x, y, 0, 1)
    }
    color[i] = (c.source[i] ?? 0) % 12
  })
  // parked: other layers flow to the centre and fade (09 §3.2)
  for (let i = 0; i < n; i++) {
    if (c.layer[i] === LAYER.record) continue
    put4(target, i * 4, 0, 0, 0, 0)
    size[i] = 0.4
  }
  const first = recs[0]
  const last = recs[recs.length - 1]
  return {
    target,
    color,
    size,
    group,
    sentence: {
      n: recs.length,
      oldest: first === undefined ? 0 : (c.t[first] ?? 0),
      newest: last === undefined ? 0 : (c.t[last] ?? 0),
    },
  }
}
