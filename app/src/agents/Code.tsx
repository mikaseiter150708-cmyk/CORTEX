// Lab → Code (14 §1–2): the Code Swarm of a coding session — cards that never touch, two kinds of
// lines with a legend (imports solid, one-after-the-other dashed and bundled towards the core),
// access marks in words, a time line in the house style; new cards fly in from the core — and the
// Agent Ops poster of the same session: metric row with what each number means, role tiles, the
// emblem that pulses with each tool call, the terminal line, build pipeline and verification matrix.
import { useEffect, useMemo, useRef, type ReactElement } from 'react'
import { Orbit3D } from '../canvas/orbit/Orbit3D'
import { useViz } from '../canvas/vizStore'
import page from '../ledger/ledger.module.css'
import { uiClock } from '../lib/uiClock'
import { useFrames } from './frames'
import {
  CHECKS,
  GAP,
  accessWords,
  bundled,
  cardLabels,
  cardSize,
  duration,
  latencyText,
  placeCards,
  statusTone,
  touchedUntil,
  visibleEdges,
  type Ops,
  type Placed,
  type Swarm,
} from './model'
import { listenWhileOpen, useAgents } from './store'
import s from './agents.module.css'

type Motion = 'full' | 'calm' | 'off'

const W = 1100
const H = 620
/** How long a new card takes to fly out of the core (ms). */
const FLY = 650

/** When each card was first shown (UI clock), per session: the fly-in of 14 §1 "Live". */
const born = new Map<string, number>()

/** Above this many cards the swarm is drawn on a canvas, not as SVG elements (14 test 17: 2,000
 *  cards and 20,000 lines). Cards keep their places, words and colours; a click opens a card. */
const BIG = 300

/** The canvas's own draw times (ms) of the last frames, for the frame-time measurement. */
const drawMs: number[] = []
declare global {
  interface Window {
    __cortexSwarmDrawMs?: () => number[]
  }
}
if (typeof window !== 'undefined') window.__cortexSwarmDrawMs = () => [...drawMs]

interface Drawn {
  p: Placed
  f: { x: number; y: number }
  label: string
}

function css(name: string): string {
  return getComputedStyle(document.documentElement).getPropertyValue(name).trim() || 'gray'
}

function SwarmCanvas({
  vw,
  vh,
  cards,
  edges,
  core,
  open,
}: {
  vw: number
  vh: number
  cards: Drawn[]
  edges: { a: { x: number; y: number }; b: { x: number; y: number }; imp: boolean; w: number }[]
  core: { x: number; y: number }
  open: string | null
}): ReactElement {
  const ref = useRef<HTMLCanvasElement>(null)
  useEffect(() => {
    const c = ref.current
    if (c === null) return
    const ctx = c.getContext('2d')
    if (ctx === null) return
    const t0 = performance.now()
    const box = c.getBoundingClientRect()
    const dpr = window.devicePixelRatio || 1
    c.width = Math.max(1, Math.round(box.width * dpr))
    c.height = Math.max(1, Math.round(box.height * dpr))
    const k = (box.width * dpr) / vw
    ctx.setTransform(k, 0, 0, k, 0, 0)
    ctx.clearRect(0, 0, vw, vh)
    ctx.lineWidth = 1 / k
    ctx.strokeStyle = css('--line')
    for (const r of [44, 62, 80]) {
      ctx.beginPath()
      ctx.arc(core.x, core.y, r, 0, Math.PI * 2)
      ctx.stroke()
    }
    // the lines, in two passes (one path each): steps dashed and faint, imports solid
    for (const imp of [false, true]) {
      ctx.beginPath()
      for (const e of edges) {
        if (e.imp !== imp) continue
        const pull = imp ? 0.25 : 0.6
        const mx = (e.a.x + e.b.x) / 2
        const my = (e.a.y + e.b.y) / 2
        ctx.moveTo(e.a.x, e.a.y)
        ctx.quadraticCurveTo(mx + (core.x - mx) * pull, my + (core.y - my) * pull, e.b.x, e.b.y)
      }
      // no dashes here: thousands of dashed curves cost more than the frame has; fainter instead
      ctx.globalAlpha = imp ? 0.5 : 0.18
      ctx.strokeStyle = css(imp ? '--text-2' : '--text-3')
      ctx.stroke()
    }
    ctx.globalAlpha = 1
    const panel = css('--panel')
    const line = css('--line-strong')
    const text = css('--text')
    const edit = css('--magenta')
    ctx.font = `10px ${css('--font-mono')}`
    for (const d of cards) {
      ctx.fillStyle = panel
      ctx.fillRect(d.f.x, d.f.y, d.p.w, d.p.h)
      ctx.strokeStyle = d.p.card.path === open ? edit : line
      ctx.strokeRect(d.f.x, d.f.y, d.p.w, d.p.h)
      ctx.fillStyle = text
      ctx.fillText(d.label, d.f.x + 6, d.f.y + 14, d.p.w - 12)
      if (d.p.card.edits > 0) {
        ctx.fillStyle = edit
        ctx.fillRect(d.f.x + 6, d.f.y + d.p.h - 4, Math.min(d.p.w - 12, d.p.card.edits * 6), 2)
      }
    }
    drawMs.push(performance.now() - t0)
    if (drawMs.length > 240) drawMs.shift()
  }, [vw, vh, cards, edges, core, open])
  return (
    <canvas
      ref={ref}
      className={s.swarmCanvas}
      style={{ aspectRatio: `${String(vw)} / ${String(vh)}` }}
      aria-label={`${String(cards.length)} files; a click opens a file's accesses`}
      data-cards={cards.length}
      onClick={(e) => {
        const box = e.currentTarget.getBoundingClientRect()
        const x = ((e.clientX - box.left) / box.width) * vw
        const y = ((e.clientY - box.top) / box.height) * vh
        const hit = cards.find((d) => x >= d.f.x && x <= d.f.x + d.p.w && y >= d.f.y && y <= d.f.y + d.p.h)
        if (hit !== undefined) useAgents.getState().setFile(hit.p.card.path)
      }}
    />
  )
}

