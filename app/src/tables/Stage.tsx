// The table drawn as a plane in space (08 §5.15 "the table itself is drawn in the canvas"; spec 16 §1):
// front view first; drag, arrows, wheel and `⌥1`–`⌥6` turn, tilt and zoom it; `0` or a double-click
// springs back. A new form, a swap of the axes, new numbers or the scale MORPH: every cell is one mark
// that springs from where it stood to its new place over 1.2 s with a left-to-right stagger (Full),
// without overshoot in 0.72 s (Calm), or stands at once (Off); axes and labels cross-fade (scene.ts). The
// camera's swing follows the same motion mode. Time comes from the UI clock, so film mode (`#film`)
// records it frame by frame through `window.__cortexTables.step`.
import { useCallback, useEffect, useRef, useState, type ReactElement } from 'react'
import { useViz } from '../canvas/vizStore'
import { stepUi, uiClock } from '../lib/uiClock'
import { drawCanvas, readPalette } from './draw'
import { angleWords, type Form, type Table } from './model'
import { drag, goTo, nudge, orbit, release, reset, step, zoomAt, type Motion } from './orbit'
import { onScreen } from './picture'
import {
  buildParts,
  compose,
  morphAt,
  planMorph,
  project,
  sidesFor,
  type Cam,
  type Mark,
  type MorphPlan,
  type Parts,
  type Scene,
} from './scene'
import { useTables } from './store'
import s from './tables.module.css'

declare global {
  interface Window {
    /** Film and test hooks of the table builder (09 §12). */
    __cortexTables?: {
      step: (dt: number) => void
      orbit: (yaw: number, pitch: number) => void
      swing: (vyaw: number, vpitch: number) => void
      front: () => void
      busy: () => boolean
      cam: () => Cam
      /** the builder's store (film scripts set forms and axes through it) */
      store: typeof useTables
    }
  }
}

const TOP = 64 // room for the question and the answer above the plane (--s-16)
const MORPH_MS = 1200 // --t-morph
const CALM_MS = 720 // Calm: durations × 0.6 (08 §2.1)

/** Fixed views of `⌥1`–`⌥6` (spec 16 §1.2): front, back, left, right, top, bottom. */
const VIEWS: Record<string, [number, number]> = {
  Digit1: [0, 0],
  Digit2: [180, 0],
  Digit3: [-90, 0],
  Digit4: [90, 0],
  Digit5: [0, 89],
  Digit6: [0, -89],
}

