// Lab → Council (13 §2.1, §2.2, §1.3): the Constellation with a light dot per tool call, the open
// calls beside it, the list of Council runs, the Pipeline of the chosen run (its cells arrive in the
// order and at the offsets they really had) and the router window (scores per model × task kind).
// Motion Off: no dots, no scramble — the counts and the text only (13 test 20).
import { useEffect, type ReactElement } from 'react'
import { Orbit3D } from '../canvas/orbit/Orbit3D'
import { useViz } from '../canvas/vizStore'
import page from '../ledger/ledger.module.css'
import { director } from '../canvas/director/Director'
import { AnswerText } from './AnswerText'
import { scrambled, scrambleMs, useFrames } from './frames'
import {
  callTag,
  cellLine,
  curve,
  onCurve,
  orbit,
  routerTable,
  verdictMark,
  type Cell,
  type Constellation,
  type Point,
  type RouterView,
  type Run,
  type ToolCall,
} from './model'
import { listenWhileOpen, useAgents, type Dot } from './store'
import s from './agents.module.css'

const W = 900
const H = 360
/** Request leg and answer leg of a light dot (ms): together at least the 600 ms of 13 §2.1. */
const LEG = 300
/** The last hour, played again in a loop of this length (ms), dimmer than live calls. */
const LOOP = 9000

type Motion = 'full' | 'calm' | 'off'

/** When each live dot was first drawn (wall ms) against the service's time of its call. */
const drawn = new Map<number, { at: number; drawn: number }>()
declare global {
  interface Window {
    __cortexDots?: () => { id: number; at: number; drawn: number }[]
  }
}
if (typeof window !== 'undefined')
  window.__cortexDots = () => [...drawn.entries()].map(([id, v]) => ({ id, ...v }))

/** Where a live dot is at `now`: going in, waiting at the core for the answer, coming back. */
function dotAt(
  d: Dot,
  now: number,
  agent: Point,
  core: Point,
): { p: Point; back: boolean; tail: Point } | null {
  const age = now - d.start
  if (age < 0) return null
  if (age < LEG || d.end === null) {
    const u = Math.min(1, age / LEG)
    return { p: onCurve(agent, core, u), back: false, tail: onCurve(agent, core, Math.max(0, u - 0.08)) }
  }
  const back = now - Math.max(d.end, d.start + LEG)
  if (back > LEG) return null
  const u = Math.max(0, back / LEG)
  // the way back runs on the same line (a curve drawn from the core would bend the other way)
  return { p: onCurve(agent, core, 1 - u), back: true, tail: onCurve(agent, core, Math.min(1, 1 - u + 0.08)) }
}

