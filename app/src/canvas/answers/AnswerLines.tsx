// Lines over the particles of all answer views (09 §6, §6.0, §1.10), in world space and projected every
// frame the camera moves like the cluster rings (Rings.tsx), so they turn with the picture in 3D
// (16 §1.1). Two sets, each in its own SVG that covers only its lines' box (spec 20 §3.3,
// overlayBox.ts):
// * the guides of 6.1–6.9 — stream contours, Sankey ribbons, chords, histogram rings, return arcs,
//   lifelines, axes — from the worker's `line` guides (vizStore);
// * the marks of 6.10–6.17 — the cumulative line of Columns, the bump lines of Ranks, Quiet's
//   threshold, the layer seams of Strata, the chain and satellites of Seals, the reaction lines of
//   Origins, the lifelines of Directions — from the answer store's overlay.
// Both hide while a morph flies, fade in over 300 ms on the engine clock when it lands, and follow the
// picture's fade under Off.
import { useEffect, useMemo, useRef, type ReactElement } from 'react'
import { project } from '../engine/math'
import { fitBox, placeBox, type OverlayBox } from '../overlayBox'
import { useViz } from '../vizStore'
import { vizIndex } from '../vizIndex'
import { isAnswerB } from './names'
import { cssColour } from './colour'
import { useAnswerB } from './store'
import s from './answers.module.css'

/** Every answer view's lines: the guides of 6.1–6.9 and the marks of 6.10–6.17. */
export function AnswerLines(): ReactElement {
  return (
    <>
      <GuideLines />
      <MarkLines />
    </>
  )
}

const colour = (c: number): string =>
  c >= 0 ? cssColour(c) : c === -2 ? 'var(--line-strong)' : 'var(--text-3)'

/** guide lines of the ANSWERS 6.1–6.9 (the worker's `line` guides) */
function GuideLines(): ReactElement | null {
  const svg = useRef<SVGSVGElement>(null)
  const guides = useViz((st) => st.guides)
  const lines = useMemo(() => guides.filter((g) => g.kind === 'line' && g.path !== undefined), [guides])
  const vis = useRef(0)

  useEffect(() => {
    const e = vizIndex.engine
    const el = svg.current
    if (e === null || el === null || lines.length === 0) return undefined
    const paths = Array.from(el.querySelectorAll('path'))
    const box: OverlayBox = { x: 0, y: 0, w: 0, h: 0 }
    let lastT = e.simTime
    let lastKey = ''
    let rendered = true
    const update = (): void => {
      const st = useViz.getState()
      const dt = Math.max(0, e.simTime - lastT)
      lastT = e.simTime
      const hide = st.morphing && st.motion !== 'off'
      vis.current = hide
        ? Math.max(0, vis.current - dt / 0.12)
        : st.motion === 'off'
          ? 1
          : Math.min(1, vis.current + dt / 0.3)
      const alpha = vis.current * e.pictureFade
      el.style.opacity = alpha.toFixed(3)
      const show = alpha.toFixed(3) !== '0.000'
      if (show !== rendered) {
        rendered = show
        el.style.display = show ? '' : 'none'
      }
      if (!show) return
      const w = e.canvas.clientWidth
      const h = e.canvas.clientHeight
      const m = e.camera.viewProj
      // nothing moved: the lines stay as drawn
      const key = `${String(w)}:${String(h)}:${Array.prototype.join.call(m, ',')}`
      if (key === lastKey) return
      lastKey = key
      let x0 = Infinity
      let y0 = Infinity
      let x1 = -Infinity
      let y1 = -Infinity
      const screen: number[][] = lines.map((a) => {
        const p = a.path ?? []
        const out: number[] = []
        for (let k = 0; k + 2 < p.length; k += 3) {
          const x = p[k] ?? NaN
          if (Number.isNaN(x)) {
            out.push(NaN, NaN)
            continue
          }
          const q = project(m, [x, p[k + 1] ?? 0, p[k + 2] ?? 0])
          if (q[3] <= 1e-4) {
            out.push(NaN, NaN)
            continue
          }
          const sx = ((q[0] / q[3]) * 0.5 + 0.5) * w
          const sy = (1 - ((q[1] / q[3]) * 0.5 + 0.5)) * h
          out.push(sx, sy)
          x0 = Math.min(x0, sx)
          y0 = Math.min(y0, sy)
          x1 = Math.max(x1, sx)
          y1 = Math.max(y1, sy)
        }
        return out
      })
      if (fitBox(box, x0 - 2, y0 - 2, x1 + 2, y1 + 2, w, h)) placeBox(el, box)
      screen.forEach((pts, k) => {
        const node = paths[k]
        if (node === undefined) return
        let d = ''
        let pen = false
        for (let j = 0; j + 1 < pts.length; j += 2) {
          const x = pts[j] ?? NaN
          if (Number.isNaN(x)) {
            pen = false
            continue
          }
          const y = pts[j + 1] ?? 0
          d += `${pen ? 'L' : 'M'}${(x - box.x).toFixed(1)} ${(y - box.y).toFixed(1)}`
          pen = true
        }
        node.setAttribute('d', d)
      })
    }
    update()
    e.frameListeners.add(update)
    return () => {
      e.frameListeners.delete(update)
    }
  }, [lines])

  if (lines.length === 0) return null
  return (
    <svg ref={svg} className={s.guides} aria-hidden="true">
      {lines.map((a) => {
        const st = a.line ?? { c: -1 }
        const c = colour(st.c)
        return (
          <path
            key={a.key}
            className={st.dash === true ? `${s.guide} ${s.dash}` : s.guide}
            style={{
              stroke: c,
              strokeWidth: `${String(st.w ?? 1)}px`,
              strokeOpacity: st.a ?? 1,
              fill: st.fill === undefined ? 'none' : c,
              fillOpacity: st.fill ?? 0,
            }}
          />
        )
      })}
    </svg>
  )
}

