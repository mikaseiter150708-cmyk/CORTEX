// Cluster rim rings (09 §5.7) and the thin circle of an empty shell (09 §5.6): every cluster carries a coloured ring (1.5 px, group colour, α 0.8,
// radius R + 4 px); in 3D the ring is the sphere's silhouette, always facing the camera. Drawn as SVG,
// projected every frame; hidden while a morph flies.
// Memory (spec 20 §3.3): the SVG lies over the composited canvas and is drawn anew every frame, so
// WebKit keeps one to four backing stores of its size. It covers only the rings' bounding box (a
// fifth of the canvas in Clusters and Shells), moved and grown with some slack, and it is not rendered
// at all while the rings are faded out.
import { useEffect, useMemo, useRef, type ReactElement } from 'react'
import { project } from './engine/math'
import { useViz } from './vizStore'
import { vizIndex } from './vizIndex'
import { fitBox, placeBox, type OverlayBox } from './overlayBox'
import { cssColour } from './answers/colour'
import s from './canvas.module.css'

/** half the widest ring stroke and a pixel of antialiasing, in CSS px */
const STROKE = 2

export function Rings(): ReactElement | null {
  const svg = useRef<SVGSVGElement>(null)
  const anchors = useViz((st) => st.anchors)
  const form = useViz((st) => st.form)
  // the rings stay mounted through morphs and fade on the engine clock: out in 120 ms when a flight
  // starts, in over 300 ms when it lands (09 §3.5); Off has no flight and follows the picture's fade
  const rings = useMemo(
    () => (form === 'clusters' || form === 'shells' ? anchors.filter((a) => a.ring !== undefined) : []),
    [anchors, form],
  )
  const vis = useRef(0)

  useEffect(() => {
    const e = vizIndex.engine
    const el = svg.current
    if (e === null || el === null || rings.length === 0) return undefined
    const circles = Array.from(el.querySelectorAll('circle'))
    const at = rings.map(() => [0, 0, 0, 0]) // x, y, r on screen; 1 when placed this frame
    const box: OverlayBox = { x: 0, y: 0, w: 0, h: 0 }
    let rendered = true
    let lastT = e.simTime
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
      // nothing to see: no layer, no backing store
      const show = alpha.toFixed(3) !== '0.000'
      if (show !== rendered) {
        rendered = show
        el.style.display = show ? '' : 'none'
      }
      if (!show) return
      const w = e.canvas.clientWidth
      const h = e.canvas.clientHeight
      const v = e.camera.view
      // camera right axis: a point at centre + right·R gives the on-screen radius of the silhouette
      const right: [number, number, number] = [v[0] ?? 1, v[4] ?? 0, v[8] ?? 0]
      let x0 = Infinity
      let y0 = Infinity
      let x1 = -Infinity
      let y1 = -Infinity
      rings.forEach((a, k) => {
        const o = at[k]
        const r = a.ring
        if (o === undefined || r === undefined) return
        o[3] = 0
        const p = project(e.camera.viewProj, [r[0], r[1], r[2]])
        const q = project(e.camera.viewProj, [
          r[0] + right[0] * r[3],
          r[1] + right[1] * r[3],
          r[2] + right[2] * r[3],
        ])
        if (p[3] <= 0 || q[3] <= 0) return
        const px = ((p[0] / p[3]) * 0.5 + 0.5) * w
        const py = (1 - ((p[1] / p[3]) * 0.5 + 0.5)) * h
        const qx = ((q[0] / q[3]) * 0.5 + 0.5) * w
        const qy = (1 - ((q[1] / q[3]) * 0.5 + 0.5)) * h
        const rad = Math.hypot(qx - px, qy - py) + (r[4] < 0 ? 0 : 4)
        o[0] = px
        o[1] = py
        o[2] = rad
        o[3] = 1
        x0 = Math.min(x0, px - rad)
        y0 = Math.min(y0, py - rad)
        x1 = Math.max(x1, px + rad)
        y1 = Math.max(y1, py + rad)
      })
      if (fitBox(box, x0 - STROKE, y0 - STROKE, x1 + STROKE, y1 + STROKE, w, h)) placeBox(el, box)
      rings.forEach((_, k) => {
        const c = circles[k]
        const o = at[k]
        if (c === undefined || o === undefined || o[3] === 0) return
        c.setAttribute('cx', ((o[0] ?? 0) - box.x).toFixed(1))
        c.setAttribute('cy', ((o[1] ?? 0) - box.y).toFixed(1))
        c.setAttribute('r', (o[2] ?? 0).toFixed(1))
      })
    }
    update()
    e.frameListeners.add(update)
    return () => {
      e.frameListeners.delete(update)
    }
  }, [rings])

  if (rings.length === 0) return null
  return (
    <svg ref={svg} className={s.rings} aria-hidden="true">
      {rings.map((a) => (
        <circle
          key={a.key}
          className={(a.ring?.[4] ?? 0) < 0 ? s.ringEmpty : s.ring2}
          style={(a.ring?.[4] ?? 0) < 0 ? undefined : { stroke: cssColour(a.ring?.[4] ?? 0) }}
        />
      ))}
    </svg>
  )
}