function SwarmView({ sw, motion }: { sw: Swarm; motion: Motion }): ReactElement {
  const until = useAgents((st) => st.until)
  const open = useAgents((st) => st.file)
  const allSteps = useAgents((st) => st.allSteps)
  const shown = touchedUntil(sw, until)
  const files = sw.files.filter((f) => shown.has(f.path))
  // a big session gets a bigger drawing (its cards then look smaller), so the cards still fit apart
  // every card keeps its place while the time line moves: the places are those of the whole session,
  // worked out once per session (a big session's layout is not redone on every scrub frame)
  const { VW, VH, placed } = useMemo(() => {
    const most = Math.max(1, ...sw.files.map((f) => f.accesses))
    const area = sw.files.reduce((a, f) => {
      const z = cardSize(f.accesses, most)
      return a + (z.w + GAP) * (z.h + GAP)
    }, 0)
    const k = Math.max(1, Math.sqrt((area * 2.4) / (W * H)))
    const vw = Math.round(W * k)
    const vh = Math.round(H * k)
    return { VW: vw, VH: vh, placed: placeCards(sw.files, vw, vh) }
  }, [sw.files])
  // a big session (14 test 17) is drawn on a canvas and skips the per-card work of the SVG path
  const big = sw.files.length > BIG
  const minSteps = allSteps ? 1 : 2
  const geo = useMemo(() => {
    const centre = new Map(placed.map((p) => [p.card.path, { x: p.x + p.w / 2, y: p.y + p.h / 2 }]))
    return visibleEdges(sw.edges, minSteps).flatMap((e) => {
      const a = centre.get(e.from)
      const b = centre.get(e.to)
      return a === undefined || b === undefined
        ? []
        : [{ a, b, imp: e.kind === 'import', w: e.weight, from: e.from, to: e.to }]
    })
  }, [placed, sw.edges, minSteps])
  // the access marks count what happened up to the time line's position
  const counts = new Map<string, { reads: number; edits: number; creates: number; deletes: number }>()
  for (const t of big ? [] : sw.timeline) {
    if (until !== null && t.at > until) continue
    const c = counts.get(t.path) ?? { reads: 0, edits: 0, creates: 0, deletes: 0 }
    if (t.op === 'read') c.reads++
    else if (t.op === 'edit') c.edits++
    else if (t.op === 'create') c.creates++
    else if (t.op === 'delete') c.deletes++
    counts.set(t.path, c)
  }
  const cards = placed
    .filter((p) => shown.has(p.card.path))
    .map((p) =>
      until === null || big ? p : { ...p, card: { ...p.card, ...(counts.get(p.card.path) ?? {}) } },
    )
  const labels = useMemo(() => cardLabels(sw.files.map((f) => f.path)), [sw.files])
  const core = { x: VW / 2, y: VH / 2 }
  const t0 = uiClock.now()
  for (const p of big ? [] : cards) {
    const k = `${sw.session}:${p.card.path}`
    if (!born.has(k)) born.set(k, motion === 'off' ? -Infinity : t0)
  }
  const flying = !big && cards.some((p) => t0 - (born.get(`${sw.session}:${p.card.path}`) ?? -Infinity) < FLY)
  const now = useFrames(flying)
  const fly = (p: Placed): { x: number; y: number; o: number } => {
    const age = now - (born.get(`${sw.session}:${p.card.path}`) ?? -Infinity)
    if (age >= FLY) return { x: p.x, y: p.y, o: 1 }
    const u = Math.max(0, age / FLY)
    const e = 1 - (1 - u) ** 3
    return {
      x: core.x - p.w / 2 + (p.x - (core.x - p.w / 2)) * e,
      y: core.y - p.h / 2 + (p.y - (core.y - p.h / 2)) * e,
      o: 0.2 + 0.8 * e,
    }
  }
  const at = new Map(big ? [] : cards.map((p) => [p.card.path, { p, f: fly(p) }]))
  const mid = (path: string): { x: number; y: number } | null => {
    const q = at.get(path)
    return q === undefined ? null : { x: q.f.x + q.p.w / 2, y: q.f.y + q.p.h / 2 }
  }
  const edges = big ? [] : visibleEdges(sw.edges, minSteps).filter((e) => at.has(e.from) && at.has(e.to))
  const bigEdges = big ? geo.filter((e) => shown.has(e.from) && shown.has(e.to)) : []
  const imports = big ? bigEdges.filter((e) => e.imp).length : edges.filter((e) => e.kind === 'import').length
  const steps = big
    ? bigEdges.length - imports
    : sw.edges.filter((e) => e.kind === 'sequence' && at.has(e.from) && at.has(e.to)).length
  const shownSteps = (big ? bigEdges.length : edges.length) - imports
  const span = Math.max(1, sw.ended_at - sw.started_at)
  const pos = until === null ? sw.ended_at : until
  const accesses =
    open === null ? [] : (sw.accesses[open] ?? []).filter((a) => until === null || a.at <= until)
  // the file the agent works on now: the last one touched up to the scrub position
  const current = [...sw.timeline].reverse().find((t) => until === null || t.at <= until)?.path ?? null
  // one tick per access: drawn once per session, not on every scrub frame
  const ticks = useMemo(
    () => (
      <svg className={s.ticks} viewBox="0 0 1000 20" preserveAspectRatio="none" aria-hidden="true">
        {sw.timeline.map((t, i) => (
          <line
            key={i}
            x1={((t.at - sw.started_at) / span) * 1000}
            x2={((t.at - sw.started_at) / span) * 1000}
            y1={t.op === 'read' ? 12 : 4}
            y2={18}
            data-op={t.op}
            className={s.tick}
          />
        ))}
      </svg>
    ),
    [sw.timeline, sw.started_at, span],
  )
  return (
    <section className={s.swarm} aria-label="Code Swarm">
      <div className={s.pipeHead}>{sw.header}</div>
      <div className={s.legendBar}>
        <span className={s.legendImport}>{`imports · ${String(imports)}`}</span>
        <span
          className={s.legendStep}
        >{`one after the other · ${String(shownSteps)} of ${String(steps)}${minSteps > 1 ? ' (twice or more)' : ''}`}</span>
        <span className={s.legendRead}>read</span>
        <span className={s.legendEdit}>edited</span>
        <span className={s.legendNew}>new</span>
        <span className={s.legendMark}>◆ a lesson speaks about it</span>
      </div>
      {big ? (
        <SwarmCanvas
          vw={VW}
          vh={VH}
          core={core}
          open={open}
          cards={cards.map((p) => ({ p, f: p, label: labels.get(p.card.path) ?? p.card.path }))}
          edges={bigEdges}
        />
      ) : (
        <svg
          viewBox={`0 0 ${String(VW)} ${String(VH)}`}
          role="img"
          aria-label={`${String(cards.length)} files`}
          data-cards={cards.length}
        >
          <g className={s.ctx}>
            {[44, 62, 80].map((r) => (
              <circle key={r} cx={core.x} cy={core.y} r={r} />
            ))}
            {Array.from({ length: 36 }, (_, i) => {
              const a = (i * Math.PI) / 18
              return (
                <line
                  key={i}
                  x1={core.x + 80 * Math.cos(a)}
                  y1={core.y + 80 * Math.sin(a)}
                  x2={core.x + (i % 3 === 0 ? 88 : 84) * Math.cos(a)}
                  y2={core.y + (i % 3 === 0 ? 88 : 84) * Math.sin(a)}
                />
              )
            })}
            <text x={core.x} y={core.y - 4} textAnchor="middle" className={s.ctxLabel}>
              CTX
            </text>
            <text x={core.x} y={core.y + 12} textAnchor="middle" className={s.ctxSub}>
              {(() => {
                const n = files.filter((f) => f.in_context).length
                return `${String(n)} FILE${n === 1 ? '' : 'S'} IN CONTEXT`
              })()}
            </text>
          </g>
          {edges.map((e) => {
            const a = mid(e.from)
            const b = mid(e.to)
            if (a === null || b === null) return null
            const imp = e.kind === 'import'
            return (
              <path
                key={`${e.kind}-${e.from}-${e.to}`}
                d={bundled(a, b, core, imp ? 0.25 : 0.6)}
                className={imp ? s.importEdge : s.seqEdge}
                style={imp ? undefined : { strokeWidth: Math.min(2.5, 0.6 + e.weight * 0.35) }}
              />
            )
          })}
          {cards.map((p) => {
            const f = at.get(p.card.path)?.f ?? { x: p.x, y: p.y, o: 1 }
            const words = accessWords(p.card)
            let wx = f.x + 6
            return (
              <g
                key={p.card.path}
                className={s.card}
                style={{ opacity: f.o }}
                data-open={open === p.card.path ? '' : undefined}
                data-context={p.card.in_context ? '' : undefined}
                data-current={current === p.card.path ? '' : undefined}
                data-path={p.card.path}
                role="button"
                tabIndex={0}
                aria-label={`${p.card.path}: ${String(p.card.accesses)} accesses`}
                onClick={() => {
                  useAgents.getState().setFile(p.card.path)
                }}
                onKeyDown={(e) => {
                  if (e.key === 'Enter') useAgents.getState().setFile(p.card.path)
                }}
              >
                <rect x={f.x} y={f.y} width={p.w} height={p.h} />
                <text x={f.x + 6} y={f.y + 14} className={s.cardName}>
                  {labels.get(p.card.path) ?? p.card.path}
                </text>
                {p.card.marks.length > 0 ? (
                  <text x={f.x + p.w - 6} y={f.y + 14} textAnchor="end" className={s.lessonMark}>
                    ◆
                  </text>
                ) : null}
                {words.map((w) => {
                  const x = wx
                  wx += w.text.length * 5.6 + 8
                  return (
                    <text key={w.key} x={x} y={f.y + 28} className={s.accessWord} data-op={w.key}>
                      {w.text}
                    </text>
                  )
                })}
                <rect
                  x={f.x + 6}
                  y={f.y + p.h - 7}
                  width={Math.max(2, Math.min(p.w - 12, p.card.lines_read))}
                  height={3}
                  className={s.barRead}
                />
                <rect
                  x={f.x + 6}
                  y={f.y + p.h - 3.5}
                  width={
                    p.card.lines_changed > 0 ? Math.max(2, Math.min(p.w - 12, p.card.lines_changed * 2)) : 0
                  }
                  height={2}
                  className={s.barChanged}
                />
                {p.card.marks.length > 0 ? <title>{p.card.marks.map((m) => m.rule).join('\n')}</title> : null}
              </g>
            )
          })}
        </svg>
      )}
      <div className={s.scrub}>
        <span className="label">Time line</span>
        <div className={s.track}>
          {ticks}
          <input
            type="range"
            className={s.range}
            min={0}
            max={1000}
            value={Math.round(((pos - sw.started_at) / span) * 1000)}
            aria-label="Scrub through the session"
            aria-valuetext={`${duration(pos - sw.started_at)} of ${duration(span)}`}
            onChange={(e) => {
              const v = Number(e.target.value)
              useAgents.getState().setUntil(v >= 1000 ? null : sw.started_at + (span * v) / 1000)
            }}
          />
        </div>
        <span className={s.mono}>{`${duration(pos - sw.started_at)} OF ${duration(span)}`}</span>
      </div>
      {open === null ? null : (
        <aside className={s.detail} aria-label={`Accesses to ${open}`}>
          <div className="label">{open}</div>
          <ol className={s.cells}>
            {accesses.map((a) => (
              <li key={`${a.record}-${a.op}`} className={s.access}>
                <span
                  className={s.mono}
                >{`${a.op.toUpperCase()} · ${new Date(a.at).toLocaleTimeString('en-GB', { hour: '2-digit', minute: '2-digit' })} · ${String(a.lines)} lines`}</span>
                {a.before === null ? null : <div className={s.before}>{`Before: “${a.before.text}”`}</div>}
                {a.excerpt === null ? null : <pre className={s.excerpt}>{a.excerpt}</pre>}
              </li>
            ))}
          </ol>
        </aside>
      )}
      <button
        type="button"
        className={s.stepsToggle}
        onClick={() => {
          useAgents.setState({ allSteps: !allSteps })
        }}
      >
        {minSteps > 1 ? 'Show every step' : 'Show steps made twice or more'}
      </button>
    </section>
  )
}

