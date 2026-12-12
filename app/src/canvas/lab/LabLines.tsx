// Threads, branches, rays and lines of the phase-8 views over the particles (D-065), plus their marks
// (dials, boxed labels, counters), the Scoreboard's editorial headline and the Spectrum's legend and
// event log. The curves live in world space and are projected whenever the camera moves, so they turn
// with the view (spec 16). Thousands of threads are drawn into one 2D canvas — no second graphics
// context (spec 20 §3.3) — that covers only the drawing's box (overlayBox.ts) and is redrawn only while
// the view arrives or the camera moves. Motion Calm halves the arrival, Off shows the end state at once
// (13 test 20: no growth, no thinning).
import { useEffect, useRef, type ReactElement } from 'react'
import { useNav } from '../../lib/nav'
import { day } from '../../lib/format'
import { project } from '../engine/math'
import { fitBox, placeBox, type OverlayBox } from '../overlayBox'
import { vizIndex } from '../vizIndex'
import { useViz } from '../vizStore'
import { counterText, cutShown, curveStyle, inkOf, markStyle, viewTime } from './draw'
import { CLS, EVENT_LABELS, EVENT_TYPES, isLab, LAB_LABELS, type LabMark, type LabOverlay } from './names'
import { loadLog, useLab } from './store'
import s from './lab.module.css'

const PAD = 24
/** alpha of a cut thread after it left */
const GHOST = 0.018

function Dial({ m }: { m: LabMark }): ReactElement {
  const v = Math.max(0, Math.min(1, m.value ?? 0))
  const R = 46
  const ticks = Array.from({ length: 48 }, (_, k) => {
    const a = (k / 48) * Math.PI * 2
    const r0 = k % 4 === 0 ? R - 7 : R - 4
    return `M${(50 + r0 * Math.cos(a)).toFixed(1)} ${(50 + r0 * Math.sin(a)).toFixed(1)}L${(50 + R * Math.cos(a)).toFixed(1)} ${(50 + R * Math.sin(a)).toFixed(1)}`
  }).join('')
  const a1 = -Math.PI / 2 + v * Math.PI * 2
  const r = 36
  const large = v > 0.5 ? 1 : 0
  const arc =
    v >= 0.999
      ? `M50 ${String(50 - r)}A${String(r)} ${String(r)} 0 1 1 49.99 ${String(50 - r)}`
      : `M50 ${String(50 - r)}A${String(r)} ${String(r)} 0 ${String(large)} 1 ${(50 + r * Math.cos(a1)).toFixed(2)} ${(50 + r * Math.sin(a1)).toFixed(2)}`
  return (
    <div className={s.dial}>
      <svg viewBox="0 0 100 100" aria-hidden="true">
        <circle cx={50} cy={50} r={R} className={s.ring} />
        <circle cx={50} cy={50} r={30} className={s.ringSoft} />
        <circle cx={50} cy={50} r={22} className={s.ringSoft} />
        <path d={ticks} className={s.ticks} />
        {v > 0 ? <path d={arc} className={s.arc} /> : null}
      </svg>
      <div className={s.dialName}>{m.text}</div>
      {m.sub === undefined ? null : <div className={s.dialSub}>{m.sub}</div>}
    </div>
  )
}

function Shot({ m }: { m: LabMark }): ReactElement {
  const v = Math.max(0, Math.min(1, m.value ?? 0))
  const a = Math.PI + v * Math.PI
  return (
    <div className={s.shot} data-hot={m.hot === true}>
      <svg viewBox="0 0 40 22" aria-hidden="true">
        <path d="M2 20A18 18 0 0 1 38 20" className={s.ringSoft} />
        <path
          d={`M2 20A18 18 0 0 1 ${(20 + 18 * Math.cos(a)).toFixed(2)} ${(20 + 18 * Math.sin(a)).toFixed(2)}`}
          className={s.arc}
        />
      </svg>
      <div className={s.shotText}>
        {m.text} · {m.sub}
      </div>
    </div>
  )
}

function Mark({ m }: { m: LabMark }): ReactElement {
  if (m.kind === 'dial') return <Dial m={m} />
  if (m.kind === 'shot') return <Shot m={m} />
  return (
    <div className={s.mark} data-kind={m.kind} data-hot={m.hot === true} style={markStyle(m)}>
      <span>{m.text}</span>
      {m.sub === undefined ? null : <span className={s.markSub}>{m.sub}</span>}
    </div>
  )
}

/** Push overlapping marks apart on screen, in their order: each mark that hits one already placed
 *  moves down below it (at most four steps), else it is hidden. */
