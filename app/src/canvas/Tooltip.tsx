// Canvas tooltip with hover path (09 §1.11, 08 §3.10): the box moves out to the edge of the form,
// along the ray from the form's centre through the point, so it never covers the point; a 1-px line
// joins point and box corner. Positions follow the camera every frame without React re-renders.
import { useEffect, useRef, useState, type ReactElement } from 'react'
import { AuthorMark, Seal } from '../design/icons'
import { day, plain } from '../lib/format'
import type { VizTextItem } from '../lib/api'
import { sourceLabel } from '../shell/Canvas'
import { project } from './engine/math'
import { useViz } from './vizStore'
import { textFor, vizIndex } from './vizIndex'
import { clearOfPanel, fitBox, leftPanelEdge, placeBox, type OverlayBox } from './overlayBox'
import { cardFor, shownAt } from './anatomy/anatomyView'
import { RegionLines } from './anatomy/RegionPin'
import s from './canvas.module.css'

type P2 = [number, number]

function toScreen(x: number, y: number, z: number, w: number, h: number): P2 | null {
  const e = vizIndex.engine
  if (e === null) return null
  const c = project(e.camera.viewProj, [x, y, z])
  if (c[3] <= 1e-4) return null
  return [((c[0] / c[3]) * 0.5 + 0.5) * w, (1 - ((c[1] / c[3]) * 0.5 + 0.5)) * h]
}

/** Screen rectangle of the form (its world bounds projected). */
function formRect(w: number, h: number): { x0: number; y0: number; x1: number; y1: number } | null {
  const { min, max } = vizIndex.bounds
  let x0 = Infinity
  let y0 = Infinity
  let x1 = -Infinity
  let y1 = -Infinity
  for (const x of [min[0], max[0]])
    for (const y of [min[1], max[1]])
      for (const z of [min[2], max[2]]) {
        const p = toScreen(x, y, z, w, h)
        if (p === null) continue
        x0 = Math.min(x0, p[0])
        y0 = Math.min(y0, p[1])
        x1 = Math.max(x1, p[0])
        y1 = Math.max(y1, p[1])
      }
  if (!Number.isFinite(x0)) return null
  return { x0: Math.max(0, x0), y0: Math.max(0, y0), x1: Math.min(w, x1), y1: Math.min(h, y1) }
}