/** The emblem (14 §2): a triangle with rays and orbits, of its own design; it pulses with each call. */
function Emblem({ motion, calls }: { motion: Motion; calls: number }): ReactElement {
  const pulseAt = useAgents((st) => st.pulseAt)
  const active = motion !== 'off' && pulseAt !== null && uiClock.now() - pulseAt < 900
  const now = useFrames(active)
  const k = motion === 'off' || pulseAt === null ? 0 : Math.max(0, 1 - (now - pulseAt) / 900)
  const c = 120
  const tri = [0, 1, 2].map((i) => {
    const a = -Math.PI / 2 + (i * 2 * Math.PI) / 3
    return `${String(c + 64 * Math.cos(a))},${String(c + 64 * Math.sin(a))}`
  })
  return (
    <figure className={s.emblem} aria-label={`Emblem, ${String(calls)} tool calls`}>
      <svg viewBox="0 0 240 240" role="img" aria-label="Pulses with each tool call">
        {[46, 78, 104].map((r, i) => (
          <ellipse
            key={r}
            cx={c}
            cy={c}
            rx={r}
            ry={r * (0.42 + i * 0.12)}
            transform={`rotate(${String(-24 + i * 31)} ${String(c)} ${String(c)})`}
            className={s.orbit}
          />
        ))}
        {Array.from({ length: 48 }, (_, i) => {
          const a = (i * Math.PI) / 24
          const r0 = 30
          const r1 = i % 4 === 0 ? 112 : 92
          return (
            <line
              key={i}
              x1={c + r0 * Math.cos(a)}
              y1={c + r0 * Math.sin(a)}
              x2={c + r1 * Math.cos(a)}
              y2={c + r1 * Math.sin(a)}
              className={s.ray}
            />
          )
        })}
        <polygon points={tri.join(' ')} className={s.tri} />
        <circle cx={c} cy={c} r={10 + 26 * k} className={s.emblemPulse} style={{ opacity: k }} />
        <circle cx={c} cy={c} r={4} className={s.core} />
      </svg>
      <figcaption className={s.mono}>{`${String(calls)} TOOL CALLS`}</figcaption>
    </figure>
  )
}