function settleMarks(nodes: HTMLElement[]): void {
  const placed: DOMRect[] = []
  const hits = (a: DOMRect, b: DOMRect): boolean =>
    a.left < b.right - 1 && b.left < a.right - 1 && a.top < b.bottom - 1 && b.top < a.bottom - 1
  for (const node of nodes) {
    if (node.style.visibility === 'hidden') continue
    const x = Number(node.dataset['x'] ?? 0)
    const y = Number(node.dataset['y'] ?? 0)
    let dy = 0
    let r = (node.firstElementChild ?? node).getBoundingClientRect()
    if (r.width === 0) continue
    let ok = false
    for (let step = 0; step < 5; step++) {
      const hit = placed.find((p) => hits(p, r))
      if (hit === undefined) {
        ok = true
        break
      }
      dy += hit.bottom - r.top + 2
      node.style.transform = `translate(${x.toFixed(1)}px, ${(y + dy).toFixed(1)}px)`
      r = (node.firstElementChild ?? node).getBoundingClientRect()
    }
    if (ok) placed.push(r)
    else node.style.visibility = 'hidden'
  }
}

export function LabLines(): ReactElement | null {
  const cv = useRef<HTMLCanvasElement>(null)
  const marksEl = useRef<HTMLDivElement>(null)
  const counterEl = useRef<HTMLDivElement>(null)
  const overlay = useLab((st) => st.overlay)
  const overlayForm = useLab((st) => st.overlayForm)
  const multiples = useLab((st) => st.multiples)
  const log = useLab((st) => st.log)
  const form = useViz((st) => st.form)
  const show = overlay !== null && overlayForm === form && isLab(form)
  const vis = useRef(0)
  const logEl = useRef<HTMLElement>(null)

  useEffect(() => {
    const e = vizIndex.engine
    const el = cv.current
    const mk = marksEl.current
    if (e === null || el === null || mk === null || overlay === null || !show) return undefined
    const ctx = el.getContext('2d')
    if (ctx === null) return undefined
    const box: OverlayBox = { x: 0, y: 0, w: 0, h: 0 }
    const markNodes = Array.from(mk.children) as HTMLElement[]
    let lastT = e.simTime
    let lastKey = ''
    let lastLog = -1
    const n = overlay.cls.length
    const scr = new Float32Array(n * 6)
    const ok = new Uint8Array(n)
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
      mk.style.opacity = alpha.toFixed(3)
      if (alpha < 0.001) return
      const t = viewTime(e.simTime, useLab.getState().since, st.motion)
      const animating = t < overlay.seconds + 0.4
      // the counter (Candidates, 13 test 14): the cut share counts up while the cut threads leave
      if (counterEl.current !== null && overlay.counter !== undefined) {
        const c = overlay.counter
        counterEl.current.textContent = counterText(c.examined, cutShown(c.cutPct, t, overlay))
      }
      // the event log (Spectrum) runs in as the fan arrives: the last twelve lines that have happened
      const lg = logEl.current
      if (lg !== null) {
        const nodes = Array.from(lg.querySelectorAll<HTMLElement>('[data-k]'))
        // the whole log runs through in about six seconds, at least four lines a second
        const lines = Math.min(nodes.length, Math.floor(t * Math.max(4, nodes.length / 6)))
        const sig = lines * 10_000 + nodes.length
        if (sig !== lastLog) {
          lastLog = sig
          nodes.forEach((node) => {
            const k = Number(node.dataset['k'])
            node.hidden = k >= Math.max(1, lines) || k < lines - 12
          })
        }
      }
      const w = e.canvas.clientWidth
      const h = e.canvas.clientHeight
      const m = e.camera.viewProj
      const key = `${String(w)}x${String(h)}:${Array.from(m, (v) => v.toFixed(5)).join(',')}`
      if (key === lastKey && !animating) return
      const moved = key !== lastKey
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
      if (moved) {
        const c = overlay.curves
        for (let k = 0; k < n; k++) {
          const a = screen(c[k * 9] ?? 0, c[k * 9 + 1] ?? 0, c[k * 9 + 2] ?? 0)
          const q = screen(c[k * 9 + 3] ?? 0, c[k * 9 + 4] ?? 0, c[k * 9 + 5] ?? 0)
          const b = screen(c[k * 9 + 6] ?? 0, c[k * 9 + 7] ?? 0, c[k * 9 + 8] ?? 0)
          if (a === null || q === null || b === null) {
            ok[k] = 0
            continue
          }
          ok[k] = 1
          scr.set([a[0], a[1], q[0], q[1], b[0], b[1]], k * 6)
          for (const p of [a, b, q]) {
            x0 = Math.min(x0, p[0])
            y0 = Math.min(y0, p[1])
            x1 = Math.max(x1, p[0])
            y1 = Math.max(y1, p[1])
          }
        }
        for (let k = 0; k * 5 < overlay.dots.length; k++) {
          const p = screen(
            overlay.dots[k * 5] ?? 0,
            overlay.dots[k * 5 + 1] ?? 0,
            overlay.dots[k * 5 + 2] ?? 0,
          )
          if (p === null) continue
          x0 = Math.min(x0, p[0] - 4)
          y0 = Math.min(y0, p[1] - 4)
          x1 = Math.max(x1, p[0] + 4)
          y1 = Math.max(y1, p[1] + 4)
        }
        if (Number.isFinite(x0) && fitBox(box, x0 - PAD, y0 - PAD, x1 + PAD, y1 + PAD, w, h)) {
          placeBox(el, box)
          const dpr = Math.min(2, window.devicePixelRatio || 1)
          el.width = Math.round(box.w * dpr)
          el.height = Math.round(box.h * dpr)
          el.style.width = `${String(box.w)}px`
          el.style.height = `${String(box.h)}px`
        }
        // marks follow their points
        overlay.marks.forEach((mm, k) => {
          const node = markNodes[k]
          if (node === undefined) return
          const p = screen(mm.x, mm.y, mm.z)
          if (p === null) {
            node.style.visibility = 'hidden'
            return
          }
          node.style.visibility = ''
          node.style.transform = `translate(${p[0].toFixed(1)}px, ${p[1].toFixed(1)}px)`
          node.dataset['x'] = p[0].toFixed(1)
          node.dataset['y'] = p[1].toFixed(1)
        })
        // when the view turns, points close in on each other: a mark never prints over an earlier
        // one — it steps down below it, or stays out when it cannot (critic 8A V2)
        settleMarks(markNodes)
      }
      const dpr = el.width / Math.max(1, box.w)
      ctx.setTransform(dpr, 0, 0, dpr, -box.x * dpr, -box.y * dpr)
      ctx.clearRect(box.x, box.y, box.w, box.h)
      const css = getComputedStyle(el)
      // the cut threads stay as a faint ghost of the ellipse once they have left (13 §2.3)
      if (overlay.counter !== undefined) {
        const ghost = curveStyle(CLS.cut, css)
        ctx.beginPath()
        for (let k = 0; k < n; k++) {
          if (overlay.cls[k] !== CLS.cut || ok[k] === 0 || t < (overlay.at[k] ?? 0)) continue
          const o = k * 6
          ctx.moveTo(scr[o] ?? 0, scr[o + 1] ?? 0)
          ctx.quadraticCurveTo(scr[o + 2] ?? 0, scr[o + 3] ?? 0, scr[o + 4] ?? 0, scr[o + 5] ?? 0)
        }
        ctx.strokeStyle = ghost.color
        ctx.globalAlpha = GHOST
        ctx.lineWidth = ghost.width
        ctx.setLineDash([])
        ctx.shadowBlur = 0
        ctx.stroke()
      }
      // one path per curve class: thousands of threads in a handful of strokes
      for (const cls of [
        CLS.ring,
        CLS.axis,
        CLS.dashed,
        CLS.cut,
        CLS.feed,
        CLS.branch,
        CLS.kept,
        CLS.model,
        CLS.hot,
      ]) {
        const style = curveStyle(cls, css)
        ctx.beginPath()
        let any = false
        for (let k = 0; k < n; k++) {
          if (overlay.cls[k] !== cls || ok[k] === 0) continue
          const at = overlay.at[k] ?? 0
          let f = 1
          if (cls === CLS.cut) {
            // a cut thread leaves: drawn in the bright pass until its time, then only as a ghost
            if (t >= at) continue
          } else if (at > 0) {
            // grows from its start over 0.3 s (the tree from the root up, 13 §3)
            f = Math.max(0, Math.min(1, (t - at) / 0.3))
            if (f <= 0) continue
          }
          const o = k * 6
          const ax = scr[o] ?? 0
          const ay = scr[o + 1] ?? 0
          const qx = scr[o + 2] ?? 0
          const qy = scr[o + 3] ?? 0
          const bx = scr[o + 4] ?? 0
          const by = scr[o + 5] ?? 0
          ctx.moveTo(ax, ay)
          if (f >= 1) ctx.quadraticCurveTo(qx, qy, bx, by)
          else {
            // de Casteljau: the first part of the curve, up to f
            const cx = ax + (qx - ax) * f
            const cy = ay + (qy - ay) * f
            const ex = (1 - f) * (1 - f) * ax + 2 * (1 - f) * f * qx + f * f * bx
            const ey = (1 - f) * (1 - f) * ay + 2 * (1 - f) * f * qy + f * f * by
            ctx.quadraticCurveTo(cx, cy, ex, ey)
          }
          any = true
        }
        if (!any) continue
        ctx.strokeStyle = style.color
        ctx.globalAlpha = style.alpha
        ctx.lineWidth = style.width
        ctx.setLineDash(style.dash)
        ctx.shadowBlur = style.glow
        ctx.shadowColor = style.color
        ctx.stroke()
      }
      ctx.shadowBlur = 0
      ctx.setLineDash([])
      ctx.globalAlpha = 0.9
      const ink = inkOf(css)
      for (let k = 0; k * 5 < overlay.dots.length; k++) {
        const p = screen(overlay.dots[k * 5] ?? 0, overlay.dots[k * 5 + 1] ?? 0, overlay.dots[k * 5 + 2] ?? 0)
        if (p === null) continue
        const r = overlay.dots[k * 5 + 3] ?? 2
        ctx.beginPath()
        ctx.arc(p[0], p[1], r, 0, Math.PI * 2)
        if ((overlay.dots[k * 5 + 4] ?? 0) === 1) {
          ctx.fillStyle = ink
          ctx.fill()
        } else {
          ctx.strokeStyle = ink
          ctx.lineWidth = 1
          ctx.stroke()
        }
      }
    }
    update()
    e.frameListeners.add(update)
    return () => {
      e.frameListeners.delete(update)
    }
  }, [overlay, show, form])

  if (!show) return null
  const o: LabOverlay = overlay
  return (
    <>
      <canvas ref={cv} className={s.threads} aria-hidden="true" />
      <div ref={marksEl} className={s.marks} aria-hidden="true">
        {o.marks.map((m, k) => (
          <div key={k} className={s.at} data-align={m.align ?? 'right'}>
            <Mark m={m} />
          </div>
        ))}
      </div>
      <header className={s.head} data-form={form}>
        <div className="label">Lab / {LAB_LABELS[form]}</div>
        {form === 'scoreboard' ? <h1 className={s.editorial}>Hard questions, solved and checked.</h1> : null}
        {form === 'scoreboard' && o.demo === true ? (
          <p className={s.demo} role="note">
            Demo data: invented council rows on a development record, not your record.
          </p>
        ) : null}
        <button
          type="button"
          className={s.back}
          onClick={() => {
            useNav.getState().setPage('lab')
          }}
        >
          Lab
        </button>
      </header>
      {o.counter === undefined ? null : (
        <div ref={counterEl} className={s.counter} role="status" aria-live="off">
          {counterText(o.counter.examined, o.counter.cutPct)}
        </div>
      )}
      {form === 'spectrum' ? (
        <>
          <aside className={s.legend} aria-label="Legend">
            <div className="label">Time in the session</div>
            <div className={s.swatches}>
              {[0, 1, 2, 3, 4, 5].map((k) => (
                <span key={k} style={{ background: `var(--data-${String(k)})` }} />
              ))}
            </div>
            <div className={s.legendEnds}>
              <span>start</span>
              <span>end</span>
            </div>
            <div className="label">Angle = kind of event</div>
            <ol className={s.kinds}>
              {[...EVENT_TYPES].reverse().map((t) => (
                <li key={t}>{EVENT_LABELS[t]}</li>
              ))}
            </ol>
            <button
              type="button"
              className={s.toggle}
              onClick={() => {
                useLab.getState().setMultiples(!multiples)
                useViz.getState().request?.('spectrum')
              }}
            >
              {multiples ? 'One session' : 'All sessions side by side'}
            </button>
          </aside>
          {!multiples && log !== null ? (
            <section ref={logEl} className={s.log} aria-label="Event log">
              {log[0] === undefined ? null : <div className={s.logDay}>{day(log[0].at)}</div>}
              {log.map((l, k) => (
                <div key={l.num} className={s.logLine} data-k={k} hidden>
                  <span className={s.logTime}>{new Date(l.at).toLocaleTimeString('en-GB')}</span>
                  <span className={s.logKind}>{(EVENT_TYPES[l.kind] ?? 'other').toUpperCase()}</span>
                  <span className={s.logName}>{l.name ?? ''}</span>
                  <span className={s.logText}>{l.text}</span>
                </div>
              ))}
              {log.length === 0 ? <div className={s.logLine}>No events.</div> : null}
            </section>
          ) : null}
        </>
      ) : null}
    </>
  )
}

/** Reload the Spectrum's log for the session shown big (after a focus change). */
export function refreshLog(id: string | null): void {
  void loadLog(id)
}
