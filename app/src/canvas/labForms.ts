// Synthetic forms of the engine labs (`#engine`, `#gpulab`): a shell cloud and a flat grid with N points.
import { Camera } from './engine/camera/Camera'
import type { Layout } from './engine/Engine'
import { COLOR } from './engine/palette'

const DEG = Math.PI / 180

export function cloud(n: number): Layout {
  const target = new Float32Array(n * 4)
  const color = new Uint8Array(n)
  const size = new Float32Array(n)
  const ga = Math.PI * (3 - Math.sqrt(5))
  for (let i = 0; i < n; i++) {
    const y = 1 - (2 * (i + 0.5)) / n
    const r = Math.sqrt(1 - y * y)
    const phi = i * ga
    const shell = 0.82 + 0.18 * Math.cbrt(((i * 2654435761) >>> 0) / 4294967296)
    target.set(
      [Math.cos(phi) * r * shell * 1.25, y * shell * 0.85, Math.sin(phi) * r * shell * 0.8, 1],
      i * 4,
    )
    color[i] = COLOR.data(Math.floor(((Math.atan2(y, Math.cos(phi) * r) + Math.PI) / (2 * Math.PI)) * 7))
    size[i] = 1
  }
  return {
    count: n,
    target,
    color,
    size,
    baseSize: 2.6,
    radius: 1.3,
    home: {
      target: [0, 0, 0],
      distance: Camera.frameDistance(1.3, 35 * DEG, 1.6),
      yaw: 18 * DEG,
      pitch: -12 * DEG,
      fovY: 35 * DEG,
      panX: 0,
      panY: 0,
    },
  }
}

export function grid(n: number, aspect: number): Layout {
  const target = new Float32Array(n * 4)
  const color = new Uint8Array(n)
  const size = new Float32Array(n)
  const cols = Math.ceil(Math.sqrt(n * aspect))
  const rows = Math.ceil(n / cols)
  const w = 3.0
  const sp = Math.min(w / cols, w / aspect / rows)
  for (let i = 0; i < n; i++) {
    const cx = i % cols
    const cy = Math.floor(i / cols)
    target.set([(cx - (cols - 1) / 2) * sp, ((rows - 1) / 2 - cy) * sp, 0, 1], i * 4)
    color[i] = COLOR.data(Math.floor((i / n) * 7))
    size[i] = 1
  }
  const fov = 1.2 * DEG
  const h = (w / aspect) * 1.15
  return {
    count: n,
    target,
    color,
    size,
    baseSize: 3,
    radius: 1.6,
    home: {
      target: [0, 0, 0],
      distance: h / (2 * Math.tan(fov / 2)),
      yaw: 0,
      pitch: 0,
      fovY: fov,
      panX: 0,
      panY: 0,
    },
  }
}
