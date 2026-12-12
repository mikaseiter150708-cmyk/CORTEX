// The searchlight (09 §9.17) in every form and answer view: when a search lights entries, a wedge of
// light falls from 15 % above the canvas's top edge, straight above them, onto the bounding ellipse of
// the cluster that holds most of the hits (the layout group with the most hits). Intensity
// 0.12 · smoothstep at the edge (10–15 %), brighter towards the cluster (0.6× at the top, 1× at the
// cluster), a soft rim of 8 % of the cone's width, 2 % grain against banding, added in --text. It fades
// in over 500 ms and follows the cluster with a spring (k 40) as the camera moves. Calm: the same
// without any camera lean; Off: no cone (the hits stay highlighted).
// Drawn as an SVG over the canvas with `mix-blend-mode: screen` (additive in --text) instead of a pass
// before the bloom: the post chain has no free slot for it, and screen over the composite reads the
// same on the dark themes.
import { useEffect, useRef, type ReactElement, type RefObject } from 'react'
import { useStore } from '../../lib/store'
import { project } from '../engine/math'
import { useViz } from '../vizStore'
import { vizIndex } from '../vizIndex'
import s from './answers.module.css'

/** Object ids of the hits of the current search page. */
function hitOids(nums: number[]): number[] {
  if (nums.length === 0) return []
  const want = new Set(nums)
  const out: number[] = []
  const refs = vizIndex.refs
  for (let i = 0; i < refs.length; i++) if (vizIndex.layers[i] === 0 && want.has(refs[i] ?? -1)) out.push(i)
  return out
}

/** The hits in the group with the most hits (the cluster the light falls on). */
export function clusterOf(oids: number[], group: Uint32Array | undefined): number[] {
  if (group === undefined || oids.length === 0) return oids
  const count = new Map<number, number>()
  for (const i of oids) count.set(group[i] ?? 0, (count.get(group[i] ?? 0) ?? 0) + 1)
  let best = -1
  let bestN = 0
  for (const [g, n] of count)
    if (n > bestN || (n === bestN && g < best)) {
      best = g
      bestN = n
    }
  return oids.filter((i) => (group[i] ?? 0) === best)
}

/** Follows the hits' cluster every frame; returns the cleanup. */
function follow(
  e: NonNullable<typeof vizIndex.engine>,
  el: SVGSVGElement,
  cone: RefObject<SVGPolygonElement | null>,
  pool: RefObject<SVGEllipseElement | null>,
): () => void {
  let hits: number[] = []
  const pick = (): void => {
    const st = useStore.getState()
    const nums: number[] = []
    if (st.query.trim() !== '') for (const h of st.results) if (h.num !== undefined) nums.push(h.num)
    hits = clusterOf(hitOids(nums), vizIndex.layout?.group)
  }
  pick()
  const unsub = useStore.subscribe((st, prev) => {
    if (st.results !== prev.results || st.query !== prev.query) pick()
  })
  // spring-followed ellipse (centre x, y, radii) and the fade
  const cur = { x: 0, y: 0, rx: 0, ry: 0, a: 0, init: false }
  const vel = { x: 0, y: 0, rx: 0, ry: 0 }
  let lastT = e.simTime
  const update = (): void => {
    const dt = Math.min(0.05, Math.max(0, e.simTime - lastT))
    lastT = e.simTime
    const w = e.canvas.clientWidth
    const h = e.canvas.clientHeight
    const t = vizIndex.layout?.target
    let goal: { x: number; y: number; rx: number; ry: number } | null = null
    if (t !== undefined && hits.length > 0 && !useViz.getState().morphing) {
      let sx = 0
      let sy = 0
      let n = 0
      const pts: [number, number][] = []
      for (const i of hits) {
        if ((t[i * 4 + 3] ?? 0) <= 0) continue
        const p = project(e.camera.viewProj, [t[i * 4] ?? 0, t[i * 4 + 1] ?? 0, t[i * 4 + 2] ?? 0])
        if (p[3] <= 1e-4) continue
        const q: [number, number] = [((p[0] / p[3]) * 0.5 + 0.5) * w, (1 - ((p[1] / p[3]) * 0.5 + 0.5)) * h]
        pts.push(q)
        sx += q[0]
        sy += q[1]
        n++
      }
      if (n > 0) {
        const cx = sx / n
        const cy = sy / n
        let vx = 0
        let vy = 0
        for (const [x, y] of pts) {
          vx += (x - cx) ** 2
          vy += (y - cy) ** 2
        }
        // the bounding ellipse: two standard deviations, never smaller than a few points
        goal = {
          x: cx,
          y: cy,
          rx: Math.max(24, 2 * Math.sqrt(vx / n)),
          ry: Math.max(14, 2 * Math.sqrt(vy / n)),
        }
      }
    }
    const fade = goal === null ? -dt / 0.3 : dt / 0.5
    cur.a = Math.min(1, Math.max(0, cur.a + fade))
    if (goal !== null) {
      if (!cur.init) {
        Object.assign(cur, goal, { init: true })
      } else {
        // critically damped spring, k = 40 (09 §9.17)
        const k = 40
        const c = 2 * Math.sqrt(k)
        for (const key of ['x', 'y', 'rx', 'ry'] as const) {
          const acc = k * (goal[key] - cur[key]) - c * vel[key]
          vel[key] += acc * dt
          cur[key] += vel[key] * dt
        }
      }
    }
    if (cur.a <= 0) {
      cur.init = false
      el.style.display = 'none'
      return
    }
    el.style.display = ''
    el.style.opacity = cur.a.toFixed(3)
    // apex 15 % of the height above the top edge, straight above the cluster; the wedge meets the
    // ellipse's left and right ends
    const ax = cur.x
    const ay = -0.15 * h
    cone.current?.setAttribute(
      'points',
      `${(ax - 6).toFixed(1)},${ay.toFixed(1)} ${(ax + 6).toFixed(1)},${ay.toFixed(1)} ${(cur.x + cur.rx).toFixed(1)},${cur.y.toFixed(1)} ${(cur.x - cur.rx).toFixed(1)},${cur.y.toFixed(1)}`,
    )
    const pe = pool.current
    if (pe !== null) {
      pe.setAttribute('cx', cur.x.toFixed(1))
      pe.setAttribute('cy', cur.y.toFixed(1))
      pe.setAttribute('rx', cur.rx.toFixed(1))
      pe.setAttribute('ry', cur.ry.toFixed(1))
    }
  }
  e.frameListeners.add(update)
  return () => {
    unsub()
    e.frameListeners.delete(update)
  }
}