export function Stage(): ReactElement {
  const table = useTables((st) => st.table)
  const form = useTables((st) => st.form)
  const scale = useTables((st) => st.scale)
  const smoothing = useTables((st) => st.smoothing)
  const loading = useTables((st) => st.loading)
  const error = useTables((st) => st.error)
  const motion = useViz((st) => st.motion)

  const wrap = useRef<HTMLDivElement>(null)
  const canvas = useRef<HTMLCanvasElement>(null)
  const o = useRef(orbit())
  const size = useRef({ w: 0, h: 0 })
  const morphT0 = useRef(uiClock.now())
  const last = useRef(uiClock.now())
  const raf = useRef(0)
  /** The target picture of the current inputs (rebuilt when they change). */
  const cache = useRef<{ key: string; parts: Parts; scene: Scene } | null>(null)
  /** The morph under way and the marks as they last stood on screen (where the next morph starts). */
  const plan = useRef<MorphPlan | null>(null)
  const shown = useRef<{ marks: Mark[]; decor: Scene | null }>({ marks: [], decor: null })
  /** A morph was asked for (form, table or scale changed): the next new target plays it. */
  const wantMorph = useRef(true)
  const inputs = useRef<{
    table: Table | null
    form: Form
    scale: 'linear' | 'log'
    smoothing: number
    motion: Motion
  }>({
    table,
    form,
    scale,
    smoothing,
    motion,
  })
  const [angle, setAngle] = useState('Front view')
  const [dragging, setDragging] = useState(false)

  /** Advance the camera by the UI clock and draw one frame. True while something still moves. */
  const frame = useCallback((): boolean => {
    const now = uiClock.now()
    const dt = Math.min(0.1, Math.max(0, (now - last.current) / 1000))
    last.current = now
    const { table: t, form: f, scale: sc, smoothing: sm, motion: m } = inputs.current
    const moving = step(o.current, dt, m)
    const el = canvas.current
    const { w, h } = size.current
    if (el === null || w <= 0 || h <= 0) return moving
    const ctx = el.getContext('2d')
    if (ctx === null) return moving
    const dpr = window.devicePixelRatio || 1
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0)
    if (t === null) {
      ctx.clearRect(0, 0, w, h)
      onScreen.current = null
      return moving
    }
    const waveScale = f === 'waves' ? sc : 'linear'
    const key = `${String(w)}x${String(h)}|${f}|${waveScale}|${String(sm)}`
    let target = cache.current?.key === key ? cache.current : null
    if (target === null) {
      const parts = buildParts({ table: t, form: f, scale: waveScale, smoothing: sm, w, h, grow: 1, fade: 1 })
      target = { key, parts, scene: compose(parts, sidesFor(parts.marks.length)) }
      cache.current = target
      if (wantMorph.current && m !== 'off') {
        plan.current = planMorph(shown.current.marks, shown.current.decor, parts)
        morphT0.current = now
      } else {
        // a new size or smoothing: the picture follows at once (a drag of the slider is not a morph)
        plan.current = null
        shown.current = { marks: parts.marks, decor: parts.decor }
      }
      wantMorph.current = false
    }
    let scene = target.scene
    let morphing = false
    const pl = plan.current
    if (pl !== null) {
      const u = Math.min(1, Math.max(0, (now - morphT0.current) / (m === 'calm' ? CALM_MS : MORPH_MS)))
      const at = morphAt(pl, u, m === 'calm')
      scene = at.scene
      shown.current = { marks: at.marks, decor: target.parts.decor }
      if (u >= 1) plan.current = null
      else morphing = true
    } else shown.current = { marks: target.parts.marks, decor: target.parts.decor }
    drawCanvas(ctx, project(scene, o.current.cam, w, h), readPalette(), { background: false })
    onScreen.current = { table: t, form: f, scale: waveScale, smoothing: sm, cam: { ...o.current.cam }, w, h }
    return moving || morphing
  }, [])

  const settle = useCallback((): void => {
    const c = o.current.cam
    setAngle(angleWords(c.yaw, c.pitch))
  }, [])

  /** Run frames until nothing moves (in film mode the recorder steps instead). */
  const kick = useCallback((): void => {
    if (uiClock.film || raf.current !== 0) {
      if (uiClock.film) frame()
      return
    }
    last.current = uiClock.now()
    const loop = (): void => {
      if (frame()) raf.current = window.requestAnimationFrame(loop)
      else {
        raf.current = 0
        settle()
      }
    }
    raf.current = window.requestAnimationFrame(loop)
  }, [frame, settle])

  // new inputs: draw again; a new table, form or scale plays the morph from what stands (a swap of the
  // axes arrives as a new table whose cells keep their keys: each moves to its mirrored place)
  useEffect(() => {
    const was = inputs.current
    if (was.table !== table || was.form !== form || was.scale !== scale) wantMorph.current = true
    inputs.current = { table, form, scale, smoothing, motion }
    cache.current = null
    kick()
  }, [table, form, scale, smoothing, motion, kick])

  // the canvas follows the size of the stage
  useEffect(() => {
    const el = wrap.current
    const cv = canvas.current
    if (el === null || cv === null) return undefined
    const fit = (): void => {
      const w = el.clientWidth
      const h = Math.max(0, el.clientHeight - TOP)
      const dpr = window.devicePixelRatio || 1
      size.current = { w, h }
      cv.width = Math.round(w * dpr)
      cv.height = Math.round(h * dpr)
      cv.style.width = `${String(w)}px`
      cv.style.height = `${String(h)}px`
      cache.current = null
      kick()
    }
    fit()
    const ro = new ResizeObserver(fit)
    ro.observe(el)
    return () => {
      ro.disconnect()
    }
  }, [kick])

  // stop the loop when the page goes
  useEffect(
    () => () => {
      if (raf.current !== 0) window.cancelAnimationFrame(raf.current)
      raf.current = 0
      onScreen.current = null
    },
    [],
  )

  // keys of spec 16 §1.2 while Numbers is open (not while typing in the panel)
  useEffect(() => {
    const onKey = (e: KeyboardEvent): void => {
      const t = e.target
      if (t instanceof HTMLInputElement || t instanceof HTMLSelectElement || t instanceof HTMLTextAreaElement)
        return
      if (e.metaKey || e.ctrlKey) return
      const m = inputs.current.motion
      const step15 = e.shiftKey ? 90 : 15
      if (e.altKey && VIEWS[e.code] !== undefined) {
        const [y, p] = VIEWS[e.code] ?? [0, 0]
        goTo(o.current, { ...o.current.cam, yaw: y, pitch: p }, m)
      } else if (e.key === '0' && !e.altKey) reset(o.current, m)
      else if (e.key === 'ArrowLeft') nudge(o.current, -step15, 0, m)
      else if (e.key === 'ArrowRight') nudge(o.current, step15, 0, m)
      else if (e.key === 'ArrowUp') nudge(o.current, 0, -step15, m)
      else if (e.key === 'ArrowDown') nudge(o.current, 0, step15, m)
      else return
      e.preventDefault()
      kick()
    }
    window.addEventListener('keydown', onKey)
    return () => {
      window.removeEventListener('keydown', onKey)
    }
  }, [kick])

  // zoom on the point under the cursor (a wheel listener that may prevent the page from scrolling)
  useEffect(() => {
    const el = wrap.current
    if (el === null) return undefined
    const onWheel = (e: WheelEvent): void => {
      e.preventDefault()
      // a two-finger swipe on a trackpad orbits (16 §1.2): pixel deltas, sideways or fractional, no
      // ctrl; pinch (ctrl) and the mouse wheel zoom (spec 16 test 1 by trackpad)
      const trackpad = e.deltaMode === 0 && (e.deltaX !== 0 || !Number.isInteger(e.deltaY))
      if (!e.ctrlKey && trackpad) {
        drag(o.current, -e.deltaX, -e.deltaY, 0, false)
        o.current.dragging = false
        kick()
        return
      }
      const r = el.getBoundingClientRect()
      const px = e.clientX - r.left - size.current.w / 2
      const py = e.clientY - r.top - TOP - size.current.h / 2
      zoomAt(o.current, Math.exp(-e.deltaY * 0.0015), px, py)
      kick()
    }
    el.addEventListener('wheel', onWheel, { passive: false })
    return () => {
      el.removeEventListener('wheel', onWheel)
    }
  }, [kick])

  // film and test hooks
  useEffect(() => {
    window.__cortexTables = {
      step: (dt) => {
        stepUi(dt)
        frame()
      },
      orbit: (yaw, pitch) => {
        goTo(o.current, { ...o.current.cam, yaw, pitch }, inputs.current.motion)
        kick()
      },
      swing: (vyaw, vpitch) => {
        // a hand that let go with this speed (degrees per second)
        o.current.goal = null
        o.current.vYaw = vyaw
        o.current.vPitch = vpitch
        o.current.dragging = true
        release(o.current, inputs.current.motion)
        kick()
      },
      front: () => {
        reset(o.current, inputs.current.motion)
        kick()
      },
      busy: () => useTables.getState().loading,
      cam: () => ({ ...o.current.cam }),
      store: useTables,
    }
    return () => {
      delete window.__cortexTables
    }
  }, [frame, kick])

  // drag to turn (⇧: move), double-click for the front view; listeners on the element like the canvas'
  const ptr = useRef<{ x: number; y: number; t: number } | null>(null)
  useEffect(() => {
    const el = wrap.current
    if (el === null) return undefined
    const down = (e: PointerEvent): void => {
      if (e.button !== 0 || (e.target instanceof Element && e.target.closest('button') !== null)) return
      el.setPointerCapture(e.pointerId)
      ptr.current = { x: e.clientX, y: e.clientY, t: uiClock.now() }
      setDragging(true)
    }
    const move = (e: PointerEvent): void => {
      const p = ptr.current
      if (p === null) return
      const now = uiClock.now()
      drag(o.current, e.clientX - p.x, e.clientY - p.y, (now - p.t) / 1000, e.shiftKey)
      ptr.current = { x: e.clientX, y: e.clientY, t: now }
      kick()
    }
    const up = (): void => {
      if (ptr.current === null) return
      ptr.current = null
      setDragging(false)
      release(o.current, inputs.current.motion)
      kick()
    }
    const dbl = (): void => {
      reset(o.current, inputs.current.motion)
      kick()
    }
    el.addEventListener('pointerdown', down)
    el.addEventListener('pointermove', move)
    el.addEventListener('pointerup', up)
    el.addEventListener('pointercancel', up)
    el.addEventListener('dblclick', dbl)
    return () => {
      el.removeEventListener('pointerdown', down)
      el.removeEventListener('pointermove', move)
      el.removeEventListener('pointerup', up)
      el.removeEventListener('pointercancel', up)
      el.removeEventListener('dblclick', dbl)
    }
  }, [kick])

  const t = table
  const empty = t !== null && t.total === 0
  return (
    <div
      ref={wrap}
      className={s.stage}
      data-dragging={dragging ? '' : undefined}
      role="img"
      aria-roledescription="table in space"
      aria-label={t === null ? 'The table is being counted.' : `${t.question} ${t.answer} ${angle}.`}
    >
      <div className={s.qa}>
        <div className={s.question}>{t?.question ?? 'How many entries?'}</div>
        <div className={s.answer} aria-live="polite">
          {error !== null ? error : t === null || loading ? 'Counting…' : t.answer}
        </div>
      </div>
      <canvas ref={canvas} className={s.canvas} aria-hidden="true" />
      {empty ? <div className={s.empty}>Choose what goes across and down.</div> : null}
      <div className={s.angle}>
        <span aria-live="polite">{angle}</span>
        {angle !== 'Front view' ? (
          <button
            onClick={() => {
              reset(o.current, inputs.current.motion)
              kick()
            }}
          >
            Front
          </button>
        ) : null}
      </div>
      {t !== null ? <NumbersTable t={t} /> : null}
    </div>
  )
}

/** The text alternative (08 §9 item 7): the numbers as a table for VoiceOver. */
function NumbersTable({ t }: { t: Table }): ReactElement {
  return (
    <table className={s.srOnly}>
      <caption>{t.answer}</caption>
      <thead>
        <tr>
          <th scope="col">{t.down.label}</th>
          {t.across.values.map((v) => (
            <th key={v.key} scope="col">
              {v.label}
            </th>
          ))}
        </tr>
      </thead>
      <tbody>
        {t.down.values.map((d, i) => (
          <tr key={d.key}>
            <th scope="row">{d.label}</th>
            {(t.cells[i] ?? []).map((n, j) => (
              <td key={t.across.values[j]?.key ?? j}>{n}</td>
            ))}
          </tr>
        ))}
      </tbody>
    </table>
  )
}
