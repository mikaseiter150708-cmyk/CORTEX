// Lab → Research (02 §7, 08 §5.23) as a page of zone C: the question field "Ask with your record and the
// web" (H 44) with Quick/Deep and "Search the web" / "Only my record", the line of what would leave the
// Mac, then the answer on the left with a marker per sentence (KNOWN white, NEW green, CONTRADICTS in the
// lesson colour) and on the right the two source lists kept apart: FROM YOUR RECORD (white chips) and
// FROM THE WEB (dashed chips W1 with the domain). Deep links: `#page=research&q=<question>&run=<rsr_…>`.
import { useEffect, type ReactElement } from 'react'
import { LabTabs } from '../agents/LabTabs'
import page from '../ledger/ledger.module.css'
import { day } from '../lib/format'
import { badge, ownNumber, parts, previewLine, type Answer, type Sentence } from './model'
import { useNotebooks } from '../notebooks/store'
import { useResearch } from './store'
import s from './research.module.css'

declare global {
  interface Window {
    /** Film and screenshot hook (09 §12): the page's store. */
    __cortexResearch?: typeof useResearch
  }
}

const CANVAS_KEYS = new Set(['ArrowLeft', 'ArrowRight', 'ArrowUp', 'ArrowDown', '0', 'f', 'F', 't', 'T'])

function Line({ x, a }: { x: Sentence; a: Answer }): ReactElement {
  const p = parts(x)
  return (
    <li className={s.sentence} data-mark={x.mark}>
      <span className={s.badge}>{badge(x.mark)}</span>
      <span className={s.text}>
        {p.text}
        {p.own.map((id) => (
          <button
            key={id}
            type="button"
            className={s.ownChip}
            aria-label={`From your record, ${String(ownNumber(a.own, id))}`}
            onClick={() => {
              useResearch.getState().setFocus({ kind: 'own', id })
            }}
          >
            {String(ownNumber(a.own, id) || '•')}
          </button>
        ))}
        {p.web.map((n) => (
          <button
            key={n}
            type="button"
            className={s.webChip}
            aria-label={`From the web, W${String(n)}`}
            onClick={() => {
              useResearch.getState().setFocus({ kind: 'web', n })
            }}
          >
            ↗W{String(n)}
          </button>
        ))}
      </span>
      {x.against !== null ? (
        <div className={s.against}>
          <span className={s.againstKind}>
            {x.against.kind === 'dead_end' ? 'Your dead end' : 'Your decision'}
          </span>{' '}
          {x.against.title} — {x.against.reason}
        </div>
      ) : null}
    </li>
  )
}

function Sources({ a }: { a: Answer }): ReactElement {
  const focus = useResearch((st) => st.focus)
  return (
    <aside className={s.sources} aria-label="Sources">
      <section aria-label="From your record">
        <div className={s.colHead}>
          <span className="label">From your record</span>
          <span className={s.count}>{String(a.own.length)}</span>
        </div>
        {a.own.length === 0 ? <p className={s.quiet}>Nothing in your record about this yet.</p> : null}
        <ol className={s.list}>
          {a.own.map((o, i) => (
            <li key={o.id} data-focus={focus?.kind === 'own' && focus.id === o.id}>
              <span className={s.ownChip}>{String(i + 1)}</span>
              <div>
                <div className={s.quote}>{o.quote.startsWith('“') ? o.quote : `“${o.quote}”`}</div>
                <div className={s.place}>
                  {o.label} · {o.date}
                  {o.speaker === 'user' ? ' · you' : o.speaker === 'assistant' ? ' · your AI' : ''}
                </div>
              </div>
            </li>
          ))}
        </ol>
      </section>
      <section aria-label="From the web">
        <div className={s.colHead}>
          <span className="label">From the web</span>
          <span className={s.count}>{String(a.web.length)}</span>
        </div>
        {a.web.length === 0 ? (
          <p className={s.quiet}>{a.web_used ? 'No page matched.' : 'The web was not searched.'}</p>
        ) : null}
        <ol className={s.list}>
          {a.web.map((w) => (
            <li key={w.n} data-focus={focus?.kind === 'web' && focus.n === w.n}>
              <span className={s.webChip}>↗W{String(w.n)}</span>
              <div>
                <div className={s.webTitle}>{w.title}</div>
                <div className={s.place}>
                  {w.domain} · fetched {day(w.fetched_at)}
                </div>
                {w.quote !== '' ? <div className={s.quote}>“{w.quote}”</div> : null}
                <button
                  type="button"
                  className={page.ghost}
                  onClick={() => {
                    void useResearch.getState().keep(w.n)
                  }}
                >
                  Keep in Reader
                </button>
              </div>
            </li>
          ))}
        </ol>
      </section>
      {a.sent_queries.length > 0 ? (
        <section aria-label="What left this Mac" className={s.left}>
          <div className="label">What left this Mac</div>
          {a.sent_queries.map((q) => (
            <div key={q} className={s.mono}>
              search: “{q}” → {a.provider ?? ''}
            </div>
          ))}
        </section>
      ) : null}
    </aside>
  )
}