export function Searchlight(): ReactElement | null {
  const svg = useRef<SVGSVGElement>(null)
  const cone = useRef<SVGPolygonElement>(null)
  const pool = useRef<SVGEllipseElement>(null)
  const motion = useViz((st) => st.motion)

  useEffect(() => {
    if (motion === 'off') return undefined
    let stop: (() => void) | null = null
    let on: unknown = null
    // the engine may start (or be made anew) after this overlay mounts: follow the current one
    const attach = (): void => {
      const e = vizIndex.engine
      const el = svg.current
      if (e === null || el === null || e === on) return
      stop?.()
      on = e
      stop = follow(e, el, cone, pool)
    }
    attach()
    const timer = window.setInterval(attach, 500)
    return () => {
      window.clearInterval(timer)
      stop?.()
    }
  }, [motion])

  if (motion === 'off') return null
  return (
    <svg ref={svg} className={s.searchlight} aria-hidden="true" style={{ display: 'none' }}>
      <defs>
        <linearGradient id="cx-searchlight" x1="0" y1="0" x2="0" y2="1">
          <stop offset="0" stopColor="var(--text)" stopOpacity="0.072" />
          <stop offset="1" stopColor="var(--text)" stopOpacity="0.12" />
        </linearGradient>
        <filter id="cx-searchlight-soft" x="-20%" y="-5%" width="140%" height="110%">
          <feGaussianBlur in="SourceGraphic" stdDeviation="6" result="soft" />
          <feTurbulence type="fractalNoise" baseFrequency="0.9" numOctaves="1" seed="7" result="noise" />
          <feColorMatrix
            in="noise"
            type="matrix"
            values="0 0 0 0 1  0 0 0 0 1  0 0 0 0 1  0 0 0 0.02 0"
            result="grain"
          />
          <feComposite in="grain" in2="soft" operator="in" result="g" />
          <feMerge>
            <feMergeNode in="soft" />
            <feMergeNode in="g" />
          </feMerge>
        </filter>
      </defs>
      <g filter="url(#cx-searchlight-soft)">
        <polygon ref={cone} fill="url(#cx-searchlight)" />
        <ellipse ref={pool} fill="var(--text)" fillOpacity="0.12" />
      </g>
    </svg>
  )
}
