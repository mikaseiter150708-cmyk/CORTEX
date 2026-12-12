// Lab → Studio (02 §6, 08 §5.22) as a page of zone C: the selection line "From: …", the seven tiles
// (160 × 96) each with its estimate, the yes of 02 §2.2 before a run, a loading line while it runs,
// then the output with every statement's source chip, and the list of outputs. Formats that belong to
// Notebooks and Learn (audio, mind map, quiz, cards) hand over there: "Open in Notebooks", cards wait
// in Learn → Review. Deep links: `#page=studio&q=<search>&run=<format>&out=<std_…>`.
import { Orbit3D } from '../canvas/orbit/Orbit3D'
import { useEffect, useState, type ReactElement } from 'react'
import { LabTabs } from '../agents/LabTabs'
import { useViz } from '../canvas/vizStore'
import page from '../ledger/ledger.module.css'
import { useNav } from '../lib/nav'
import { day } from '../lib/format'
import {
  Doc,
  MindMap,
  Quiz,
  footnotePlace,
  radial,
  placeLabels,
  dotRadius,
  splitMarkers,
  type Footnote,
  type Item,
} from '../notebooks/model'
import { useNotebooks } from '../notebooks/store'
import {
  CardsMade,
  Outline,
  Report,
  TILES,
  formatName,
  liveNote,
  ready,
  tileLine,
  type LiveRef,
  type Output,
} from './model'
import { useStudio } from './store'
import s from './studio.module.css'

declare global {
  interface Window {
    /** Film and screenshot hook (09 §12): the page's store. */
    __cortexStudio?: typeof useStudio
  }
}

const CANVAS_KEYS = new Set(['ArrowLeft', 'ArrowRight', 'ArrowUp', 'ArrowDown', '0', 'f', 'F', 't', 'T'])

/** A text with `[n]` chips; a chip of a forgotten source is drawn hollow and dashed. */
function Cited({
  text,
  refs,
  footnotes,
  live,
}: {
  text: string
  refs: readonly number[]
  footnotes: readonly Footnote[]
  live: readonly LiveRef[]
}): ReactElement {
  const known = footnotes.map((f) => f.n)
  const inline = refs.every((r) => text.includes(`[${String(r)}]`))
  const full = inline ? text : `${text} ${refs.map((r) => `[${String(r)}]`).join('')}`
  return (
    <>
      {splitMarkers(full, known).map((p, i) => {
        if ('text' in p) return <span key={String(i)}>{p.text}</span>
        const f = footnotes.find((x) => x.n === p.n)
        const l = liveNote(live, p.n)
        return (
          <button
            key={String(i)}
            type="button"
            className={s.chip}
            data-state={l?.state ?? 'live'}
            title={
              f === undefined
                ? undefined
                : `${f.quote} — ${footnotePlace(f)}${l?.note != null ? ` · ${l.note}` : ''}`
            }
            aria-label={`Source ${String(p.n)}${l?.note != null ? `, ${l.note}` : ''}`}
            onClick={() => {
              if (f !== undefined) useStudio.getState().setEvidence(f)
            }}
          >
            {p.n}
          </button>
        )
      })}
    </>
  )
}

