// Brain mesh for the outline (09 §5.1.1, §5.1.9): surface nets on the brain SDF. One vertex per cell
// that the surface crosses (mean of the edge crossings), one quad per crossed grid edge; normals from
// the SDF gradient. Used only for the faint silhouette, never as particles.
import { brainSdf } from './anatomy'

export interface Mesh {
  positions: Float32Array // xyz per vertex
  normals: Float32Array // xyz per vertex
  indices: Uint32Array // triangles
}

export function brainMesh(res = 88): Mesh {
  const min: [number, number, number] = [-1.25, -1.25, -0.95]
  const max: [number, number, number] = [1.25, 0.95, 0.95]
  const nx = res
  const ny = Math.round((res * (max[1] - min[1])) / (max[0] - min[0]))
  const nz = Math.round((res * (max[2] - min[2])) / (max[0] - min[0]))
  const sx = (max[0] - min[0]) / nx
  const sy = (max[1] - min[1]) / ny
  const sz = (max[2] - min[2]) / nz
  const idx = (i: number, j: number, k: number): number => (k * (ny + 1) + j) * (nx + 1) + i
  const field = new Float32Array((nx + 1) * (ny + 1) * (nz + 1))
  for (let k = 0; k <= nz; k++)
    for (let j = 0; j <= ny; j++)
      for (let i = 0; i <= nx; i++)
        field[idx(i, j, k)] = brainSdf(min[0] + i * sx, min[1] + j * sy, min[2] + k * sz)

  const cellIdx = (i: number, j: number, k: number): number => (k * ny + j) * nx + i
  const vertOf = new Int32Array(nx * ny * nz).fill(-1)
  const pos: number[] = []
  const corners = [
    [0, 0, 0],
    [1, 0, 0],
    [0, 1, 0],
    [1, 1, 0],
    [0, 0, 1],
    [1, 0, 1],
    [0, 1, 1],
    [1, 1, 1],
  ] as const
  const edges = [
    [0, 1],
    [2, 3],
    [4, 5],
    [6, 7],
    [0, 2],
    [1, 3],
    [4, 6],
    [5, 7],
    [0, 4],
    [1, 5],
    [2, 6],
    [3, 7],
  ] as const
  for (let k = 0; k < nz; k++)
    for (let j = 0; j < ny; j++)
      for (let i = 0; i < nx; i++) {
        const v = corners.map(([a, b, c]) => field[idx(i + a, j + b, k + c)] ?? 0)
        let inside = 0
        for (const d of v) if (d < 0) inside++
        if (inside === 0 || inside === 8) continue
        let ax = 0
        let ay = 0
        let az = 0
        let cnt = 0
        for (const [e0, e1] of edges) {
          const d0 = v[e0] ?? 0
          const d1 = v[e1] ?? 0
          if (d0 < 0 === d1 < 0) continue
          const t = d0 / (d0 - d1)
          const c0 = corners[e0]
          const c1 = corners[e1]
          ax += c0[0] + (c1[0] - c0[0]) * t
          ay += c0[1] + (c1[1] - c0[1]) * t
          az += c0[2] + (c1[2] - c0[2]) * t
          cnt++
        }
        vertOf[cellIdx(i, j, k)] = pos.length / 3
        pos.push(min[0] + (i + ax / cnt) * sx, min[1] + (j + ay / cnt) * sy, min[2] + (k + az / cnt) * sz)
      }
  const tri: number[] = []
  const quad = (a: number, b: number, c: number, d: number, flip: boolean): void => {
    if (a < 0 || b < 0 || c < 0 || d < 0) return
    if (flip) tri.push(a, c, b, b, c, d)
    else tri.push(a, b, c, b, d, c)
  }
  // a quad around every grid edge whose ends differ in sign
  for (let k = 1; k < nz; k++)
    for (let j = 1; j < ny; j++)
      for (let i = 0; i < nx; i++) {
        const d0 = field[idx(i, j, k)] ?? 0
        const d1 = field[idx(i + 1, j, k)] ?? 0
        if (d0 < 0 === d1 < 0) continue
        quad(
          vertOf[cellIdx(i, j - 1, k - 1)] ?? -1,
          vertOf[cellIdx(i, j, k - 1)] ?? -1,
          vertOf[cellIdx(i, j - 1, k)] ?? -1,
          vertOf[cellIdx(i, j, k)] ?? -1,
          d0 < 0,
        )
      }
  for (let k = 1; k < nz; k++)
    for (let j = 0; j < ny; j++)
      for (let i = 1; i < nx; i++) {
        const d0 = field[idx(i, j, k)] ?? 0
        const d1 = field[idx(i, j + 1, k)] ?? 0
        if (d0 < 0 === d1 < 0) continue
        quad(
          vertOf[cellIdx(i - 1, j, k - 1)] ?? -1,
          vertOf[cellIdx(i - 1, j, k)] ?? -1,
          vertOf[cellIdx(i, j, k - 1)] ?? -1,
          vertOf[cellIdx(i, j, k)] ?? -1,
          d0 < 0,
        )
      }
  for (let k = 0; k < nz; k++)
    for (let j = 1; j < ny; j++)
      for (let i = 1; i < nx; i++) {
        const d0 = field[idx(i, j, k)] ?? 0
        const d1 = field[idx(i, j, k + 1)] ?? 0
        if (d0 < 0 === d1 < 0) continue
        quad(
          vertOf[cellIdx(i - 1, j - 1, k)] ?? -1,
          vertOf[cellIdx(i, j - 1, k)] ?? -1,
          vertOf[cellIdx(i - 1, j, k)] ?? -1,
          vertOf[cellIdx(i, j, k)] ?? -1,
          d0 < 0,
        )
      }
  // normals: SDF gradient by central differences
  const positions = new Float32Array(pos)
  const normals = new Float32Array(pos.length)
  const e = 0.004
  for (let v = 0; v < positions.length; v += 3) {
    const x = positions[v] ?? 0
    const y = positions[v + 1] ?? 0
    const z = positions[v + 2] ?? 0
    const gx = brainSdf(x + e, y, z) - brainSdf(x - e, y, z)
    const gy = brainSdf(x, y + e, z) - brainSdf(x, y - e, z)
    const gz = brainSdf(x, y, z + e) - brainSdf(x, y, z - e)
    const l = Math.hypot(gx, gy, gz) || 1
    normals[v] = gx / l
    normals[v + 1] = gy / l
    normals[v + 2] = gz / l
  }
  return { positions, normals, indices: new Uint32Array(tri) }
}
