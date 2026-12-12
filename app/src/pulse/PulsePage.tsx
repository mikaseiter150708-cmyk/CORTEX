// Pulse (spec/12_pulse_dashboard.md) as a page of zone C (08 §4.6): a compact hero band (the four big
// counters and the last 24 hours as one living line), the 12-column grid of tiles with 1 px lines and
// no gaps, and the ticker. Every number counts up on first sight and flaps on a change (Full), fades
// (Calm, Off); tiles spring in, charts draw themselves, the ticker flows. Wall mode (⇧⌘P) springs the
// page out to the whole window, sets everything larger and keeps the screen awake while it lasts
// (12 §5). Every number comes from the service; hovering a tile tells its source and calculation, a
// click opens its view. Titles are plain English (D-062); Mono is for numbers only.
import { HeroScene } from './hero/HeroScene'
import { EnergyTiles } from '../alive/EnergyTiles'
import {
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
  type CSSProperties,
  type ReactElement,
  type ReactNode,
  type RefObject,
} from 'react'
import { useViz } from '../canvas/vizStore'
import { Seal } from '../design/icons'
import page from '../ledger/ledger.module.css'
import { subscribe } from '../lib/api'
import { useNav } from '../lib/nav'
import { Counter } from './Counter'
import { dateLabel as dayLabel } from '../directions/model'
import {
  donutPath,
  duration,
  grid,
  hoverText,
  num,
  nums,
  rows,
  sparkPath,
  spanOf,
  str,
  target,
  tickerParts,
  titleOf,
  type Tile,
} from './model'
import { usePulse } from './store'
import s from './pulse.module.css'

type Motion = 'full' | 'calm' | 'off'

declare global {
  interface Window {
    /** Pulse's store, for the demo film (scripts/pulse_demo.mjs). */
    __cortexPulse?: typeof usePulse
  }
}

/** Six steps of brightness of a dot (12 §5) and the series colours of a stacked bar. */
const LEVEL = [s.l0, s.l1, s.l2, s.l3, s.l4, s.l5]
const SERIES = [s.c0, s.c1, s.c2, s.c3, s.c4, s.c5]
/** Stagger of the tiles springing in (ms per tile). */
const STAGGER = 38

const STATIC =
  typeof window !== 'undefined' && new URLSearchParams(window.location.hash.slice(1)).has('static')

const vars = (v: Record<string, string | number>): CSSProperties => v

function Spark({ values, area = false }: { values: number[]; area?: boolean }): ReactElement {
  const w = 120
  const h = 28
  return (
    <svg
      className={`${s.spark} ${s.reveal}`}
      viewBox={`0 0 ${String(w)} ${String(h)}`}
      preserveAspectRatio="none"
      aria-hidden="true"
    >
      {area ? <path className={s.area} d={sparkPath(values, w, h, true)} /> : null}
      <path className={s.line} d={sparkPath(values, w, h)} vectorEffect="non-scaling-stroke" />
    </svg>
  )
}

function Bars({ values, mark }: { values: number[]; mark?: number }): ReactElement {
  const max = Math.max(1, ...values)
  const w = values.length * 3
  return (
    <svg className={s.bars} viewBox={`0 0 ${String(w)} 24`} preserveAspectRatio="none" aria-hidden="true">
      {values.map((v, i) => {
        const h = v === 0 ? 0.5 : Math.max(1, (v / max) * 24)
        return (
          <rect
            key={String(i)}
            x={i * 3}
            y={24 - h}
            width={2}
            height={h}
            className={`${i === mark ? s.barOn : v === 0 ? s.barZero : s.bar} ${s.grow}`}
            style={vars({ '--k': i / Math.max(1, values.length) })}
          />
        )
      })}
    </svg>
  )
}

/** A gauge (12 §2 "donut in %"): the track with quarter ticks reads as a scale, the arc sweeps to the
 *  value; never a spinner (critic round p5). */