function ConstellationView({ c, motion }: { c: Constellation; motion: Motion }): ReactElement {
  const dots = useAgents((st) => st.dots)
  const now = useFrames(motion !== 'off')
  const pts = orbit(c.clients.length, W, H)
  const core = { x: W / 2, y: H / 2 }
  const at = new Map(c.clients.map((cl, i) => [cl.id, pts[i] ?? core]))
  const live = dots.filter((d) => d.client !== null && at.has(d.client))
  // the dot of a call is drawn within a frame of its arrival: note when (13 test 12)
  useEffect(() => {
    if (motion === 'off') return
    for (const d of live) if (!drawn.has(d.id)) drawn.set(d.id, { at: d.at, drawn: Date.now() })
  })
  // the last hour, replayed: every finished call once per loop, spread evenly (Full motion only)
  const past = motion === 'full' ? c.calls.filter((x) => x.status !== 'running').slice(-36) : []
  const lastAnswer = live.reduce((m, d) => (d.end !== null && d.end > m ? d.end : m), -Infinity)
  const pulse = motion === 'off' ? 1 : Math.max(0, 1 - (now - lastAnswer) / 500)
  const open = c.open ?? c.calls.filter((x) => x.status === 'running')
  const openBy = new Map<string, ToolCall>()
  for (const o of open) if (o.client !== null) openBy.set(o.client, o)
  return (
    <figure className={s.constellation} aria-label="Constellation">
      <svg
        viewBox={`0 0 ${String(W)} ${String(H)}`}
        role="img"
        aria-label={`${String(c.clients.length)} agents around the core`}
      >
        {c.clients.map((cl, i) => {
          const p = pts[i] ?? core
          return <path key={cl.id} d={curve(p, core)} className={cl.active ? s.link : s.linkIdle} />
        })}
        {past.map((call, i) => {
          const p = call.client === null ? undefined : at.get(call.client)
          if (p === undefined) return null
          const t = (now + (i * LOOP) / Math.max(1, past.length)) % LOOP
          if (t > 2 * LEG) return null
          const inbound = t < LEG
          const u = inbound ? t / LEG : (t - LEG) / LEG
          const q = onCurve(p, core, inbound ? u : 1 - u)
          return <circle key={`past-${String(call.id)}`} cx={q.x} cy={q.y} r={2} className={s.pulsePast} />
        })}
        {motion === 'off'
          ? null
          : live.map((d) => {
              const p = d.client === null ? undefined : at.get(d.client)
              if (p === undefined) return null
              const w = dotAt(d, now, p, core)
              if (w === null) return null
              const cls = d.status === 'error' ? s.pulseBad : w.back ? s.pulseBack : s.pulse
              return (
                <g key={`dot-${String(d.id)}`} data-dot={d.id}>
                  {motion === 'full' ? (
                    <line x1={w.tail.x} y1={w.tail.y} x2={w.p.x} y2={w.p.y} className={`${cls} ${s.tail}`} />
                  ) : null}
                  <circle cx={w.p.x} cy={w.p.y} r={3.2} className={cls} />
                </g>
              )
            })}
        {[...openBy.entries()].map(([client, o]) => {
          const p = at.get(client)
          if (p === undefined) return null
          // on the line, a third of the way in from the agent: clear of the core's own lines of text
          const m = onCurve(p, core, 0.3)
          return (
            <text
              key={`open-${client}`}
              x={m.x}
              y={m.y - 8}
              textAnchor={m.x < core.x ? 'end' : 'start'}
              className={s.callLabel}
            >
              {`CALL ${String(o.id).slice(-4).padStart(4, '0')} · ${o.tool.toUpperCase()}`}
            </text>
          )
        })}
        <circle
          cx={core.x}
          cy={core.y}
          r={26 + 10 * pulse}
          className={s.halo}
          style={{ opacity: 0.12 + 0.18 * pulse }}
        />
        <circle cx={core.x} cy={core.y} r={9} className={s.core} />
        <text x={core.x} y={core.y + 46} className={s.coreLabel} textAnchor="middle">
          {c.core.line}
        </text>
        <text x={core.x} y={core.y + 62} className={s.coreLabel} textAnchor="middle">
          {c.core.certified_line}
        </text>
        {c.clients.map((cl, i) => {
          const p = pts[i] ?? core
          const below = p.y >= core.y
          return (
            <g key={cl.id}>
              <circle cx={p.x} cy={p.y} r={6} className={cl.active ? s.agent : s.agentIdle} />
              <text x={p.x} y={below ? p.y + 22 : p.y - 26} textAnchor="middle" className={s.agentLabel}>
                {cl.label}
              </text>
              <text x={p.x} y={below ? p.y + 36 : p.y - 12} textAnchor="middle" className={s.agentCount}>
                {`${String(cl.today ?? cl.calls)} CALLS TODAY${(cl.open ?? 0) > 0 ? ` · ${String(cl.open)} OPEN` : ''}`}
              </text>
            </g>
          )
        })}
        {past.length > 0 ? (
          <text x={12} y={H - 12} className={s.agentCount}>
            {`LAST HOUR · ${String(c.calls.length)} CALLS, PLAYED AGAIN IN A LOOP · NEW CALLS BRIGHT`}
          </text>
        ) : null}
      </svg>
      {c.clients.length === 0 ? (
        <figcaption className={s.empty}>No agent is connected yet.</figcaption>
      ) : null}
    </figure>
  )
}