function SelectionLine(): ReactElement {
  const sel = useStudio((st) => st.selection)
  const resolved = useStudio((st) => st.resolved)
  const spaces = useStudio((st) => st.spaces)
  useEffect(() => {
    const t = window.setTimeout(() => void useStudio.getState().resolve(), 250)
    return () => {
      window.clearTimeout(t)
    }
  }, [sel])
  const set = useStudio.getState().setSelection
  return (
    <div className={s.selection} aria-label="Selection">
      <span className="label">From</span>
      <select
        className={s.select}
        aria-label="Kind of selection"
        value={sel.kind}
        onChange={(e) => {
          const k = e.target.value
          if (k === 'space') set({ kind: 'space', spaceId: spaces[0]?.id ?? '' })
          else if (k === 'period') set({ kind: 'period', from: '', to: '' })
          else set({ kind: 'search', query: '' })
        }}
      >
        <option value="search">Search</option>
        <option value="space">Space</option>
        <option value="period">Period</option>
      </select>
      {sel.kind === 'search' ? (
        <input
          className={s.input}
          value={sel.query}
          placeholder="Words of the entries to use, e.g. sync server"
          aria-label="Search words"
          onChange={(e) => {
            set({ kind: 'search', query: e.target.value })
          }}
        />
      ) : sel.kind === 'space' ? (
        <select
          className={s.select}
          aria-label="Space"
          value={sel.spaceId}
          onChange={(e) => {
            set({ kind: 'space', spaceId: e.target.value })
          }}
        >
          {spaces.length === 0 ? <option value="">No spaces yet</option> : null}
          {spaces.map((x) => (
            <option key={x.id} value={x.id}>
              {x.name}
            </option>
          ))}
        </select>
      ) : (
        <>
          <input
            className={s.date}
            type="date"
            aria-label="From day"
            value={sel.from}
            onChange={(e) => {
              set({ ...sel, from: e.target.value })
            }}
          />
          <span className={s.dim}>to</span>
          <input
            className={s.date}
            type="date"
            aria-label="To day (not included)"
            value={sel.to}
            onChange={(e) => {
              set({ ...sel, to: e.target.value })
            }}
          />
        </>
      )}
      <span className={s.resolved} aria-live="polite">
        {!ready(sel)
          ? 'Choose what Studio reads.'
          : resolved === null
            ? 'Reading…'
            : `${resolved.label} · ${resolved.entries.toLocaleString('en-US')} ${resolved.entries === 1 ? 'entry' : 'entries'}`}
      </span>
      {resolved?.large != null ? <div className={s.large}>{resolved.large}</div> : null}
    </div>
  )
}

/** The value of an option as the select shows it (its first value when unset). */
function optionValue(v: unknown, vals: readonly (string | number)[]): string {
  return typeof v === 'string' || typeof v === 'number' ? String(v) : String(vals[0] ?? '')
}

function Options({ format }: { format: string }): ReactElement | null {
  const o = useStudio((st) => st.options[format] ?? {})
  const set = (k: string, v: unknown): void => {
    useStudio.getState().setOption(format, k, v)
  }
  const choose = (k: string, vals: readonly (string | number)[], label: string): ReactElement => (
    <label className={s.opt}>
      <span className={s.dim}>{label}</span>
      <select
        className={s.select}
        value={optionValue(o[k], vals)}
        onChange={(e) => {
          const v = e.target.value
          set(k, typeof vals[0] === 'number' ? Number(v) : v)
        }}
      >
        {vals.map((v) => (
          <option key={String(v)} value={String(v)}>
            {String(v)}
          </option>
        ))}
      </select>
    </label>
  )
  if (format === 'report') return choose('length', ['1 page', '3 pages', 'Full'], 'Length')
  if (format === 'outline') return choose('slides', [5, 8, 10, 15, 20, 25], 'Slides')
  if (format === 'quiz') return choose('count', [5, 10, 20, 50], 'Questions')
  if (format === 'cards') return choose('count', [10, 20, 50, 100, 200], 'Cards')
  if (format === 'audio')
    return (
      <>
        {choose('minutes', [3, 8, 15], 'Minutes')}
        {choose('voices', ['one', 'two'], 'Voices')}
      </>
    )
  return null
}

function Tiles(): ReactElement {
  const estimates = useStudio((st) => st.estimates)
  const confirming = useStudio((st) => st.confirming)
  const running = useStudio((st) => st.running)
  const sel = useStudio((st) => st.selection)
  const ok = ready(sel)
  const compact = useStudio((st) => st.current !== null)
  return (
    <div className={s.tiles} role="list" aria-label="Formats" data-compact={compact}>
      {TILES.map((t) => {
        const e = estimates[t.key]
        const blocked = e?.needs_model != null
        return (
          <div
            key={t.key}
            role="listitem"
            className={s.tile}
            data-blocked={blocked}
            data-running={running === t.key}
          >
            <button
              type="button"
              className={s.tileButton}
              disabled={!ok || running !== null}
              onClick={() => {
                if (blocked && t.key === 'audio') {
                  // like Notebooks: this Mac's own voice reads it, no model needed (critic G12)
                  void useStudio
                    .getState()
                    .readAloud()
                    .then((id) => {
                      if (id === null) return
                      void useNotebooks
                        .getState()
                        .open(id)
                        .then(() => useNotebooks.getState().make('audio'))
                      useNav.getState().setPage('notebooks')
                    })
                  return
                }
                void useStudio.getState().ask(t.key)
              }}
            >
              <span className={s.tileName}>{t.name}</span>
              <span className={s.tileHint}>{t.hint}</span>
              <span className={s.tileEst}>{ok ? tileLine(e, t.key) : ''}</span>
            </button>
            {running === t.key ? <span className={s.loading} aria-label="Running" /> : null}
            {confirming === t.key && e !== undefined ? (
              <div className={s.confirm} role="dialog" aria-label={`Run ${t.name}`}>
                <div className={s.confirmLine}>{e.line}</div>
                <div className={s.confirmOpts}>
                  <Options format={t.key} />
                </div>
                <div className={s.confirmActions}>
                  <button
                    type="button"
                    className={page.button}
                    onClick={() => {
                      void useStudio.getState().run(t.key)
                    }}
                  >
                    Run
                  </button>
                  <button
                    type="button"
                    className={page.ghost}
                    onClick={() => {
                      useStudio.getState().cancel()
                    }}
                  >
                    Cancel
                  </button>
                </div>
              </div>
            ) : null}
          </div>
        )
      })}
    </div>
  )
}