function Donut({ share }: { share: number | null }): ReactElement {
  const ticks = [0, 0.25, 0.5, 0.75]
  return (
    <svg className={s.donut} viewBox="0 0 56 56" aria-hidden="true">
      <circle cx={28} cy={28} r={22} className={s.ring} />
      {ticks.map((t) => {
        const a = t * 2 * Math.PI
        return (
          <line
            key={String(t)}
            x1={28 + 25 * Math.sin(a)}
            y1={28 - 25 * Math.cos(a)}
            x2={28 + 28 * Math.sin(a)}
            y2={28 - 28 * Math.cos(a)}
            className={s.tick}
          />
        )
      })}
      {share !== null && share > 0 ? (
        <path d={donutPath(share, 22, 28)} className={`${s.arc} ${s.draw}`} pathLength={1} />
      ) : null}
      <text x={28} y={28} className={s.gaugeText} textAnchor="middle" dominantBaseline="central">
        {share === null ? '–' : `${String(Math.round(share * 100))}%`}
      </text>
    </svg>
  )
}

/** Dot matrix, hour × weekday (12 §5): square dots in six steps of brightness. The weekday letters and
 *  the dots share one grid, so every letter stands on its own row of dots at any tile width (critic p5:
 *  the letters ran past the grid). */
function DotMatrix({ levels }: { levels: number[][] }): ReactElement {
  const days = ['M', 'T', 'W', 'T', 'F', 'S', 'S']
  return (
    <div className={s.matrix} data-matrix="">
      {days.map((d, w) => (
        <div key={String(w)} className={s.matrixRow} data-row={String(w)}>
          <span className={s.matrixDay}>{d}</span>
          {Array.from({ length: 24 }, (_, h) => {
            const l = levels[w]?.[h] ?? 0
            return (
              <span key={String(h)} className={s.cell}>
                <span
                  className={`${s.dotCell} ${LEVEL[l] ?? s.l0} ${s.dotIn}`}
                  data-level={String(l)}
                  style={vars({ '--k': (h + w * 0.5) / 28 })}
                />
              </span>
            )
          })}
        </div>
      ))}
      <div className={s.matrixRow} aria-hidden="true">
        <span className={s.matrixDay} />
        <span className={s.matrixHours}>
          <span>00</span>
          <span>06</span>
          <span>12</span>
          <span>18</span>
          <span>24</span>
        </span>
      </div>
    </div>
  )
}

function List({ items }: { items: [string, string][] }): ReactElement {
  return (
    <ul className={s.list}>
      {items.map(([k, v], i) => (
        <li key={`${k}-${String(i)}`}>
          <span>{k}</span>
          <span className={s.num}>{v}</span>
        </li>
      ))}
    </ul>
  )
}

function HBars({ items }: { items: [string, number][] }): ReactElement {
  const max = Math.max(1, ...items.map((i) => i[1]))
  return (
    <ul className={s.hbars}>
      {items.map(([k, v], i) => (
        <li key={k}>
          <span className={s.hbarLabel}>{k}</span>
          <span className={s.hbarTrack}>
            <span
              className={s.widen}
              style={vars({ width: `${String((v / max) * 100)}%`, '--k': i / Math.max(1, items.length) })}
            />
          </span>
          <span className={s.num}>{String(v)}</span>
        </li>
      ))}
    </ul>
  )
}