function AnswerView(): ReactElement | null {
  const run = useResearch((st) => st.run)
  const testBuild = useNotebooks((st) => st.ai.testBuild)
  useEffect(() => {
    void useNotebooks.getState().loadAi()
  }, [])
  if (run === null) return null
  const a = run.answer
  const contra = a.sentences.filter((x) => x.against !== null).length
  return (
    <div className={s.result}>
      <section className={s.answer} aria-label="Answer">
        <div className={s.colHead}>
          <span className="label">Answer</span>
          <span className={s.count}>
            {a.mode === 'extractive'
              ? 'Extract — no model ran · the sources’ own sentences'
              : `Written by ${a.model ?? 'a model'}${testBuild ? ' (built-in model, test build)' : ''}`}
            {contra > 0 ? ` · ${String(contra)} contradiction${contra === 1 ? '' : 's'}` : ''}
          </span>
        </div>
        {a.notice !== null ? (
          <div className={s.notice} data-code={a.code ?? ''}>
            {a.notice}
          </div>
        ) : null}
        {a.sentences.length === 0 ? <p className={s.quiet}>Nothing to say about this yet.</p> : null}
        <ul className={s.sentences}>
          {a.sentences.map((x, i) => (
            <Line key={String(i)} x={x} a={a} />
          ))}
        </ul>
        <div className={s.actions}>
          <button
            type="button"
            className={page.button}
            disabled={run.note_id !== null}
            onClick={() => {
              void useResearch.getState().saveNote()
            }}
          >
            {run.note_id === null ? 'Save as note' : 'Saved as note'}
          </button>
          {a.dropped > 0 ? (
            <span className={s.count}>
              {String(a.dropped)} sentence{a.dropped === 1 ? '' : 's'} without a source removed
            </span>
          ) : null}
        </div>
      </section>
      <Sources a={a} />
    </div>
  )
}

export function ResearchPage(): ReactElement {
  const question = useResearch((st) => st.question)
  const depth = useResearch((st) => st.depth)
  const web = useResearch((st) => st.web)
  const preview = useResearch((st) => st.preview)
  const running = useResearch((st) => st.running)
  const runs = useResearch((st) => st.runs)
  const error = useResearch((st) => st.error)
  const notice = useResearch((st) => st.notice)
  const run = useResearch((st) => st.run)

  useEffect(() => {
    window.__cortexResearch = useResearch
    void useResearch
      .getState()
      .load()
      .then(() => {
        const h = new URLSearchParams(window.location.hash.slice(1))
        const r = h.get('run')
        if (r !== null) void useResearch.getState().open(r)
        const q = h.get('q')
        if (q !== null) useResearch.getState().setQuestion(q)
      })
    return () => {
      delete window.__cortexResearch
    }
  }, [])

  useEffect(() => {
    const t = window.setTimeout(() => void useResearch.getState().doPreview(), 300)
    return () => {
      window.clearTimeout(t)
    }
  }, [question])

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
    <section className={page.page} aria-label="Lab, Research" data-page="research">
      <header className={page.head}>
        <div className={page.headText}>
          <div className="label">Lab / Research</div>
          <h1 className={page.title}>Research</h1>
        </div>
      </header>
      <LabTabs />
      <form
        className={s.askRow}
        onSubmit={(e) => {
          e.preventDefault()
          void useResearch.getState().ask()
        }}
      >
        <input
          className={s.ask}
          value={question}
          placeholder="Ask with your record and the web"
          aria-label="Ask with your record and the web"
          onChange={(e) => {
            useResearch.getState().setQuestion(e.target.value)
          }}
        />
        <div className={page.seg} role="tablist" aria-label="Depth">
          {(['quick', 'deep'] as const).map((d) => (
            <button
              key={d}
              type="button"
              role="tab"
              aria-selected={depth === d}
              onClick={() => {
                useResearch.getState().setDepth(d)
              }}
            >
              {d === 'quick' ? 'Quick' : 'Deep'}
            </button>
          ))}
        </div>
        <div className={page.seg} role="tablist" aria-label="Where to look">
          {[true, false].map((w) => (
            <button
              key={String(w)}
              type="button"
              role="tab"
              aria-selected={web === w}
              onClick={() => {
                useResearch.getState().setWeb(w)
              }}
            >
              {w ? 'Search the web' : 'Only my record'}
            </button>
          ))}
        </div>
        <button type="submit" className={page.button} disabled={running || question.trim().length < 3}>
          {running ? 'Researching…' : 'Ask'}
        </button>
      </form>
      <div className={s.preview} aria-live="polite">
        {web && preview !== null ? (
          <>
            <span className="label">Leaves this Mac</span> {previewLine(preview)}
            {preview.removed.length > 0 ? ` · left out: ${preview.removed.join(', ')}` : ''}
          </>
        ) : !web ? (
          <>
            <span className="label">Only my record</span> Nothing leaves this Mac.
          </>
        ) : null}
      </div>
      {running ? <div className={s.loading} aria-label="Researching" /> : null}
      {error !== null ? <div className={s.banner}>{error}</div> : null}
      {notice !== null ? <div className={s.banner}>{notice}</div> : null}
      <div className={s.body}>
        {run === null ? (
          <div className={s.earlier}>
            <div className="label">Earlier questions</div>
            {runs.length === 0 ? (
              <p className={s.quiet}>
                Ask something. Your record answers first; the web only when you let it, and its pages stay
                apart.
              </p>
            ) : (
              <ul className={s.runs}>
                {runs.map((r) => (
                  <li key={r.id}>
                    <button
                      type="button"
                      onClick={() => {
                        void useResearch.getState().open(r.id)
                      }}
                    >
                      <span>{r.question}</span>
                      <span className={s.count}>
                        {day(r.created_at)} · {String(r.own)} own · {String(r.web)} web
                        {r.contradictions > 0 ? ` · ${String(r.contradictions)} contradict` : ''}
                      </span>
                    </button>
                  </li>
                ))}
              </ul>
            )}
          </div>
        ) : (
          <AnswerView />
        )}
      </div>
    </section>
  )
}