const PAD = 6

/** lines and marks of the views 6.10–6.17 (the answer store's overlay) */
function MarkLines(): ReactElement | null {
  const svg = useRef<SVGSVGElement>(null)
  const overlay = useAnswerB((st) => st.overlay)
  const overlayForm = useAnswerB((st) => st.overlayForm)
  const form = useViz((st) => st.form)
  const show = overlay !== null && overlayForm === form && isAnswerB(form)
  const vis = useRef(0)

  useEffect(() => {
    const e = vizIndex.engine
    const el = svg.current
    if (e === null || el === null || overlay === null || !show) return undefined
    const paths = Array.from(el.querySelectorAll('path'))
    const dots = Array.from(el.querySelectorAll('circle'))
    const box: OverlayBox = { x: 0, y: 0, w: 0, h: 0 }
    let lastT = e.simTime
    let lastKey = ''
    let rendered = true
    const update = (): void => {
      const st = useViz.getState()
      const dt = Math.max(0, e.simTime - lastT)
      lastT = e.simTime
      const hide = st.morphing && st.motion !== 'off'
      vis.current = hide
        ? Math.max(0, vis.current - dt / 0.12)
        : st.motion === 'off'
          ? 1
          : Math.min(1, vis.current + dt / 0.3)
      const alpha = vis.current * e.pictureFade
      el.style.opacity = alpha.toFixed(3)
      const on = alpha.toFixed(3) !== '0.000'
      if (on !== rendered) {
        rendered = on
        el.style.display = on ? '' : 'none'
      }
      if (!on) return
      const w = e.canvas.clientWidth
      const h = e.canvas.clientHeight
      const m = e.camera.viewProj
      // only when the camera or the canvas changed
      const key = `${String(w)}x${String(h)}:${Array.from(m, (v) => v.toFixed(5)).join(',')}`
      if (key === lastKey) return
      lastKey = key
      const screen = (x: number, y: number, z: number): [number, number] | null => {
        const p = project(m, [x, y, z])
        if (p[3] <= 1e-4) return null
        return [((p[0] / p[3]) * 0.5 + 0.5) * w, (1 - ((p[1] / p[3]) * 0.5 + 0.5)) * h]
      }
      let x0 = Infinity
      let y0 = Infinity
      let x1 = -Infinity
      let y1 = -Infinity
      const grow = (q: [number, number], r = 0): void => {
        x0 = Math.min(x0, q[0] - r)
        y0 = Math.min(y0, q[1] - r)
        x1 = Math.max(x1, q[0] + r)
        y1 = Math.max(y1, q[1] + r)
      }
      const projP = overlay.paths.map((p) => {
        const out: ([number, number] | null)[] = []
        for (let k = 0; k + 2 < p.pts.length; k += 3) {
          const q = screen(p.pts[k] ?? 0, p.pts[k + 1] ?? 0, p.pts[k + 2] ?? 0)
          if (q !== null) grow(q)
          out.push(q)
        }
        return out
      })
      const projD = overlay.dots.map((d) => {
        const q = screen(d.x, d.y, d.z)
        if (q !== null) grow(q, d.r)
        return q
      })
      if (fitBox(box, x0 - PAD, y0 - PAD, x1 + PAD, y1 + PAD, w, h)) placeBox(el, box)
      projP.forEach((pts, k) => {
        const node = paths[k]
        const def = overlay.paths[k]
        if (node === undefined || def === undefined) return
        // segment lists ("seg-…") are pairs; everything else is one polyline
        const pairs = def.cls.startsWith('seg-')
        let d = ''
        pts.forEach((q, j) => {
          if (q === null) return
          const cmd = pairs ? (j % 2 === 0 ? 'M' : 'L') : j === 0 || pts[j - 1] === null ? 'M' : 'L'
          d += `${cmd}${(q[0] - box.x).toFixed(1)} ${(q[1] - box.y).toFixed(1)}`
        })
        node.setAttribute('d', d)
      })
      projD.forEach((q, k) => {
        const node = dots[k]
        const def = overlay.dots[k]
        if (node === undefined || def === undefined) return
        if (q === null) {
          node.setAttribute('r', '0')
          return
        }
        node.setAttribute('cx', (q[0] - box.x).toFixed(1))
        node.setAttribute('cy', (q[1] - box.y).toFixed(1))
        node.setAttribute('r', String(def.r))
      })
    }
    update()
    e.frameListeners.add(update)
    return () => {
      e.frameListeners.delete(update)
    }
  }, [overlay, show])

  if (!show) return null
  return (
    <svg ref={svg} className={s.lines} aria-hidden="true">
      {overlay.paths.map((p, k) => (
        <path
          key={`p${String(k)}`}
          className={s.mark}
          data-cls={p.cls}
          style={p.color === undefined ? undefined : { stroke: cssColour(p.color) }}
        />
      ))}
      {overlay.dots.map((d, k) => (
        <circle
          key={`d${String(k)}`}
          className={s.mark}
          data-cls={d.cls}
          style={d.color === undefined ? undefined : { fill: cssColour(d.color) }}
        />
      ))}
    </svg>
  )
}
