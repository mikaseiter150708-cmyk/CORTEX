// Screen-space effects over the canvas: click rings (09 §9.5) and the boot heartbeat (09 §9.1).
// Drawn as SVG/DOM so they stay crisp; positions follow the camera every frame. The SVG lies over the
// composited canvas, so WebKit gives it a backing store of its own size whenever it is rendered: it
// is rendered only while a ring lives, and only as large as the rings at their full radius (spec 20
// §3.3, overlayBox.ts).
import { useEffect, useRef, type ReactElement } from 'react'
import { project } from './engine/math'
import { useViz } from './vizStore'
import { vizIndex } from './vizIndex'
import { filmHash } from '../lib/uiClock'
import { fitBox, placeBox, type OverlayBox } from './overlayBox'
import s from './canvas.module.css'

/** half the ring's stroke and a pixel of antialiasing, in CSS px */
const STROKE = 2

export function Fx(): ReactElement {
  const svg = useRef<SVGSVGElement>(null)
  const dot = useRef<HTMLDivElement>(null)
  const cursor = useRef<HTMLDivElement>(null)
  // films hide the pointer (09 §11.2: "Cursor ausgeblendet"); the demo pointer shows only in live demos
  const demoCursor = useViz((st) => st.demoCursor !== null) && !filmHash(window.location.hash)
  const boot = useViz((st) => st.bootPhase)
  const motion = useViz((st) => st.motion)
  // the engine exists once data has loaded (child effects run before the canvas creates it)
  const ready = useViz((st) => st.meta !== null)

  useEffect(() => {
    const e = vizIndex.engine
    const el = svg.current
    if (e === null || el === null) return undefined
    const pool: SVGCircleElement[] = []
    let shown = false
    const box: OverlayBox = { x: 0, y: 0, w: 0, h: 0 }
    const update = (): void => {
      // heartbeat (09 §9.1): fade in 0–120 ms, two pulses 1 → 1.8 → 1 at 120 and 330 ms
      const d = dot.current
      if (d !== null) {
        const age = e.simTime - vizIndex.bootT0
        const pulse = (t0: number): number => {
          const x = (age - t0) / 0.2
          return x > 0 && x < 1 ? 0.8 * Math.sin(Math.PI * x) : 0
        }
        const sc = Math.min(1, 0.5 + age / 0.24) + pulse(0.12) + pulse(0.33)
        // the dot sits exactly where the burst starts (the form's home target) and stays into the burst
        // frame, then dies within 120 ms (critic round 4: a black frame, and the burst 90 px aside)
        const home = vizIndex.layout?.home.target
        let px = e.canvas.clientWidth / 2
        let py = e.canvas.clientHeight / 2
        if (home !== undefined) {
          const q = project(e.camera.viewProj, home)
          if (q[3] > 0) {
            px = ((q[0] / q[3]) * 0.5 + 0.5) * e.canvas.clientWidth
            py = (1 - ((q[1] / q[3]) * 0.5 + 0.5)) * e.canvas.clientHeight
          }
        }
        d.style.left = `${String(px)}px`
        d.style.top = `${String(py)}px`
        d.style.transform = `scale(${String(sc)})`
        const fadeIn = Math.min(1, age / 0.12)
        const fadeOut = Math.max(0, Math.min(1, 1 - (age - 0.62) / 0.12))
        d.style.opacity = String(Math.min(fadeIn, fadeOut))
      }
      const w = e.canvas.clientWidth
      const h = e.canvas.clientHeight
      const now = e.simTime
      // film mode: the demo's pointer follows its world position
      const cp = useViz.getState().demoCursor
      const ce = cursor.current
      if (ce !== null && cp !== null) {
        const q = project(e.camera.viewProj, cp)
        const qx = ((q[0] / q[3]) * 0.5 + 0.5) * w
        const qy = (1 - ((q[1] / q[3]) * 0.5 + 0.5)) * h
        ce.style.transform = `translate3d(${String(qx)}px, ${String(qy)}px, 0)`
      }
      const rings = e.shockStarts.filter((r) => now - r.t < (e.motion === 'calm' ? 0.3 : 0.6))
      const show = rings.length > 0 && e.motion !== 'off'
      if (show !== shown) {
        shown = show
        el.style.display = show ? '' : 'none'
      }
      while (pool.length < rings.length) {
        const c = document.createElementNS('http://www.w3.org/2000/svg', 'circle')
        c.setAttribute('class', s.ring)
        el.appendChild(c)
        pool.push(c)
      }
      // where each ring is, then the SVG's box around the rings at their full radius (constant over a
      // ring's life, so the box does not grow with it), then the circles relative to the box
      const R = e.motion === 'calm' ? 110 : 220 // Calm: half the radius (09 §8.5 "Schockwellen-Radius ×0,5")
      let x0 = Infinity
      let y0 = Infinity
      let x1 = -Infinity
      let y1 = -Infinity
      const at = rings.map((r) => {
        const p = project(e.camera.viewProj, r.at)
        const x = ((p[0] / p[3]) * 0.5 + 0.5) * w
        const y = (1 - ((p[1] / p[3]) * 0.5 + 0.5)) * h
        if (Number.isFinite(x) && Number.isFinite(y)) {
          x0 = Math.min(x0, x - R - STROKE)
          y0 = Math.min(y0, y - R - STROKE)
          x1 = Math.max(x1, x + R + STROKE)
          y1 = Math.max(y1, y + R + STROKE)
        }
        return [x, y] as const
      })
      if (show && fitBox(box, x0, y0, x1, y1, w, h)) placeBox(el, box)
      pool.forEach((c, i) => {
        const r = rings[i]
        const xy = at[i]
        if (r === undefined || xy === undefined || e.motion === 'off') {
          c.setAttribute('opacity', '0')
          return
        }
        const age = now - r.t
        const dur = e.motion === 'calm' ? 0.3 : 0.6
        c.setAttribute('cx', String(xy[0] - box.x))
        c.setAttribute('cy', String(xy[1] - box.y))
        c.setAttribute('r', String(R * (1 - Math.exp(-age / 0.14))))
        c.setAttribute('opacity', String(0.6 * (1 - age / dur)))
      })
    }
    e.frameListeners.add(update)
    return () => {
      e.frameListeners.delete(update)
    }
  }, [ready])

  return (
    <>
      <svg ref={svg} className={s.fxLayer} style={{ display: 'none' }} aria-hidden="true" />
      {boot === 'pulse' || (boot === 'burst' && motion === 'full') ? (
        <div ref={dot} className={s.heartbeat} aria-hidden="true" />
      ) : null}
      {demoCursor ? (
        <div ref={cursor} className={s.demoCursor} aria-hidden="true">
          <svg width="14" height="20" viewBox="0 0 14 20">
            <path d="M1 1 L1 16 L5 12 L8 19 L10.5 18 L7.5 11 L13 11 Z" />
          </svg>
        </div>
      ) : null}
    </>
  )
}
