// Lines, boxes and marks of the Range views over the particles (spec 19 §2): the treemap's edges
// (1 px, field colour), the bundled lines of Bridges, the bridge markers of Fields × Time, the arcs of
// Transfers, the boxes and links of Lineage. They live in world space and are projected whenever the
// camera moves, so they turn with the view (spec 16); hidden while a morph flies and faded on the
// engine clock like the cluster rims. The SVG covers only the drawing's box (spec 20 §3.3).
// Also here: the bridge under the pointer with its evidence verbatim, the idea column of Lineage, and
// the treemap's click-to-zoom.
import { useEffect, useRef, useState, type ReactElement } from 'react'
import { day } from '../../lib/format'
import { project } from '../engine/math'
import { fitBox, placeBox, type OverlayBox } from '../overlayBox'
import { useViz } from '../vizStore'
import { vizIndex } from '../vizIndex'
import { isRange } from './names'
import { useRange } from './store'
import s from './range.module.css'

const PAD = 8
/** a bridge counts as under the pointer within this many CSS px */
const HOVER_PX = 16

const colorStyle = (c: number | undefined, prop: 'stroke' | 'fill'): Record<string, string> | undefined =>
  c === undefined ? undefined : { [prop]: `var(--data-${String(c)})` }

/** Is (x, y) inside the polygon `q` (screen points)? */
function inside(q: [number, number][], x: number, y: number): boolean {
  let hit = false
  for (let i = 0, j = q.length - 1; i < q.length; j = i++) {
    const a = q[i]
    const b = q[j]
    if (a === undefined || b === undefined) continue
    if (a[1] > y !== b[1] > y && x < ((b[0] - a[0]) * (y - a[1])) / (b[1] - a[1] || 1e-9) + a[0]) hit = !hit
  }
  return hit
}