/** What a tile draws under its number. */
function Body({ t, motion }: { t: Tile; motion: Motion }): ReactNode {
  const d = t.data
  switch (t.id) {
    case 'TOKENS_TODAY':
      return <Spark values={nums(d['hours'])} />
    case 'SPEND_MONTH': {
      const used = num(d['used'])
      const status = str(d['status'])
      return (
        <>
          {used !== null ? (
            <div
              className={s.limit}
              role="meter"
              aria-valuemin={0}
              aria-valuemax={100}
              aria-valuenow={Math.round(used * 100)}
              aria-label="Share of the monthly limit"
            >
              <span
                className={`${used >= 1 ? s.limitFull : ''} ${s.widen}`}
                style={{ width: `${String(Math.min(1, used) * 100)}%` }}
              />
            </div>
          ) : null}
          {status !== null ? <p className={s.status}>{status}</p> : null}
        </>
      )
    }
    case 'SPEND_BY_AGENT':
      return <List items={rows(d['rows']).map((r) => [String(r['agent']), String(r['display'])])} />
    case 'MISTAKES_AVOIDED':
    case 'CACHE_HIT':
      return <Donut share={t.value === null ? null : t.value / 100} />
    case 'RECALL_LATENCY': {
      const hist = nums(d['hist'])
      const bounds = nums(d['bounds'])
      const max = Math.max(1, ...hist)
      return (
        <div className={s.hist}>
          {hist.map((n, i) => (
            <span key={String(i)} className={s.histCol}>
              <span
                className={`${s.histBar} ${s.grow}`}
                style={vars({ height: `${String((n / max) * 100)}%`, '--k': i / Math.max(1, hist.length) })}
              />
              <span className={s.histLabel}>
                {i < bounds.length ? `<${String(bounds[i])}` : `${String(bounds[bounds.length - 1] ?? 0)}+`}
              </span>
            </span>
          ))}
        </div>
      )
    }
    case 'INGEST_RATE': {
      const b = nums(d['bars'])
      return <Bars values={b} mark={b.length - 1} />
    }
    case 'ACTIVITY_HEATMAP':
      return <DotMatrix levels={grid(d['levels'])} />
    case 'SESSIONS_LIVE': {
      const list = rows(d['sessions'])
      if (list.length === 0) return null
      return (
        <ul className={s.list}>
          {list.slice(0, 4).map((r) => (
            <li key={String(r['id'])}>
              <span>
                <span className={motion === 'full' ? s.blink : s.dot} aria-hidden="true" />
                {String(r['agent'])}
                {typeof r['project'] === 'string' ? ` · ${r['project']}` : ''}
              </span>
              <span className={s.num}>{duration(num(r['duration_ms']) ?? 0)}</span>
            </li>
          ))}
        </ul>
      )
    }
    case 'TOOLS_TOP':
      return <HBars items={rows(d['rows']).map((r) => [String(r['tool']), num(r['calls']) ?? 0])} />
    case 'MODELS': {
      const list = rows(d['rows'])
      return (
        <>
          <div className={s.stack} aria-hidden="true">
            {list.map((r, i) => (
              <span
                key={String(r['model'])}
                className={`${SERIES[i % SERIES.length] ?? ''} ${s.widen}`}
                style={vars({
                  width: `${String(num(r['share']) ?? 0)}%`,
                  '--k': i / Math.max(1, list.length),
                })}
              />
            ))}
          </div>
          <ul className={s.list}>
            {list.slice(0, 3).map((r, i) => (
              <li key={String(r['model'])}>
                <span>
                  <span className={`${s.swatch} ${SERIES[i % SERIES.length] ?? ''}`} aria-hidden="true" />
                  {String(r['model'])}
                </span>
                <span className={s.num}>{`${String(num(r['share']) ?? 0)}%`}</span>
              </li>
            ))}
          </ul>
        </>
      )
    }
    case 'LEDGER':
      return (
        <p className={s.seal}>
          <Seal
            state={str(d['block']) === 'STAMPED' ? 'verified' : 'unverified'}
            size={10}
            title={str(d['block']) === 'STAMPED' ? 'Day block stamped' : 'Day block sealed'}
          />
          <span>{str(d['block']) ?? 'OPEN'}</span>
          <span className={s.dim}>{dayLabel(str(d['block_day']) ?? str(d['open_day']) ?? '')}</span>
        </p>
      )
    case 'MEMORY_GROWTH': {
      const n = nums(d['notes'])
      const l = nums(d['lessons'])
      const f = nums(d['facts'])
      return <Spark values={n.map((x, i) => x + (l[i] ?? 0) + (f[i] ?? 0))} area />
    }
    case 'BRAIN_HEALTH': {
      const bar = (label: string, p: number | null, k: number): ReactElement => (
        <li key={label}>
          <span className={s.hbarLabel}>{label}</span>
          <span className={s.hbarTrack}>
            <span className={s.widen} style={vars({ width: `${String(p ?? 0)}%`, '--k': k })} />
          </span>
          <span className={s.num}>{p === null ? '–' : `${p.toFixed(0)}%`}</span>
        </li>
      )
      return (
        <ul className={s.hbars}>
          {bar('Tags', num(d['tags_pct']), 0)}
          {bar('Review', num(d['review_pct']), 0.5)}
        </ul>
      )
    }
    default:
      return null
  }
}

