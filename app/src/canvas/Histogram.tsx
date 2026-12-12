// Mini histogram (08 §4.5, 09 §9.21): activity over the whole time, 1 px bars per day bucket. Drag to
// set the time window (particles outside hide in the shader, ≤ 1 frame); × clears it; double-click
// plays a time-lapse (window end runs 1 month per second, space pauses).
import { useEffect, useMemo, useRef, useState, type ReactElement, type PointerEvent } from 'react'
import { day } from '../lib/format'
import { useViz } from './vizStore'
import { vizIndex, windowStats } from './vizIndex'
import { recordAxis } from './timeAxis'
import { addKeepOut } from './keepOut'
import s from './canvas.module.css'

const W = 240
const H = 40

export function Histogram(): ReactElement | null {
  const meta = useViz((st) => st.meta)
  const demoRange = useViz((st) => st.demoRange)
  const ref = useRef<HTMLCanvasElement>(null)
  const [range, setRange] = useState<[number, number] | null>(null) // in days
  const span = useRef<[number, number]>([0, 1])
  const drag = useRef<number | null>(null)
  const lapse = useRef<number>(0)
  // no canvas label under the histogram and its dates (round 4: a label half under its plate)
  useEffect(
    () =>
      addKeepOut(() => {
        const c = ref.current
        const e = vizIndex.engine
        if (c === null || e === null) return []
        const b = c.getBoundingClientRect()
        const o = e.canvas.getBoundingClientRect()
        return [{ x: b.left - o.left - 8, y: b.top - o.top - 8, w: b.width + 16, h: b.height + 30 }]
      }),
    [],
  )

  // 1-px bins over the whole record on a broken axis (gaps over 30 days become 8-px breaks)
  const data = useMemo(() => {
    if (meta === null) return null
    const axis = recordAxis(W)
    if (axis === null) return null
    const bins = new Float32Array(W)
    vizIndex.t.forEach((v, i) => {
      if (vizIndex.layers[i] !== 0) return
      const b = Math.min(W - 1, Math.max(0, Math.floor(axis.x(v))))
      bins[b] = (bins[b] ?? 0) + 1
    })
    return { lo: axis.lo, hi: axis.hi, bins, axis }
  }, [meta])

  useEffect(() => {
    const c = ref.current
    if (c === null || data === null) return
    span.current = [data.lo, data.hi]
    const max = Math.max(1, ...data.bins)
    const dpr = window.devicePixelRatio || 1
    c.width = W * dpr
    c.height = H * dpr
    const g = c.getContext('2d')
    if (g === null) return
    g.scale(dpr, dpr)
    g.clearRect(0, 0, W, H)
    g.fillStyle = getComputedStyle(c).color
    for (let x = 0; x < W; x++) {
      const v = data.bins[x] ?? 0
      if (v === 0) continue
      const bh = Math.max(1, Math.sqrt(v / max) * (H - 4))
      g.fillRect(x, H - bh, 1, bh)
    }
    // break marks: two short slanted strokes where a quiet stretch was shortened
    g.strokeStyle = g.fillStyle
    g.lineWidth = 1
    for (const bx of data.axis.breaks) {
      for (const o of [-1.5, 1.5]) {
        g.beginPath()
        g.moveTo(bx + o - 1.5, H - 1)
        g.lineTo(bx + o + 1.5, H - 7)
        g.stroke()
      }
    }
  }, [data])

  const toDay = (xCss: number): number => data?.axis.t(xCss) ?? 0
  const apply = (r: [number, number] | null): void => {
    setRange(r)
    const e = vizIndex.engine
    const lo = r === null ? -1e9 : Math.min(r[0], r[1])
    const hi = r === null ? 1e9 : Math.max(r[0], r[1])
    if (e !== null) e.timeWindow = [lo, hi]
    if (r === null) useViz.getState().setWindowCount(null)
    else {
      const st = windowStats(lo, hi)
      useViz.getState().setWindowCount(st.count, st.sources)
    }
  }
  const onDown = (ev: PointerEvent<HTMLCanvasElement>): void => {
    window.cancelAnimationFrame(lapse.current)
    const x = ev.nativeEvent.offsetX
    drag.current = toDay(x)
    ev.currentTarget.setPointerCapture(ev.pointerId)
  }
  const onMove = (ev: PointerEvent<HTMLCanvasElement>): void => {
    if (drag.current === null) return
    apply([drag.current, toDay(ev.nativeEvent.offsetX)])
  }
  const onUp = (): void => {
    drag.current = null
  }
  const timelapse = (): void => {
    const [lo, hi] = span.current
    let end = lo
    let last = performance.now()
    const step = (now: number): void => {
      end += ((now - last) / 1000) * 30 // one month per second
      last = now
      apply([lo, Math.min(end, hi)])
      if (end < hi) lapse.current = window.requestAnimationFrame(step)
    }
    lapse.current = window.requestAnimationFrame(step)
  }

  if (meta === null || data === null) return null
  const { lo, hi } = data
  const pos = (d: number): number => data.axis.x(d)
  // the brush shows the person's range, or the one a demo is playing
  const brush = range ?? demoRange
  return (
    <div className={s.histogram} data-boot-scramble="520">
      {range !== null ? (
        <div className={s.histRange}>
          <span>
            {day(meta.t0 + Math.min(...range) * 86_400_000)} –{' '}
            {day(meta.t0 + Math.max(...range) * 86_400_000)}
          </span>
          <button
            aria-label="Clear time range"
            onClick={() => {
              window.cancelAnimationFrame(lapse.current)
              apply(null)
            }}
          >
            ×
          </button>
        </div>
      ) : null}
      <canvas
        ref={ref}
        className={s.histCanvas}
        width={W}
        height={H}
        aria-label="Activity over time; drag to choose a time range, double-click for a time-lapse"
        onPointerDown={onDown}
        onPointerMove={onMove}
        onPointerUp={onUp}
        onDoubleClick={timelapse}
      />
      {/* time axis: first and last day of the record (08 §4.5) */}
      <div className={s.histAxis} aria-hidden="true">
        <span>{day(meta.t0 + lo * 86_400_000)}</span>
        <span>{day(meta.t0 + hi * 86_400_000)}</span>
      </div>
      {brush !== null ? (
        <i
          className={s.histBrush}
          style={{
            left: Math.min(pos(brush[0]), pos(brush[1])),
            width: Math.abs(pos(brush[1]) - pos(brush[0])),
          }}
        />
      ) : null}
    </div>
  )
}