export function RangeLines(): ReactElement | null {
  const svg = useRef<SVGSVGElement>(null)
  const overlay = useRange((st) => st.overlay)
  const overlayForm = useRange((st) => st.overlayForm)
  const zoom = useRange((st) => st.zoom)
  const hover = useRange((st) => st.hoverBridge)
  const form = useViz((st) => st.form)
  const morphing = useViz((st) => st.morphing)
  const show = overlay !== null && overlayForm === form && isRange(form)
  const vis = useRef(0)
  const [cardAt, setCardAt] = useState<[number, number] | null>(null)

  useEffect(() => {
    const e = vizIndex.engine
    const el = svg.current
    if (e === null || el === null || overlay === null || !show) return undefined
    const paths = Array.from(el.querySelectorAll('path'))
    const polys = Array.from(el.querySelectorAll('polygon'))
    const dots = Array.from(el.querySelectorAll('circle'))
    const box: OverlayBox = { x: 0, y: 0, w: 0, h: 0 }
    let lastT = e.simTime
    let lastKey = ''
    let rendered = true
    // projected field rectangles (Range) and bridge dots (Bridges), for click and hover
    let fieldPolys: { field: number; q: [number, number][] }[] = []
    let bridgeAt: ([number, number] | null)[] = []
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
      // the bridge under the pointer (or the demo's pointer)
      if (bridgeAt.length > 0) {
        let ptr = vizIndex.pointer
        const demo = st.demoCursor
        if (ptr === null && demo !== null) {
          const q = project(e.camera.viewProj, demo)
          if (q[3] > 0)
            ptr = [
              ((q[0] / q[3]) * 0.5 + 0.5) * e.canvas.clientWidth,
              (1 - ((q[1] / q[3]) * 0.5 + 0.5)) * e.canvas.clientHeight,
            ]
        }
        let best = -1
        let bd = HOVER_PX
        if (ptr !== null) {
          const [px, py] = ptr
          bridgeAt.forEach((q, k) => {
            if (q === null) return
            const d = Math.hypot(q[0] - px, q[1] - py)
            if (d < bd) {
              bd = d
              best = k
            }
          })
        }
        const cur = useRange.getState().hoverBridge
        const next = best >= 0 ? best : null
        if (next !== cur) {
          useRange.getState().setHoverBridge(next)
          const q = next === null ? null : (bridgeAt[next] ?? null)
          setCardAt(q === null ? null : [q[0], q[1]])
        }
      }
      const w = e.canvas.clientWidth
      const h = e.canvas.clientHeight
      const m = e.camera.viewProj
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
      fieldPolys = []
      const projR = overlay.rects.map((r) => {
        const [ax, ay, bx, by, z] = r.r
        const q = [screen(ax, ay, z), screen(bx, ay, z), screen(bx, by, z), screen(ax, by, z)]
        if (q.some((x) => x === null)) return null
        const pts = q as [number, number][]
        for (const p of pts) grow(p)
        if (r.field !== undefined) fieldPolys.push({ field: r.field, q: pts })
        return pts
      })
      bridgeAt = []
      const projD = overlay.dots.map((d) => {
        const q = screen(d.x, d.y, d.z)
        if (q !== null) grow(q, d.r)
        if (d.bridge !== undefined) bridgeAt[d.bridge] = q
        return q
      })
      if (fitBox(box, x0 - PAD, y0 - PAD, x1 + PAD, y1 + PAD, w, h)) placeBox(el, box)
      projP.forEach((pts, k) => {
        const node = paths[k]
        if (node === undefined) return
        let d = ''
        pts.forEach((q, j) => {
          if (q === null) return
          d += `${j === 0 || pts[j - 1] === null ? 'M' : 'L'}${(q[0] - box.x).toFixed(1)} ${(q[1] - box.y).toFixed(1)}`
        })
        node.setAttribute('d', d)
      })
      projR.forEach((q, k) => {
        const node = polys[k]
        if (node === undefined) return
        node.setAttribute(
          'points',
          q === null
            ? ''
            : q.map((p) => `${(p[0] - box.x).toFixed(1)},${(p[1] - box.y).toFixed(1)}`).join(' '),
        )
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
    // Range: a click on a field zooms into it (19 §2), a drag does not
    let down: [number, number] | null = null
    const onDown = (ev: PointerEvent): void => {
      down = [ev.clientX, ev.clientY]
    }
    const onUp = (ev: PointerEvent): void => {
      if (down === null || Math.hypot(ev.clientX - down[0], ev.clientY - down[1]) > 4) return
      down = null
      if (useViz.getState().form !== 'range' || useRange.getState().zoom !== null) return
      const r = e.canvas.getBoundingClientRect()
      const x = ev.clientX - r.left
      const y = ev.clientY - r.top
      const hit = fieldPolys.find((f) => inside(f.q, x, y))
      if (hit !== undefined) zoomTo(hit.field)
    }
    update()
    e.frameListeners.add(update)
    e.canvas.addEventListener('pointerdown', onDown)
    e.canvas.addEventListener('pointerup', onUp)
    return () => {
      e.frameListeners.delete(update)
      e.canvas.removeEventListener('pointerdown', onDown)
      e.canvas.removeEventListener('pointerup', onUp)
      useRange.getState().setHoverBridge(null)
      setCardAt(null)
    }
  }, [overlay, show])

  if (!show) return null
  const card = hover !== null ? overlay.bridges?.[hover] : undefined
  return (
    <>
      <svg ref={svg} className={s.lines} aria-hidden="true">
        {overlay.rects.map((r, k) => (
          <polygon
            key={`r${String(k)}`}
            className={s.mark}
            data-cls={r.cls}
            style={colorStyle(r.color, 'stroke')}
          />
        ))}
        {overlay.paths.map((p, k) => (
          <path
            key={`p${String(k)}`}
            className={s.mark}
            data-cls={p.cls}
            style={colorStyle(p.color, 'stroke')}
          />
        ))}
        {overlay.dots.map((d, k) => (
          <circle
            key={`d${String(k)}`}
            className={s.mark}
            data-cls={d.cls}
            style={colorStyle(d.color, 'fill')}
          />
        ))}
      </svg>
      {form === 'range' && zoom !== null && !morphing ? (
        <button
          className={s.back}
          onClick={() => {
            zoomTo(null)
          }}
        >
          All fields
        </button>
      ) : null}
      {card !== undefined && cardAt !== null ? (
        <div
          className={s.card}
          role="status"
          style={{
            left: `${String(Math.max(8, cardAt[0] - 356))}px`,
            top: `${String(Math.max(8, cardAt[1] - 40))}px`,
          }}
        >
          <p className={s.cardTitle}>{card.label}</p>
          {card.evidence.map((ev) => (
            <blockquote key={ev.record_id} className={s.quote}>
              <span className={s.quoteField}>
                {ev.field_name ?? 'No field'} · {day(ev.at)}
              </span>
              {ev.text}
            </blockquote>
          ))}
        </div>
      ) : null}
      {form === 'lineage' && overlay.idea !== undefined && !morphing ? (
        <aside className={s.idea} aria-label="The idea">
          <div className={s.ideaKind}>
            {overlay.idea.kind} · {overlay.idea.field ?? 'No field'} · {day(overlay.idea.at)}
          </div>
          <p className={s.ideaText}>{overlay.idea.text}</p>
        </aside>
      ) : null}
    </>
  )
}

/** Zoom the treemap into a field (null: out again) and lay it out anew. */
export function zoomTo(field: number | null): void {
  useRange.getState().setZoom(field)
  const v = useViz.getState()
  if (v.form === 'range') v.request?.('range')
}