export function Tooltip(): ReactElement | null {
  const hover = useViz((st) => st.hover)
  const [item, setItem] = useState<VizTextItem | null>(null)
  const box = useRef<HTMLDivElement>(null)
  const line = useRef<SVGLineElement>(null)
  const since = useRef(0)

  useEffect(() => {
    let live = true
    if (hover < 0) {
      window.setTimeout(() => {
        if (live) setItem(null)
      }, 0)
      return () => {
        live = false
      }
    }
    since.current = performance.now()
    void textFor(hover)
      .then((it) => {
        if (live) setItem(it)
      })
      .catch(() => {
        if (live) setItem(null)
      })
    return () => {
      live = false
    }
  }, [hover])

  useEffect(() => {
    const e = vizIndex.engine
    if (e === null || hover < 0) return undefined
    const lineBox: OverlayBox = { x: 0, y: 0, w: 0, h: 0 }
    const place = (): void => {
      const b = box.current
      const l = line.current
      if (b === null || l === null) return
      const w = e.canvas.clientWidth
      const h = e.canvas.clientHeight
      const t = vizIndex.target
      // where the point is drawn (the explosion moves the anatomy's parts)
      const at = shownAt(hover, t[hover * 4] ?? 0, t[hover * 4 + 1] ?? 0, t[hover * 4 + 2] ?? 0)
      const p = toScreen(at[0], at[1], at[2], w, h)
      const r = formRect(w, h)
      if (p === null || r === null) {
        b.style.opacity = '0'
        return
      }
      const cx = (r.x0 + r.x1) / 2
      const cy = (r.y0 + r.y1) / 2
      let dx = p[0] - cx
      let dy = p[1] - cy
      const len = Math.hypot(dx, dy)
      if (len < 1) {
        dx = 1
        dy = -1
      }
      // where the ray leaves the form rectangle, then 24 px further out
      const tx = dx > 0 ? (r.x1 - p[0]) / dx : dx < 0 ? (r.x0 - p[0]) / dx : Infinity
      const ty = dy > 0 ? (r.y1 - p[1]) / dy : dy < 0 ? (r.y0 - p[1]) / dy : Infinity
      const tt = Math.max(0, Math.min(tx, ty))
      const n = Math.hypot(dx, dy) || 1
      let ax = p[0] + dx * tt + (dx / n) * 24
      let ay = p[1] + dy * tt + (dy / n) * 24
      const bw = b.offsetWidth
      const bh = b.offsetHeight
      let left = dx >= 0 ? ax : ax - bw
      let top = dy >= 0 ? ay : ay - bh
      left = Math.min(Math.max(8, left), w - bw - 8)
      top = Math.min(Math.max(8, top), h - bh - 8)
      // never under the lens: a box that would slip under it goes to the other side of the point
      // (critic p5 item 14: the hover box of Columns stood behind the lens)
      const flipped = clearOfPanel(left, bw, p[0], leftPanelEdge(e.canvas), w)
      const right = flipped !== left && flipped > p[0]
      left = flipped
      // the corner of the box nearest the point
      ax = dx >= 0 || right ? left : left + bw
      ay = dy >= 0 ? top : top + bh
      b.style.transform = `translate3d(${String(Math.round(left))}px, ${String(Math.round(top))}px, 0)`
      b.style.opacity = '1'
      // the line grows from the point in 140 ms; its SVG sits in a box around the whole line (spec 20
      // §3.3, overlayBox.ts: a full-canvas SVG redrawn every frame held up to four canvas-sized stores)
      const k = Math.min(1, (performance.now() - since.current) / 140)
      const svg = l.ownerSVGElement
      if (
        svg !== null &&
        fitBox(
          lineBox,
          Math.min(p[0], ax) - 2,
          Math.min(p[1], ay) - 2,
          Math.max(p[0], ax) + 2,
          Math.max(p[1], ay) + 2,
          w,
          h,
        )
      )
        placeBox(svg, lineBox)
      l.setAttribute('x1', String(p[0] - lineBox.x))
      l.setAttribute('y1', String(p[1] - lineBox.y))
      l.setAttribute('x2', String(p[0] + (ax - p[0]) * k - lineBox.x))
      l.setAttribute('y2', String(p[1] + (ay - p[1]) * k - lineBox.y))
    }
    e.frameListeners.add(place)
    return () => {
      e.frameListeners.delete(place)
    }
  }, [hover, item])

  if (hover < 0 || item === null) return null
  const isRecord = item.layer === 0
  const seal = item.verified === true ? 'verified' : 'unverified'
  // in the anatomy the region or nerve under the cursor heads the box (16 §2.5)
  const card = cardFor(hover)
  return (
    <>
      <svg className={s.pathLayer} style={{ width: 0, height: 0 }} aria-hidden="true">
        <line ref={line} className={s.pathLine} />
      </svg>
      <div ref={box} className={s.tooltip} role="tooltip">
        {card !== null ? <RegionLines c={card} /> : null}
        <div className={s.tipText} dir="auto">
          {plain(item.text) || (isRecord ? '(no text)' : 'Untitled conversation')}
        </div>
        <div className={s.tipMeta}>
          <span>
            {day(item.at)}
            {isRecord ? ` · ${sourceLabel(item.source ?? '')}` : ` · ${String(item.count ?? 0)} entries`}
          </span>
          {isRecord ? (
            <span className={s.tipMarks}>
              <AuthorMark author={(item.author ?? 'machine') as 'human' | 'machine' | 'quoted'} />
              <Seal state={seal} size={8} title={seal === 'verified' ? 'Verified' : 'Unverified date'} />
            </span>
          ) : null}
        </div>
      </div>
    </>
  )
}