function OpenCalls({ c }: { c: Constellation }): ReactElement {
  const open = c.open ?? c.calls.filter((x) => x.status === 'running')
  const name = new Map(c.clients.map((cl) => [cl.id, cl.label.split(' · ')[0] ?? cl.label]))
  const costs = c.costs
  const most = Math.max(1, ...costs.map((d) => Math.max(d.close_minor, d.check_minor)))
  const line = (k: 'close_minor' | 'check_minor'): string =>
    costs
      .map((d, i) => `${i === 0 ? 'M' : 'L'}${String(d.day * 6 + 3)} ${String(40 - (d[k] / most) * 36)}`)
      .join(' ')
  return (
    <aside className={s.side} aria-label="Open calls">
      <div className="label">{`Open calls · ${String(open.length)}`}</div>
      {open.length === 0 ? (
        <p className={s.empty}>No call is waiting for an answer.</p>
      ) : (
        <ol className={s.openList}>
          {open.map((o) => (
            <li key={o.id} className={s.mono}>
              {`${(o.client === null ? 'AGENT' : (name.get(o.client) ?? 'AGENT')).toUpperCase()} · ${o.tool} · since ${new Date(o.at).toLocaleTimeString('en-GB')}`}
            </li>
          ))}
        </ol>
      )}
      <div className="label">Cost to close · cost to check · per process</div>
      {costs.length === 0 ? (
        <p className={s.empty}>No Council cost in the last 30 days.</p>
      ) : (
        <svg
          className={s.costChart}
          viewBox="0 0 180 44"
          role="img"
          aria-label="Council cost per day, last 30 days"
        >
          <line x1={0} x2={180} y1={40} y2={40} className={s.costAxis} />
          <path d={line('close_minor')} className={s.costClose} />
          <path d={line('check_minor')} className={s.costCheck} />
          {costs.map((d) => (
            <g key={d.day}>
              <circle
                cx={d.day * 6 + 3}
                cy={40 - (d.close_minor / most) * 36}
                r={1.6}
                className={s.costDotClose}
              />
              <circle
                cx={d.day * 6 + 3}
                cy={40 - (d.check_minor / most) * 36}
                r={1.6}
                className={s.costDotCheck}
              />
            </g>
          ))}
        </svg>
      )}
      <div
        className={s.mono}
      >{`${String(costs.reduce((a, d) => a + d.close_minor, 0))} ¢ to answer · ${String(costs.reduce((a, d) => a + d.check_minor, 0))} ¢ to cross-check`}</div>
      <div className={s.legend}>
        <span className={s.legendClose}>answer</span>
        <span className={s.legendCheck}>cross-check</span>
        <span>last 30 days</span>
      </div>
    </aside>
  )
}

/** Has the playback of `run` passed its end (then the view stands still)? */
function ended0(run: Run, replay: { id: string; t0: number } | null): boolean {
  if (replay === null) return true
  return director.now() * 1000 - replay.t0 > (run.finished_at ?? run.started_at) - run.started_at + 2000
}