const SIZE = 520

function MindMapView({ m, live }: { m: MindMap; live: readonly LiveRef[] }): ReactElement {
  const motion = useViz((st) => st.motion)
  const placed = radial(m.root, SIZE)
  const where = placeLabels(placed, SIZE)
  const open = (refs: readonly number[]): void => {
    const f = m.footnotes.find((x) => x.n === refs[0])
    if (f !== undefined) useStudio.getState().setEvidence(f)
  }
  return (
    <div className={s.mindWrap}>
      <svg
        className={s.mind}
        data-motion={motion}
        viewBox={`0 0 ${String(SIZE)} ${String(SIZE)}`}
        role="group"
        aria-label={`Mind map of ${m.title}: ${String(m.nodes)} topics`}
      >
        {placed.map((p) =>
          p.parent === null ? null : (
            <line
              key={`l-${p.node.id}`}
              className={s.edge}
              x1={p.parent.x}
              y1={p.parent.y}
              x2={p.x}
              y2={p.y}
              style={{ animationDelay: `${String(p.depth * 120)}ms` }}
            />
          ),
        )}
        {placed.map((p, i) => {
          const l = where[i] ?? { x: p.x, y: p.y, anchor: 'middle' as const, r: dotRadius(p) }
          const gone = p.node.refs.some((n) => liveNote(live, n)?.state === 'forgotten')
          return (
            <g
              key={p.node.id}
              className={s.node}
              data-depth={p.depth}
              data-gone={gone}
              role="button"
              tabIndex={0}
              aria-label={`${p.node.label}: ${String(p.node.refs.length)} sources`}
              style={{ animationDelay: `${String(p.depth * 120 + i * 18)}ms` }}
              onClick={() => {
                open(p.node.refs)
              }}
              onKeyDown={(e) => {
                if (e.key === 'Enter' || e.key === ' ') {
                  e.preventDefault()
                  open(p.node.refs)
                }
              }}
            >
              <title>{p.node.label}</title>
              <circle cx={p.x} cy={p.y} r={l.r} />
              <text x={l.x} y={l.y} textAnchor={l.anchor}>
                {p.node.label}
              </text>
            </g>
          )
        })}
      </svg>
      <p className={s.quiet}>Click a topic to see where it comes from.</p>
    </div>
  )
}

function Lines({
  items,
  footnotes,
  live,
}: {
  items: readonly Item[]
  footnotes: readonly Footnote[]
  live: readonly LiveRef[]
}): ReactElement {
  return (
    <ul className={s.items}>
      {items.map((it, i) => (
        <li key={String(i)} className={it.refs.length === 0 ? s.plain : undefined}>
          {it.label !== undefined ? <span className={s.itemLabel}>{it.label}</span> : null}
          <Cited text={it.text} refs={it.refs} footnotes={footnotes} live={live} />
        </li>
      ))}
    </ul>
  )
}