/** The hover text stands above its tile, or below it when the tile is near the top of the grid (the
 *  page's edge would cut it). */
function placeHow(el: HTMLElement): void {
  // the page scrolls: the room above the tile is measured to the page's visible top
  const pageEl = el.closest('section')
  if (pageEl === null) return
  const room = el.getBoundingClientRect().top - Math.max(0, pageEl.getBoundingClientRect().top)
  if (room < 160) el.dataset['below'] = ''
  else delete el.dataset['below']
}

function TileView({ t, motion, index }: { t: Tile; motion: Motion; index: number }): ReactElement {
  // an empty tile is one row high: a tall tile that only says "no data" leaves a hole (critic p5)
  const span = spanOf(t.size, t.empty !== null && t.id !== 'SPEND_MONTH')
  const go = target(t.open)
  const title = titleOf(t)
  // the hover is state, not only CSS: the pointer or the keyboard opens it, and a test can see it open
  // (12 §2 "hover shows source and calculation")
  const [open, setOpen] = useState(false)
  const show = (e: { currentTarget: HTMLElement }): void => {
    const tile = e.currentTarget.closest<HTMLElement>('[data-tile]')
    if (tile !== null) placeHow(tile)
    setOpen(true)
  }
  const hide = (): void => {
    setOpen(false)
  }
  return (
    <div
      className={s.tile}
      data-tile={t.id}
      data-size={t.size}
      data-open={open ? '' : undefined}
      style={vars({
        gridColumn: `span ${String(span.col)}`,
        gridRow: `span ${String(span.row)}`,
        '--d': `${String(index * STAGGER)}ms`,
      })}
      role="listitem"
    >
      {/* the whole tile is one control: VoiceOver reads title, value and "estimate" (12 test 20) */}
      <button
        type="button"
        className={s.hit}
        aria-label={t.spoken}
        aria-describedby={`how-${t.id}`}
        aria-disabled={go === null ? true : undefined}
        data-link={go === null ? undefined : ''}
        // the control lies over the whole tile: the pointer on the tile is on it
        onPointerEnter={show}
        onPointerLeave={hide}
        onFocus={show}
        onBlur={hide}
        onClick={() => {
          if (go === null) return
          if (go.tab !== undefined) useNav.getState().setFilesTab(go.tab)
          useNav.getState().setPage(go.page)
        }}
      />
      <header className={s.tileHead} aria-hidden="true">
        <span className={s.tileTitle}>{title}</span>
      </header>
      <div aria-hidden="true" className={s.tileMain}>
        {t.empty === null ? (
          <>
            <Counter
              value={t.display}
              motion={motion}
              delay={120 + index * STAGGER}
              className={t.size === '1x1' ? s.valueS : s.value}
            />
            {t.estimate ? <span className={s.estimate}>≈ estimate</span> : null}
            {t.note !== '' ? <p className={s.note}>{t.note}</p> : null}
          </>
        ) : (
          <p className={s.empty}>{t.empty}</p>
        )}
      </div>
      <div aria-hidden="true" className={s.tileBody}>
        {t.empty === null || t.id === 'SPEND_MONTH' ? <Body t={t} motion={motion} /> : null}
      </div>
      <div className={s.how} role="tooltip" id={`how-${t.id}`} aria-hidden={!open}>
        {hoverText(t)}
      </div>
    </div>
  )
}

/** The ticker (12 §1): the latest events flow to the left at a steady reading speed (Full); Calm and Off
 *  show the newest line, and a new one fades in. Edges fade instead of cutting a word. */
