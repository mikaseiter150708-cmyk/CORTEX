// Flow's particles flow (09 §6.2): every entry runs its own path Space → Project → Kind,
// `u_i(t) = frac(hash01(oid) + t / T)` with T = 12 s (Calm 24 s); Off stands still where the worker
// placed it (u = hash01). On the engine clock, so film mode records it frame by frame. No DOM.
import { useEffect, useMemo } from 'react'
import { vizIndex } from '../vizIndex'
import { useViz } from '../vizStore'
import { along, rest } from './flowPath'

export function FlowMotion(): null {
  const guides = useViz((st) => st.guides)
  const form = useViz((st) => st.form)
  const motion = useViz((st) => st.motion)
  const dims = useViz((st) => st.spec.dims)
  const stations = useMemo(() => {
    const m = new Map<number, number[]>()
    for (const g of guides)
      if (g.kind === 'flow' && g.g !== undefined && g.path !== undefined) m.set(g.g, g.path)
    return m
  }, [guides])

  useEffect(() => {
    const e = vizIndex.engine
    if (e === null || form !== 'flow' || stations.size === 0 || motion === 'off') return undefined
    const period = motion === 'calm' ? 24 : 12
    const threeD = dims === 3
    let buf: Float32Array | null = null
    const step = (): void => {
      const l = vizIndex.layout
      if (l === null || l.group === undefined) return
      const n = vizIndex.layers.length
      if (buf?.length !== n * 4) buf = new Float32Array(n * 4)
      const b = buf
      const shift = e.simTime / period
      for (let i = 0; i < n; i++) {
        const o = i * 4
        const a = l.target[o + 3] ?? 0
        const st = vizIndex.layers[i] === 0 && a > 0 ? stations.get(l.group[i] ?? -1) : undefined
        if (st === undefined) {
          b[o] = l.target[o] ?? 0
          b[o + 1] = l.target[o + 1] ?? 0
          b[o + 2] = l.target[o + 2] ?? 0
        } else {
          const v = rest(i) + shift
          const u = v - Math.floor(v)
          along(st, i, u, b, o, threeD)
          // a path starts again at its space: the particle fades out at the end and in at the start
          b[o + 3] = a * Math.min(1, u / 0.04, (1 - u) / 0.04)
          continue
        }
        b[o + 3] = a
      }
      e.drift(b)
    }
    e.frameListeners.add(step)
    return () => {
      e.frameListeners.delete(step)
    }
  }, [stations, form, motion, dims])
  return null
}