/** The header while a run plays back: the same parts as the service's, counted from what has arrived. */
function liveHeader(run: Run, cells: Cell[], ms: number): string {
  const from = /FROM (.+?) · \d+ STREAMS/.exec(run.header)?.[1] ?? 'THE WINDOW'
  const streams = cells.filter((c) => c.stage === 'solve').length
  const kept = cells.filter((c) => c.stage === 'verify' && c.verdict === 'kept').length
  const declined = cells.filter((c) => c.stage === 'verify' && c.verdict === 'declined').length
  // each step's cost is rounded up to a cent; the run's total is exact: its share so far
  const all = run.columns.flatMap((c) => c.cells).reduce((a, c) => a + (c.cost_minor ?? 0), 0)
  const now = cells.reduce((a, c) => a + (c.cost_minor ?? 0), 0)
  const cost = all === 0 ? 0 : (run.cost_usd * now) / all
  const t = ms < 10_000 ? `${(ms / 1000).toFixed(1)} S` : `${String(Math.floor(ms / 1000))} S`
  return `COUNCIL · ${callTag(run.id)} · FROM ${from} · ${String(streams)} STREAMS · ${String(run.models.length)} MODELS · ${String(kept)} KEPT · ${String(declined)} DECLINED · ${t} · $${cost.toFixed(2)}`
}

function Pipeline({ run, motion }: { run: Run; motion: Motion }): ReactElement {
  const replay = useAgents((st) => st.replay)
  const playing = replay !== null && replay.id === run.id
  const total = (run.finished_at ?? run.started_at) - run.started_at
  useFrames(playing && !ended0(run, replay))
  const elapsed = playing ? director.now() * 1000 - replay.t0 : Infinity
  const ended = elapsed >= total + 400
  const all = run.columns.flatMap((c) => c.cells)
  const shown = all.filter((c) => c.at - run.started_at <= elapsed)
  const header = playing && !ended ? liveHeader(run, shown, Math.max(0, elapsed)) : run.header
  return (
    <section className={s.pipeline} aria-label="Pipeline" data-still={motion === 'off' ? '' : undefined}>
      <div className={s.pipeHead}>{header}</div>
      <div className={s.columns}>
        {run.columns.map((col) => {
          const cells = col.cells.filter((c) => c.at - run.started_at <= elapsed)
          const reached = playing ? cells.length > 0 : col.reached
          return (
            <div key={col.stage} className={s.column} data-reached={reached ? '' : undefined}>
              <div className={s.colHead}>{col.stage}</div>
              {reached ? (
                <ol className={s.cells}>
                  {cells.map((c, i) => {
                    const full = c.text ?? cellLine(c)
                    // the composed answer is read in full below the columns: here its first lines
                    const lines = full.split('\n').filter((l) => l.trim() !== '')
                    const text =
                      col.stage === 'COMPOSE' && full.length > 200
                        ? `${lines.slice(0, 3).join('\n').slice(0, 180).trimEnd()}…\nThe full answer is below.`
                        : full
                    const age = playing ? elapsed - (c.at - run.started_at) : Infinity
                    const shownText =
                      motion === 'full' && age < scrambleMs(text.length)
                        ? scrambled(text, age, c.at + i)
                        : text
                    const isNew = playing && age < 900
                    return (
                      <li
                        key={`${String(c.at)}-${String(i)}`}
                        className={s.cell}
                        data-active={isNew ? '' : undefined}
                        title={c.reason === null ? full : `${full}\n${c.reason}`}
                      >
                        {c.sub !== null && col.stage !== 'VERIFY' ? (
                          <span className={s.cellSub}>{`${String(c.sub + 1)} ·`}</span>
                        ) : null}
                        {c.model !== null && (col.stage === 'SOLVE' || col.stage === 'DECOMPOSE') ? (
                          <span className={s.cellModel}>{c.model.toUpperCase()}</span>
                        ) : null}
                        <span className={s.mark} data-verdict={c.verdict ?? undefined}>
                          {verdictMark(c)}
                        </span>
                        <span className={s.cellText}>{shownText}</span>
                        {c.reason !== null && c.verdict === 'declined' ? (
                          <em className={s.reason}>{c.reason}</em>
                        ) : null}
                      </li>
                    )
                  })}
                </ol>
              ) : (
                <div className={s.notYet}>not yet reached</div>
              )}
            </div>
          )
        })}
      </div>
      {run.answer_md === null || !ended ? null : (
        <div className={s.answer}>
          <div className="label">
            Answer · {run.agreement ?? run.status} · {callTag(run.id)}
          </div>
          <AnswerText md={run.answer_md} />
        </div>
      )}
    </section>
  )
}