function Ticker({ lines, motion }: { lines: { at: number; text: string }[]; motion: Motion }): ReactElement {
  const run = useRef<HTMLSpanElement>(null)
  const [secs, setSecs] = useState(60)
  const shown = lines.slice(0, 12)
  const key = shown.map((l) => `${String(l.at)}${l.text}`).join('|')
  useLayoutEffect(() => {
    // 48 px a second whatever the length: a short ticker does not race, a long one does not crawl
    const w = run.current?.scrollWidth ?? 0
    if (w > 0) setSecs(Math.max(20, w / 2 / 48))
  }, [key, motion])
  const latest = shown[0]
  return (
    <footer className={s.ticker} aria-label="Latest events" data-motion={motion}>
      <span className={s.tickerHead} aria-hidden="true">
        <span className={motion === 'off' ? s.dot : s.live} />
        Live
      </span>
      {latest === undefined ? (
        <span className={s.dim}>No events yet.</span>
      ) : motion === 'full' ? (
        <span className={s.tickerWindow}>
          <span ref={run} className={s.tickerRun} style={vars({ '--secs': `${secs.toFixed(1)}s` })}>
            {/* a second copy makes the loop seamless */}
            {[0, 1].map((copy) =>
              shown.map((l) => {
                const [time, rest] = tickerParts(l.text)
                return (
                  <span
                    key={`${String(copy)}-${String(l.at)}-${l.text}`}
                    className={s.tickerItem}
                    aria-hidden={copy === 1 ? true : undefined}
                  >
                    <span className={s.dim}>{time}</span> {rest}
                  </span>
                )
              }),
            )}
          </span>
        </span>
      ) : (
        <span key={`${String(latest.at)}${latest.text}`} className={`${s.tickerItem} ${s.fadeCalm}`}>
          <span className={s.dim}>{tickerParts(latest.text)[0]}</span> {tickerParts(latest.text)[1]}
        </span>
      )}
    </footer>
  )
}

/** The hero line (12 §1, §4): tokens of the last 24 hours, hour by hour, drawn as one line that grows to
 *  the right; its end is "now" and beats while the page is open (Full). */
function HeroLine({ hours }: { hours: number[] }): ReactElement {
  const w = 480
  const h = 96
  const vals = hours.length > 1 ? hours : [0, 0]
  const max = Math.max(1, ...vals)
  const step = w / (vals.length - 1)
  const pts = vals.map((v, i): [number, number] => [i * step, h - 6 - (v / max) * (h - 16)])
  const line = `M${pts.map(([x, y]) => `${x.toFixed(1)},${y.toFixed(1)}`).join('L')}`
  const area = `${line}L${String(w)},${String(h)}L0,${String(h)}Z`
  const end = pts[pts.length - 1] ?? [w, h]
  const peak = vals.indexOf(max)
  const total = vals.reduce((a, b) => a + b, 0)
  return (
    <figure className={s.heroLine} aria-label="Tokens of the last 24 hours">
      <figcaption className={s.heroLineHead}>
        <span className={s.label}>Last 24 hours</span>
        <span className={s.dim}>
          {total === 0
            ? 'no AI calls'
            : `peak ${peak === vals.length - 1 ? 'this hour' : `${String(vals.length - 1 - peak)} h ago`}`}
        </span>
      </figcaption>
      <div className={s.heroPlot}>
        <svg
          viewBox={`0 0 ${String(w)} ${String(h)}`}
          preserveAspectRatio="none"
          aria-hidden="true"
          className={s.reveal}
        >
          {[0.25, 0.5, 0.75].map((f) => (
            <line key={String(f)} x1={w * f} x2={w * f} y1={0} y2={h} className={s.heroGrid} />
          ))}
          <path d={area} className={s.heroArea} />
          <path d={line} className={s.heroStroke} vectorEffect="non-scaling-stroke" />
        </svg>
        {/* the head of the line, kept round outside the stretched SVG */}
        <span className={s.heroNow} style={{ top: `${String((end[1] / h) * 100)}%` }} aria-hidden="true" />
      </div>
      <span className={s.heroAxis} aria-hidden="true">
        <span>−24 h</span>
        <span>−18 h</span>
        <span>−12 h</span>
        <span>−6 h</span>
        <span>now</span>
      </span>
    </figure>
  )
}

/** A wall clock for the head in wall mode (12 §5: a second screen wants the time). */
function Clock(): ReactElement {
  const [now, setNow] = useState(() => new Date())
  useEffect(() => {
    if (STATIC) return undefined
    const t = window.setInterval(() => {
      setNow(new Date())
    }, 1000)
    return () => {
      window.clearInterval(t)
    }
  }, [])
  return (
    <span className={s.clock}>
      {now.toLocaleTimeString('en-GB', { hour: '2-digit', minute: '2-digit', second: '2-digit' })}
    </span>
  )
}