const METRICS: { key: string; name: string; says: string }[] = [
  { key: 'latency', name: 'LATENCY', says: 'mean wait from a message to the agent’s first reply' },
  { key: 'tokens', name: 'TOKENS', says: 'every message of the session' },
  { key: 'tool_calls', name: 'TOOL CALLS', says: 'reads, edits and commands' },
  { key: 'context', name: 'CONTEXT', says: 'estimate: tokens the agent may still hold' },
  { key: 'memory', name: 'MEMORY', says: 'lessons and notes CORTEX gave it' },
  { key: 'status', name: 'STATUS', says: 'from the last event' },
]

/** `1 commit`, `2 commits`. */
const count = (n: number, one: string, many = `${one}s`): string => `${String(n)} ${n === 1 ? one : many}`

function roleDetail(role: string, d: Record<string, unknown>): string {
  const n = (k: string): number => (typeof d[k] === 'number' ? d[k] : 0)
  switch (role) {
    case 'architect':
      return `${String(n('done'))} of ${String(n('subtasks'))} parts done · ${count(n('plans'), 'plan')}`
    case 'test_runner':
      return `${String(n('passed'))} passed · ${String(n('failed'))} failed`
    case 'version_control':
      return `${count(n('commits'), 'commit')} · ${count(n('branches'), 'branch', 'branches')} · ${count(n('diffs'), 'diff')}`
    case 'code_review':
      return `${count(n('files'), 'file')} · ${count(n('lines'), 'line')} read`
    case 'dependencies': {
      const p = Array.isArray(d['packages']) ? (d['packages'] as unknown[]).map(String) : []
      return p.length === 0 ? 'nothing installed' : `installed ${p.slice(0, 3).join(', ')}`
    }
    default:
      return `${count(n('builds'), 'build')} · ${String(n('ok'))} ok · ${String(n('failed'))} failed`
  }
}