function QuizView({ q, live }: { q: Quiz; live: readonly LiveRef[] }): ReactElement {
  const [answers, setAnswers] = useState<string[]>(() => q.questions.map(() => ''))
  const graded = useStudio((st) => st.quiz)
  return (
    <form
      className={s.quiz}
      onSubmit={(e) => {
        e.preventDefault()
        void useStudio.getState().grade(answers)
      }}
    >
      {q.questions.map((qq, i) => {
        const r = graded?.results.find((x) => x.i === qq.i)
        return (
          <fieldset
            key={String(qq.i)}
            className={s.question}
            data-graded={
              r === undefined
                ? undefined
                : r.answered === false || r.given.trim() === ''
                  ? 'blank'
                  : r.correct
                    ? 'right'
                    : 'wrong'
            }
          >
            <legend>
              {String(i + 1)}. {qq.prompt}
            </legend>
            {qq.kind === 'multiple_choice' ? (
              qq.options.map((o) => (
                <label key={o} className={s.option}>
                  <input
                    type="radio"
                    name={`q${String(qq.i)}`}
                    checked={(r?.given ?? answers[i]) === o}
                    disabled={r !== undefined}
                    onChange={() => {
                      setAnswers(answers.map((a, j) => (j === i ? o : a)))
                    }}
                  />
                  {o}
                </label>
              ))
            ) : (
              <input
                className={s.input}
                aria-label={`Answer ${String(i + 1)}`}
                value={r?.given ?? answers[i] ?? ''}
                readOnly={r !== undefined}
                onChange={(e) => {
                  setAnswers(answers.map((a, j) => (j === i ? e.target.value : a)))
                }}
              />
            )}
            {r === undefined ? null : (
              <div className={s.verdict}>
                <span className={s.verdictWord}>
                  {r.answered === false || r.given.trim() === ''
                    ? 'Not answered.'
                    : r.correct
                      ? 'Right.'
                      : 'Not quite.'}
                </span>{' '}
                {r.correct || r.answered === false || r.given.trim() === ''
                  ? null
                  : `You chose: ${r.given}. `}
                {r.correct ? null : `The record says: ${r.expected}.`}{' '}
                <Cited text="" refs={qq.refs} footnotes={q.footnotes} live={live} />
              </div>
            )}
          </fieldset>
        )
      })}
      <div className={s.quizFoot}>
        <button type="submit" className={page.button}>
          Check answers
        </button>
        {graded === null ? null : <span className={s.score}>{graded.summary}</span>}
      </div>
    </form>
  )
}

function Body({ o }: { o: Output }): ReactElement {
  const live = o.live
  if (o.format === 'report') {
    const r = Report.parse(o.body)
    return (
      <article className={s.report} data-length={r.length}>
        <p className={s.intro}>{r.intro}</p>
        {r.sections.map((sec) => (
          <section key={sec.key} aria-label={sec.heading}>
            <h2 className={s.h2}>{sec.heading}</h2>
            {sec.key === 'sources' ? (
              <ol className={s.sources}>
                {r.footnotes.map((f) => {
                  const l = liveNote(live, f.n)
                  return (
                    <li key={String(f.n)} data-state={l?.state ?? 'live'}>
                      <span className={s.fnNo}>{f.n}</span>
                      {l?.state === 'forgotten' ? (
                        <span className={s.tomb}>{l.note}</span>
                      ) : (
                        <>
                          <span className={s.fnQuote}>
                            {f.quote.startsWith('“') ? f.quote : `“${f.quote}”`}
                          </span>
                          <span className={s.fnPlace}>
                            {footnotePlace(f)}
                            {l?.note != null ? ` · ${l.note}` : ''}
                          </span>
                        </>
                      )}
                    </li>
                  )
                })}
              </ol>
            ) : (
              <Lines items={sec.items} footnotes={r.footnotes} live={live} />
            )}
          </section>
        ))}
        {o.fingerprint !== null ? (
          <footer className={s.sealed}>
            Sealed as an entry · fingerprint <span className={s.mono}>{o.fingerprint}</span>
          </footer>
        ) : null}
      </article>
    )
  }
  if (o.format === 'outline') {
    const x = Outline.parse(o.body)
    return (
      <ol className={s.slides}>
        {x.slides.map((sl, i) => (
          <li key={String(i)} className={s.slide}>
            <span className={s.slideNo}>{String(i + 1)}</span>
            <h3 className={s.slideTitle}>{sl.title}</h3>
            <ul className={s.bullets}>
              {sl.bullets.map((b, j) => (
                <li key={String(j)}>{b}</li>
              ))}
            </ul>
            {sl.notes.length > 0 ? (
              <div className={s.notes}>
                <span className={s.dim}>Notes</span>
                {sl.notes.map((n, j) => (
                  <p key={String(j)}>
                    <Cited text={n.text} refs={n.refs} footnotes={x.footnotes} live={live} />
                  </p>
                ))}
              </div>
            ) : null}
          </li>
        ))}
      </ol>
    )
  }
  if (o.format === 'mindmap')
    return (
      <Orbit3D label="Mind map">
        <MindMapView m={MindMap.parse(o.body)} live={live} />
      </Orbit3D>
    )
  if (o.format === 'timeline') {
    const d = Doc.parse(o.body)
    return (
      <article className={s.report}>
        {d.sections.map((sec) => (
          <section key={sec.heading}>
            <h2 className={s.h2}>{sec.heading}</h2>
            <Lines items={sec.items} footnotes={d.footnotes} live={live} />
          </section>
        ))}
      </article>
    )
  }
  if (o.format === 'quiz') return <QuizView key={o.id} q={Quiz.parse(o.body)} live={live} />
  if (o.format === 'cards') {
    const c = CardsMade.parse(o.body)
    return (
      <div className={s.cards}>
        <p className={s.lead}>{c.text}</p>
        <p className={s.quiet}>
          Nothing is studied before you accept it: each proposal carries its evidence quote and waits in Learn
          → Review.
          {c.dropped > 0 ? ` ${String(c.dropped)} candidates were dropped by the quality rules.` : ''}
        </p>
        <button
          type="button"
          className={page.button}
          onClick={() => {
            useNav.getState().setPage('learn')
          }}
        >
          Open Learn
        </button>
      </div>
    )
  }
  return <pre className={s.pre}>{JSON.stringify(o.body, null, 2)}</pre>
}