/** Wall mode (12 §5, test 14): cursor gone after 3 s still, Esc leaves, the screen may sleep again after. */
function useWall(wall: boolean): boolean {
  const [idle, setIdle] = useState(false)
  useEffect(() => {
    if (!wall) return undefined
    let t = 0
    const wake = (): void => {
      setIdle(false)
      window.clearTimeout(t)
      t = window.setTimeout(() => {
        setIdle(true)
      }, 3000)
    }
    wake()
    const onKey = (e: KeyboardEvent): void => {
      if (e.key === 'Escape') {
        e.preventDefault()
        usePulse.getState().setWall(false)
      }
    }
    // keep the screen awake only while the wall stands
    let lock: { release: () => Promise<void> } | null = null
    let gone = false
    const nav = navigator as {
      wakeLock?: { request: (k: 'screen') => Promise<{ release: () => Promise<void> }> }
    }
    nav.wakeLock
      ?.request('screen')
      .then((l) => {
        if (gone) void l.release()
        else lock = l
      })
      .catch(() => undefined)
    window.addEventListener('mousemove', wake)
    window.addEventListener('keydown', onKey)
    return () => {
      gone = true
      window.clearTimeout(t)
      window.removeEventListener('mousemove', wake)
      window.removeEventListener('keydown', onKey)
      if (lock !== null) void lock.release()
      setIdle(false)
    }
  }, [wall])
  return wall && idle
}

/**
 * The wall springs out of zone C to the whole window and back (FLIP, 08 §2.1 panel spring): the page is
 * measured before the switch and animated from that box to its new one. Calm cross-fades, Off cuts with
 * a 120 ms fade only.
 */
function useWallSpring(ref: RefObject<HTMLElement | null>, wall: boolean, motion: Motion): void {
  const before = useRef<DOMRect | null>(null)
  const was = useRef(wall)
  // the box before the switch: the store tells synchronously, before React renders the new layout
  useLayoutEffect(
    () =>
      usePulse.subscribe((st, prev) => {
        if (st.wall !== prev.wall && ref.current !== null)
          before.current = ref.current.getBoundingClientRect()
      }),
    [ref],
  )
  useLayoutEffect(() => {
    if (was.current === wall) return
    was.current = wall
    const el = ref.current
    const from = before.current
    before.current = null
    if (el === null || from === null || typeof el.animate !== 'function') return
    const to = el.getBoundingClientRect()
    if (to.width <= 0 || to.height <= 0) return
    if (motion === 'full') {
      const sx = from.width / to.width
      const sy = from.height / to.height
      el.animate(
        [
          {
            transformOrigin: '0 0',
            transform: `translate(${String(from.left - to.left)}px, ${String(from.top - to.top)}px) scale(${String(sx)}, ${String(sy)})`,
          },
          { transformOrigin: '0 0', transform: 'none' },
        ],
        { duration: 520, easing: PANEL_EASE },
      )
    } else {
      el.animate([{ opacity: 0.2 }, { opacity: 1 }], { duration: motion === 'calm' ? 240 : 120 })
    }
  }, [wall, motion, ref])
}

/** The panel spring of 08 §2.1 (380/34, `--ease-panel`) as an easing for the Web Animations API. */
const PANEL_EASE =
  'linear(0, 0.034, 0.113, 0.215, 0.324, 0.432, 0.539, 0.628, 0.705, 0.77, 0.824, 0.867, 0.904, 0.931, 0.952, 0.967, 0.979, 0.987, 0.994, 0.998, 1, 1.002, 1.003, 1.003, 1)'