/** One word per role under the build pipeline's bars. */
const ROLE_WORD: Record<string, string> = {
  architect: 'PLAN',
  test_runner: 'TESTS',
  version_control: 'GIT',
  code_review: 'READING',
  dependencies: 'INSTALL',
  deploy: 'BUILD',
}

const ROLE_NAME: Record<string, string> = {
  architect: 'ARCHITECT',
  test_runner: 'TEST RUNNER',
  version_control: 'VERSION CONTROL',
  code_review: 'CODE REVIEW',
  dependencies: 'DEPENDENCIES',
  deploy: 'DEPLOY',
}

function OpsView({ ops, motion, ended }: { ops: Ops; motion: Motion; ended: number }): ReactElement {
  const m = ops.metrics
  const value = (k: string): string => {
    if (k === 'latency') return latencyText(m.latency_ms)
    if (k === 'tokens') return m.tokens.toLocaleString('en-US')
    if (k === 'tool_calls') return String(m.tool_calls)
    if (k === 'context') return m.context.toLocaleString('en-US')
    if (k === 'memory') return String(m.memory)
    return m.status
  }
  const live = m.status !== 'IDLE'
  return (
    <section className={s.ops} aria-label="Agent Ops" data-live={live ? '' : undefined}>
      <div className={s.opsLine}>
        <span className={s.liveMark} data-live={live ? '' : undefined} />
        {live
          ? `${ops.agent.toUpperCase()} · LIVE · THE VIEW FOLLOWS EACH NEW EVENT`
          : `${ops.agent.toUpperCase()} · PAST SESSION · ENDED ${new Date(ended).toLocaleString('en-GB', { day: 'numeric', month: 'short', hour: '2-digit', minute: '2-digit' }).toUpperCase()}`}
      </div>
      <h2 className={s.headline}>{ops.headline}</h2>
      <dl className={s.metrics}>
        {METRICS.map((x) => (
          <div key={x.key}>
            <dt>{x.name}</dt>
            <dd
              className={x.key === 'status' ? s.status : undefined}
              data-tone={x.key === 'status' ? statusTone(m.status) : undefined}
            >
              {value(x.key)}
            </dd>
            <dd className={s.says}>{x.says}</dd>
          </div>
        ))}
      </dl>
      <div className={s.opsMiddle}>
        <ul className={s.roles}>
          {ops.roles.map((r) => {
            const d = r.detail
            const spark = Array.isArray(d['sparkline']) ? (d['sparkline'] as unknown[]).map(Boolean) : []
            const sub = typeof d['subtasks'] === 'number' ? d['subtasks'] : 0
            const done = typeof d['done'] === 'number' ? d['done'] : 0
            return (
              <li key={r.role} className={s.role} data-empty={r.calls === 0 ? '' : undefined}>
                <div className={s.roleHead}>
                  <span className={s.mono}>{r.n} /</span>
                  <span className={s.roleTitle}>{ROLE_NAME[r.role] ?? r.title}</span>
                </div>
                <div className={s.roleCount}>{r.calls}</div>
                <div className={s.roleSays}>{roleDetail(r.role, d)}</div>
                {r.role === 'architect' && sub > 0 ? (
                  <div className={s.progress}>
                    <span style={{ width: `${String((done / sub) * 100)}%` }} />
                  </div>
                ) : null}
                {spark.length > 0 ? (
                  <div className={s.spark} aria-label="Test runs in order">
                    {spark.map((ok, i) => (
                      <span key={i} className={s.dot} data-passed={ok ? '' : undefined} />
                    ))}
                  </div>
                ) : null}
              </li>
            )
          })}
        </ul>
        <Emblem motion={motion} calls={m.tool_calls} />
      </div>
      <div className={s.terminal} data-failed={ops.terminal?.failed === true ? '' : undefined}>
        <span className={s.termLabel}>TERMINAL</span>
        <span>{ops.terminal === null ? 'No command run yet.' : `$ ${ops.terminal.command}`}</span>
        {ops.terminal?.failed === true ? <span className={s.termFail}> · FAILED</span> : null}
      </div>
      <div className={s.lower}>
        <div>
          <div className="label">
            Build pipeline · the session in ten parts, the role most at work in each
          </div>
          <div className={s.pipeBars}>
            {ops.pipeline.map((p) => {
              const most = Math.max(1, ...ops.pipeline.map((x) => x.calls))
              return (
                <div
                  key={p.part}
                  className={s.pipeBar}
                  title={`${String(p.part + 1)}/10 · ${p.role ?? 'nothing'} · ${String(p.calls)} calls`}
                >
                  <span
                    className={s.pipeFill}
                    data-role={p.role ?? undefined}
                    style={{ height: `${String((p.calls / most) * 100)}%` }}
                  />
                  <span className={s.pipeRole}>{p.role === null ? '–' : (ROLE_WORD[p.role] ?? p.role)}</span>
                </div>
              )
            })}
          </div>
        </div>
        <div>
          <div className="label">Verification matrix · each run of a check, in time order</div>
          <table className={s.matrix}>
            <tbody>
              {CHECKS.map((k) => {
                const runs = ops.verification[k] ?? []
                return (
                  <tr key={k}>
                    <th scope="row">{k.toUpperCase()}</th>
                    <td>
                      {runs.length === 0 ? <span className={s.dim}>not run</span> : null}
                      {runs.map((c) => (
                        <span
                          key={c.at}
                          className={s.dot}
                          data-passed={c.passed ? '' : undefined}
                          title={`${c.command}: ${c.passed ? 'passed' : 'failed'}`}
                        />
                      ))}
                    </td>
                  </tr>
                )
              })}
            </tbody>
          </table>
          <div className={s.legend}>
            <span className={s.legendPass}>passed</span>
            <span className={s.legendFail}>failed</span>
          </div>
        </div>
      </div>
    </section>
  )
}