function printOutput(id: string): void {
  // the report as one printable page (A4 / Letter); "Save as PDF" is the system's print dialog
  const f = document.createElement('iframe')
  f.className = s.printFrame
  f.title = 'Print'
  f.src = `/api/studio/${encodeURIComponent(id)}/print`
  f.onload = () => {
    f.contentWindow?.print()
    window.setTimeout(() => {
      f.remove()
    }, 60_000)
  }
  document.body.appendChild(f)
}

function OutputPane(): ReactElement | null {
  const o = useStudio((st) => st.current)
  const testBuild = useNotebooks((st) => st.ai.testBuild)
  useEffect(() => {
    void useNotebooks.getState().loadAi()
  }, [])
  if (o === null) return null
  const gone = o.live.filter((l) => l.state === 'forgotten').length
  return (
    <section className={s.output} aria-label={o.title} data-format={o.format}>
      <header className={s.outHead}>
        <div>
          <div className="label">
            {formatName(o.format)} · version {String(o.version)} ·{' '}
            {o.mode === 'extractive'
              ? 'Extract — no model ran'
              : `Written by ${o.model ?? 'a model'}${testBuild ? ' (built-in model, test build)' : ''}`}
          </div>
          <h2 className={s.outTitle}>{o.title}</h2>
          <div className={s.outMeta}>
            {o.refs_count.toLocaleString('en-US')} entries · {String(o.live.length)} sources ·{' '}
            {day(o.created_at)}
            {o.dropped_statements > 0
              ? ` · ${String(o.dropped_statements)} statement${o.dropped_statements === 1 ? '' : 's'} dropped (no source)`
              : ''}
            {gone > 0 ? ` · ${String(gone)} source${gone === 1 ? '' : 's'} forgotten since` : ''}
          </div>
        </div>
        <div className={page.actions}>
          {o.format === 'report' || o.format === 'outline' ? (
            <button
              type="button"
              className={page.button}
              onClick={() => {
                printOutput(o.id)
              }}
            >
              Print / PDF
            </button>
          ) : null}
          {o.format === 'report' && o.record_id === null ? (
            <button
              type="button"
              className={page.button}
              title="Seal the report itself as an entry; its fingerprint goes into the footer"
              onClick={() => {
                void useStudio.getState().proof()
              }}
            >
              Attach proof
            </button>
          ) : null}
          <button
            type="button"
            className={page.button}
            title="Continue with these sources in Notebooks: chat, audio overview, quiz grading"
            onClick={() => {
              void useStudio
                .getState()
                .toNotebook()
                .then((id) => {
                  if (id === null) return
                  void useNotebooks.getState().open(id)
                  useNav.getState().setPage('notebooks')
                })
            }}
          >
            Open in Notebooks
          </button>
          <button
            type="button"
            className={page.ghost}
            onClick={() => {
              useStudio.getState().close()
            }}
          >
            Close
          </button>
        </div>
      </header>
      <Body o={o} />
    </section>
  )
}