export function PulsePage(): ReactElement {
  const data = usePulse((st) => st.data)
  const loading = usePulse((st) => st.loading)
  const error = usePulse((st) => st.error)
  const wall = usePulse((st) => st.wall)
  const motion = useViz((st) => st.motion)
  const hideCursor = useWall(wall)
  const pending = useRef(0)
  const root = useRef<HTMLElement>(null)
  useWallSpring(root, wall, motion)

  useEffect(() => {
    void usePulse.getState().load()
    if (STATIC) return undefined
    // the tiles follow the record: every 5 s, and soon after something happened
    const t = window.setInterval(() => void usePulse.getState().load(), 5000)
    const stop = subscribe((kind) => {
      if (!['job.done', 'recall.finished', 'records.added', 'block.sealed'].includes(kind)) return
      window.clearTimeout(pending.current)
      pending.current = window.setTimeout(() => void usePulse.getState().load(), 300)
    })
    return () => {
      window.clearInterval(t)
      window.clearTimeout(pending.current)
      stop()
    }
  }, [])

  // leaving the page ends the wall (a navigation, not an unmount: the strict-mode remount of development
  // ended a wall opened by `#page=pulse&wall` before it was seen)
  useEffect(
    () =>
      useNav.subscribe((st, prev) => {
        if (prev.page === 'pulse' && st.page !== 'pulse') usePulse.getState().setWall(false)
      }),
    [],
  )
  // film and test hook (09 §12): the demo script sets a new snapshot to show a live change
  useEffect(() => {
    window.__cortexPulse = usePulse
    return () => {
      delete window.__cortexPulse
    }
  }, [])

  const hero = data?.hero
  const tokensTile = data?.tiles.find((t) => t.id === 'TOKENS_TODAY')
  const heroNums: [string, string][] =
    hero === undefined
      ? []
      : [
          ['Entries', hero.records_display],
          ['Tokens today', hero.tokens_display],
          ['Recalls today', hero.recalls_display],
          ['Live sessions', String(hero.sessions_live)],
        ]
  return (
    <section
      ref={root}
      data-page
      data-motion={motion}
      data-wall={wall ? '' : undefined}
      className={`${page.page} ${s.pulse} ${hideCursor ? s.idle : ''}`}
      aria-label="Pulse"
    >
      <div className={s.hero}>
        <div className={s.heroHead}>
          <h1 className={s.title}>Pulse</h1>
          <span className={s.heroLive} aria-hidden="true">
            <span className={motion === 'off' ? s.dot : s.live} />
            {wall ? <Clock /> : 'live'}
          </span>
          {data?.demo === true ? (
            // a demo day never passes for a real one (critic p5)
            <span className={s.demoTag} data-demo="">
              Demo day: the AI numbers are invented sample rows
            </span>
          ) : null}
          <span className={s.heroHint}>{wall ? 'Esc to leave' : '⇧⌘P'}</span>
          <button
            type="button"
            className={s.wallButton}
            aria-pressed={wall}
            onClick={() => {
              usePulse.getState().setWall(!wall)
            }}
          >
            {wall ? 'Leave wall' : 'Wall'}
          </button>
        </div>
        {hero !== undefined ? (
          <div className={s.heroBand}>
            <dl className={s.heroNums}>
              {heroNums.map(([label, value], i) => (
                <div key={label} className={s.heroNum} style={vars({ '--d': `${String(i * 70)}ms` })}>
                  <dt className={s.label}>{label}</dt>
                  <dd>
                    <Counter value={value} motion={motion} delay={i * 90} className={s.heroValue} />
                  </dd>
                </div>
              ))}
            </dl>
            <HeroLine hours={nums(tokensTile?.data['hours'])} />
          </div>
        ) : null}
        <HeroScene />
      </div>
      {error !== null && data === null ? (
        <p className={s.message} role="alert">
          {error}
        </p>
      ) : loading && data === null ? (
        <p className={s.message}>Loading Pulse…</p>
      ) : (
        <div className={s.grid} role="list" aria-label="Tiles">
          {data?.tiles.map((t, i) => (
            <TileView key={t.id} t={t} motion={motion} index={i} />
          ))}
        </div>
      )}
      {/* phase 6: the energy estimates (12 §3); RANGE, BRIDGES and TRANSFERS are tiles of the grid */}
      {wall ? null : (
        <div className={s.alive}>
          <h2 className={s.label}>Energy, water, CO₂</h2>
          <EnergyTiles />
        </div>
      )}
      <Ticker lines={data?.ticker ?? []} motion={motion} />
    </section>
  )
}