export function CodeTab(): ReactElement {
  const sw = useAgents((st) => st.swarm)
  const ops = useAgents((st) => st.ops)
  const error = useAgents((st) => st.error)
  const motion = useViz((st) => st.motion)
  useEffect(() => {
    const h = new URLSearchParams(window.location.hash.slice(1))
    void useAgents.getState().loadCode(h.get('session') ?? 'latest')
  }, [])
  useEffect(() => listenWhileOpen(['records.added']), [])
  // a live session is read again every few seconds as well (the event stream may be off)
  useEffect(() => {
    if (ops === null || ops.metrics.status === 'IDLE') return undefined
    const t = window.setInterval(() => {
      void useAgents.getState().loadCode()
    }, 3000)
    return () => {
      window.clearInterval(t)
    }
  }, [ops])
  return (
    <div className={s.body} data-code-body="">
      {error !== null && sw === null ? (
        <div className={page.notice} role="alert">
          {error === 'no coding session yet does not exist' ? 'No coding session in the record yet.' : error}
        </div>
      ) : null}
      {sw === null ? null : (
        <Orbit3D label="Code Swarm">
          <SwarmView sw={sw} motion={motion} />
        </Orbit3D>
      )}
      {ops === null || sw === null ? null : <OpsView ops={ops} motion={motion} ended={sw.ended_at} />}
    </div>
  )
}