function Evidence(): ReactElement | null {
  const f = useStudio((st) => st.evidence)
  const o = useStudio((st) => st.current)
  if (f === null) return null
  const l = o === null ? null : liveNote(o.live, f.n)
  return (
    <aside className={s.evidence} aria-label={`Source ${String(f.n)}`}>
      <div className={s.colHead}>
        <span className="label">Source {String(f.n)}</span>
        <button
          type="button"
          className={page.ghost}
          onClick={() => {
            useStudio.getState().setEvidence(null)
          }}
        >
          Close
        </button>
      </div>
      {l?.state === 'forgotten' ? (
        <div className={s.tombCard}>{l.note}</div>
      ) : (
        <>
          <blockquote className={s.quote}>{f.quote}</blockquote>
          <div className={s.fnPlace}>{footnotePlace(f)}</div>
          {f.speaker !== null ? (
            <div className={s.dim}>
              {f.speaker === 'user'
                ? 'You'
                : f.speaker === 'assistant'
                  ? 'Your AI'
                  : f.speaker === 'other'
                    ? 'Quoted (someone else’s words)'
                    : 'A tool'}
            </div>
          ) : null}
          {l?.note != null ? <div className={s.dim}>{l.note}</div> : null}
        </>
      )}
    </aside>
  )
}

function Outputs(): ReactElement {
  const outputs = useStudio((st) => st.outputs)
  const current = useStudio((st) => st.current)
  return (
    <aside className={s.list} aria-label="Outputs">
      <div className={s.colHead}>
        <span className="label">Results</span>
        <span className={s.count}>{String(outputs.length)}</span>
      </div>
      {outputs.length === 0 ? (
        <p className={s.quiet}>Nothing made yet. Choose a selection and a format.</p>
      ) : null}
      <ul className={s.outList}>
        {outputs.map((x) => (
          <li key={x.id} data-current={current?.id === x.id}>
            <button
              type="button"
              onClick={() => {
                void useStudio.getState().open(x.id)
              }}
            >
              <span className={s.outName}>{x.title}</span>
              <span className={s.outSub}>
                v{String(x.version)} · {String(x.sources)} sources · {day(x.created_at)}
              </span>
            </button>
          </li>
        ))}
      </ul>
    </aside>
  )
}

export function StudioPage(): ReactElement {
  const error = useStudio((st) => st.error)
  const notice = useStudio((st) => st.notice)
  const current = useStudio((st) => st.current)
  const evidence = useStudio((st) => st.evidence)

  useEffect(() => {
    window.__cortexStudio = useStudio
    void useStudio
      .getState()
      .load()
      .then(() => {
        const h = new URLSearchParams(window.location.hash.slice(1))
        const q = h.get('q')
        if (q !== null) useStudio.getState().setSelection({ kind: 'search', query: q })
        const out = h.get('out')
        if (out !== null) void useStudio.getState().open(out)
      })
    return () => {
      delete window.__cortexStudio
    }
  }, [])

  useEffect(() => {
    const guard = (e: KeyboardEvent): void => {
      if (e.metaKey || e.ctrlKey) return
      if (CANVAS_KEYS.has(e.key) || (e.altKey && /^Digit[1-6]$/.test(e.code))) e.stopPropagation()
    }
    document.addEventListener('keydown', guard)
    return () => {
      document.removeEventListener('keydown', guard)
    }
  }, [])

  return (
    <section className={page.page} aria-label="Lab, Studio" data-page="studio">
      <header className={page.head}>
        <div className={page.headText}>
          <div className="label">Lab / Studio</div>
          <h1 className={page.title}>Studio</h1>
        </div>
      </header>
      <LabTabs />
      <SelectionLine />
      {error !== null ? <div className={s.banner}>{error}</div> : null}
      {notice !== null ? <div className={s.banner}>{notice}</div> : null}
      <div className={s.body} data-evidence={evidence !== null}>
        <div className={s.center}>
          <Tiles />
          {current !== null ? <OutputPane /> : null}
        </div>
        <Outputs />
        <Evidence />
      </div>
    </section>
  )
}