function RouterWindow({ r }: { r: RouterView }): ReactElement {
  const t = routerTable(r)
  return (
    <section className={s.router} aria-label="Model router">
      <div className={s.pipeHead}>
        {`MODEL ROUTER · ${r.mode.toUpperCase()} · SCORE PER MODEL AND TASK KIND · "TOO FEW" UNDER ${String(r.min_trials)} OBSERVATIONS`}
      </div>
      {t.rows.length === 0 ? (
        <p className={s.empty}>
          No Council has scored a model yet. Each answer of a Council run is one observation.
        </p>
      ) : (
        <table className={s.routerTable}>
          <thead>
            <tr>
              <th scope="col">Task kind</th>
              {t.models.map((m) => (
                <th key={m} scope="col">
                  {m.toUpperCase()}
                </th>
              ))}
              <th scope="col">Router picks</th>
            </tr>
          </thead>
          <tbody>
            {t.rows.map((row) => (
              <tr key={row.kind}>
                <th scope="row">{row.kind.replace('_', ' ')}</th>
                {row.cells.map((c, i) => (
                  <td
                    key={t.models[i] ?? i}
                    data-few={c !== null && c.score === null ? '' : undefined}
                    data-best={c !== null && c.model === row.best ? '' : undefined}
                  >
                    {c === null ? (
                      <span className={s.dim}>–</span>
                    ) : (
                      <>
                        <span className={s.score}>{c.score === null ? 'too few' : c.score.toFixed(2)}</span>
                        <span className={s.trials}>{`${String(c.trials)} obs.`}</span>
                      </>
                    )}
                  </td>
                ))}
                <td>
                  {row.best === null ? <span className={s.dim}>nobody yet</span> : row.best.toUpperCase()}
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      )}
    </section>
  )
}

export function CouncilTab(): ReactElement {
  const c = useAgents((st) => st.constellation)
  const runs = useAgents((st) => st.runs)
  const run = useAgents((st) => st.run)
  const router = useAgents((st) => st.router)
  const motion = useViz((st) => st.motion)
  useEffect(() => {
    void useAgents.getState().loadCouncil()
  }, [])
  useEffect(() => listenWhileOpen(['tool.call']), [])
  // a run still running is read again until it ends (its cells arrive while it runs)
  useEffect(() => {
    if (run === null || run.status !== 'running') return undefined
    const t = window.setTimeout(() => {
      void useAgents.getState().openRun(run.id)
    }, 500)
    return () => {
      window.clearTimeout(t)
    }
  }, [run])
  return (
    <div className={s.body}>
      <div className={s.councilTop}>
        {c === null ? (
          <div className={page.loadingText}>Loading…</div>
        ) : (
          <Orbit3D label="Constellation">
            <ConstellationView c={c} motion={motion} />
          </Orbit3D>
        )}
        {c === null ? null : <OpenCalls c={c} />}
      </div>
      <div className={s.runsBar}>
        <div className="label">Council runs</div>
        <div className={s.runs} role="group" aria-label="Council runs">
          {runs.map((r) => (
            <button
              key={r.id}
              type="button"
              className={s.runButton}
              aria-current={run?.id === r.id ? 'true' : undefined}
              onClick={() => {
                void useAgents.getState().openRun(r.id)
              }}
            >
              {callTag(r.id)} · {r.status.toUpperCase()} · {r.question}
            </button>
          ))}
          {runs.length === 0 ? (
            <p className={s.empty}>
              No council has run yet. Ask one with `cortex council "…"` or the MCP tool `council`.
            </p>
          ) : null}
        </div>
      </div>
      {run === null ? null : <Pipeline run={run} motion={motion} />}
      {router === null ? null : <RouterWindow r={router} />}
    </div>
  )
}
