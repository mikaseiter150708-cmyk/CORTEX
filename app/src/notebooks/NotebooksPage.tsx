// Lab → Notebooks (15 B, 08 §5.22) as a page of zone C (§4.6): the head with the notebook's name, the
// Lab tab bar, then three columns — SOURCES (each with its switch: only activated sources answer),
// the chat (every statement with footnote chips that open the evidence) and STUDIO (the tiles and
// the saved outputs). An output opens over the chat; the evidence opens as a panel on the right.
// Deep links for screenshots and films: `#page=notebooks&nb=<id>&nbask=<question>&out=<output id>`.
import { LabTabs } from '../agents/LabTabs'
import { useEffect, useRef, useState, type SyntheticEvent, type ReactElement } from 'react'
import { Toggle } from '../design/Toggle'
import page from '../ledger/ledger.module.css'
import { day } from '../lib/format'
import { Cited } from './Cited'
import { footnotePlace, kindLabel, markSpan, savedOnce, shortDay, TILES, typeLabel } from './model'
import { OutputView } from './OutputView'
import { useNotebooks, type Turn } from './store'
import s from './notebooks.module.css'

declare global {
  interface Window {
    /** Film and screenshot hook (09 §12): the page's store. */
    __cortexNotebooks?: typeof useNotebooks
  }
}

// keys the particle canvas behind a page listens for on the window (as on the Lab page)
const CANVAS_KEYS = new Set(['ArrowLeft', 'ArrowRight', 'ArrowUp', 'ArrowDown', '0', 'f', 'F', 't', 'T'])

function SourcesColumn(): ReactElement {
  const nb = useNotebooks((st) => st.current)
  const candidates = useNotebooks((st) => st.candidates)
  const [q, setQ] = useState('')
  const [adding, setAdding] = useState(false)
  if (nb === null) return <aside className={s.sources} aria-label="Sources" />
  const on = nb.sources.filter((x) => x.enabled).length
  const inNb = new Set(nb.sources.map((x) => x.id))
  return (
    <aside className={s.sources} aria-label="Sources">
      <div className={s.colHead}>
        <span className="label">Sources</span>
        <span className={s.count}>
          {String(on)} of {String(nb.sources.length)} on
        </span>
      </div>
      <ul className={s.sourceList}>
        {nb.sources.map((src) => (
          <li key={src.id} className={s.source} data-on={src.enabled} data-missing={src.missing}>
            <Toggle
              label={src.label}
              checked={src.enabled}
              hint={src.enabled ? 'Answers come from this source' : 'Switched off: not read, not cited'}
              onChange={(v) => {
                void useNotebooks.getState().toggle(src.id, v)
              }}
            />
            <div className={s.sourceMeta}>
              {typeLabel(src.type)} · {src.date === undefined ? '' : `${shortDay(src.date)} · `}
              {src.missing ? 'not found' : `${String(src.units)} ${src.units === 1 ? 'item' : 'items'}`}
              <button
                type="button"
                className={s.remove}
                aria-label={`Take ${src.label} out of the notebook`}
                title="Take it out of the notebook (the record keeps it)"
                onClick={() => {
                  void useNotebooks.getState().dropSource(src.id)
                }}
              >
                ×
              </button>
            </div>
          </li>
        ))}
      </ul>
      {nb.sources.length === 0 ? (
        <p className={s.quiet}>Add conversations, notes or lessons to ask them.</p>
      ) : null}
      {adding ? (
        <div className={s.add}>
          <input
            className={s.input}
            value={q}
            placeholder="Find a conversation, note, lesson…"
            aria-label="Find a source"
            onChange={(e) => {
              setQ(e.target.value)
              void useNotebooks.getState().find(e.target.value)
            }}
          />
          <ul className={s.candidates}>
            {candidates
              .filter((c) => !inNb.has(c.id))
              .map((c) => (
                <li key={c.id}>
                  <button
                    type="button"
                    onClick={() => {
                      void useNotebooks.getState().addSource(c.id)
                    }}
                  >
                    <span className={s.candLabel}>{c.label}</span>
                    <span className={s.candMeta}>
                      {typeLabel(c.type)} · {c.detail}
                    </span>
                  </button>
                </li>
              ))}
          </ul>
        </div>
      ) : (
        <button
          type="button"
          className={page.button}
          onClick={() => {
            setAdding(true)
            void useNotebooks.getState().find('')
          }}
        >
          Add a source
        </button>
      )}
    </aside>
  )
}

function TurnView({ t }: { t: Turn }): ReactElement {
  const testBuild = useNotebooks((st) => st.ai.testBuild)
  return (
    <div className={s.turn}>
      <div className={s.question}>
        {t.atLine === null ? null : <span className={s.atLine}>at line {String(t.atLine + 1)} · </span>}
        {t.question}
      </div>
      {t.error !== null ? (
        <div className={s.error}>{t.error}</div>
      ) : t.answer === null ? (
        <div className={s.thinking} aria-live="polite">
          Reading the activated sources…
        </div>
      ) : (
        <div className={s.answer} data-found={t.answer.found} aria-live="polite">
          {t.answer.answer.split('\n').map((line, i) => (
            <p key={String(i)} className={line.startsWith('- ') ? s.quoteLine : s.lead}>
              <Cited
                text={line.startsWith('- ') ? line.slice(2) : line}
                footnotes={t.answer?.footnotes ?? []}
              />
            </p>
          ))}
          <div className={s.meta}>
            {t.answer.mode === 'extractive'
              ? 'No AI · quoted from your sources'
              : `Written by ${t.answer.model ?? 'a model'}${testBuild ? ' (built-in model, test build)' : ''}`}{' '}
            · {String(t.answer.passages_read)} items in {String(t.answer.sources_read)}{' '}
            {t.answer.sources_read === 1 ? 'source' : 'sources'}
          </div>
        </div>
      )}
    </div>
  )
}

function Chat(): ReactElement {
  const nb = useNotebooks((st) => st.current)
  const turns = useNotebooks((st) => st.turns)
  const [q, setQ] = useState('')
  const box = useRef<HTMLDivElement>(null)
  const last = turns[turns.length - 1]
  useEffect(() => {
    // the newest turn stays in view
    const el = box.current
    if (el !== null) el.scrollTop = el.scrollHeight
  }, [turns.length, last?.answer])
  const submit = (e: SyntheticEvent): void => {
    e.preventDefault()
    void useNotebooks.getState().ask(q)
    setQ('')
  }
  const suggested = last?.answer?.suggested ?? []
  return (
    <div className={s.chat}>
      <div className={s.turns} ref={box}>
        {turns.length === 0 ? (
          <p className={s.empty}>
            {nb === null
              ? 'Make a notebook to ask questions of a few chosen sources.'
              : 'Ask anything. Answers come only from the switched-on sources, every sentence with its source.'}
          </p>
        ) : (
          turns.map((t) => <TurnView key={t.key} t={t} />)
        )}
      </div>
      {suggested.length > 0 ? (
        <div className={s.suggested}>
          {suggested.map((x) => (
            <button
              key={x}
              type="button"
              className={s.suggestion}
              onClick={() => {
                void useNotebooks.getState().ask(x)
              }}
            >
              {x}
            </button>
          ))}
        </div>
      ) : null}
      <form className={s.askRow} onSubmit={submit}>
        <input
          className={s.ask}
          value={q}
          disabled={nb === null}
          placeholder="Ask only these sources"
          aria-label="Ask only these sources"
          onChange={(e) => {
            setQ(e.target.value)
          }}
        />
        <button type="submit" className={page.button} disabled={nb === null || q.trim() === ''}>
          Ask
        </button>
      </form>
    </div>
  )
}

function Studio(): ReactElement {
  const nb = useNotebooks((st) => st.current)
  const busy = useNotebooks((st) => st.busy)
  const view = useNotebooks((st) => st.view)
  const [pick, setPick] = useState<string[]>([])
  const ai = useNotebooks((st) => st.ai)
  if (nb === null) return <aside className={s.studio} aria-label="Studio" />
  const on = nb.sources.filter((x) => x.enabled && !x.missing)
  const comparing = pick.length > 0
  return (
    <aside className={s.studio} aria-label="Studio">
      <div className={s.colHead}>
        <span className="label">Studio</span>
        <span className={s.count}>
          {ai.onModel ? `Built-in model${ai.testBuild ? ' · test' : ''}` : 'No AI · rules'}
        </span>
      </div>
      <div className={s.tiles}>
        {TILES.map((t) => (
          <button
            key={t.kind}
            type="button"
            className={s.tile}
            title={t.hint}
            data-busy={busy === t.kind}
            disabled={busy !== null || on.length === 0 || (t.kind === 'compare' && on.length < 2)}
            onClick={() => {
              if (t.kind === 'compare') setPick(on.slice(0, 2).map((x) => x.id))
              else void useNotebooks.getState().make(t.kind)
            }}
          >
            <span className={s.tileName}>{t.label}</span>
            <span className={s.tileHint}>{busy === t.kind ? 'Making…' : t.hint}</span>
            {busy === t.kind ? <i className={s.loadLine} /> : null}
          </button>
        ))}
      </div>
      {comparing ? (
        <div className={s.compare} role="group" aria-label="Compare two sources">
          {[0, 1].map((i) => (
            <select
              key={i}
              className={s.select}
              aria-label={i === 0 ? 'First source' : 'Second source'}
              value={pick[i] ?? ''}
              onChange={(e) => {
                const next = [...pick]
                next[i] = e.target.value
                setPick(next)
              }}
            >
              {on.map((x) => (
                <option key={x.id} value={x.id}>
                  {x.label}
                </option>
              ))}
            </select>
          ))}
          <button
            type="button"
            className={page.button}
            disabled={pick[0] === pick[1]}
            onClick={() => {
              void useNotebooks.getState().make('compare', { a: pick[0], b: pick[1] })
              setPick([])
            }}
          >
            Compare
          </button>
        </div>
      ) : null}
      <div className={s.colHead}>
        <span className="label">Saved</span>
        <span className={s.count}>{String(nb.outputs.length)}</span>
      </div>
      <ul className={s.outputs}>
        {savedOnce(nb.outputs).map(({ o, count }) => (
          <li key={o.id}>
            <button
              type="button"
              aria-current={view.type === 'output' && view.output.id === o.id ? 'true' : undefined}
              onClick={() => {
                void useNotebooks.getState().show(o.id)
              }}
            >
              <span className={s.outKind}>{kindLabel(o.kind)}</span>
              <span className={s.outDate}>
                {count > 1 ? `${String(count)} versions · ` : ''}
                {day(o.created_at)}
              </span>
            </button>
          </li>
        ))}
      </ul>
    </aside>
  )
}

function EvidencePanel(): ReactElement | null {
  const ev = useNotebooks((st) => st.evidence)
  if (ev === null) return null
  const f = ev.footnote
  const parts = ev.unit === null ? null : markSpan(ev.unit.text, f.start_char, f.end_char)
  return (
    <aside className={s.evidence} aria-label={`Source ${String(f.n)}`}>
      <div className={s.colHead}>
        <span className="label">Source {String(f.n)}</span>
        <button
          type="button"
          className={page.ghost}
          aria-label="Close the source"
          onClick={() => {
            useNotebooks.getState().closeEvidence()
          }}
        >
          Close
        </button>
      </div>
      <div className={s.evPlace}>{footnotePlace(f)}</div>
      <div className={s.evMeta}>
        {typeLabel(f.source_type)}
        {f.speaker === 'user' ? ' · you wrote it' : f.speaker === 'assistant' ? ' · an AI wrote it' : ''}
      </div>
      {ev.error !== null ? <p className={s.error}>{ev.error}</p> : null}
      {parts === null ? (
        ev.error === null ? (
          <p className={s.quiet}>Opening…</p>
        ) : null
      ) : (
        <p className={s.evText}>
          {parts[0]}
          <mark>{parts[1]}</mark>
          {parts[2]}
        </p>
      )}
    </aside>
  )
}

export function NotebooksPage(): ReactElement {
  const list = useNotebooks((st) => st.list)
  const nb = useNotebooks((st) => st.current)
  const error = useNotebooks((st) => st.error)
  const view = useNotebooks((st) => st.view)
  const exported = useNotebooks((st) => st.exported)
  const evOpen = useNotebooks((st) => st.evidence !== null)
  const [naming, setNaming] = useState<'new' | 'rename' | null>(null)
  const [name, setName] = useState('')

  useEffect(() => {
    const h = new URLSearchParams(window.location.hash.slice(1))
    const st = useNotebooks.getState()
    void st.load().then(async () => {
      const id = h.get('nb')
      if (id !== null) await useNotebooks.getState().open(id)
      const out = h.get('out')
      if (out !== null) await useNotebooks.getState().show(out)
      const ask = h.get('nbask')
      if (ask !== null) await useNotebooks.getState().ask(ask)
    })
  }, [])

  useEffect(() => {
    window.__cortexNotebooks = useNotebooks
    return () => {
      delete window.__cortexNotebooks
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

  const submitName = (e: SyntheticEvent): void => {
    e.preventDefault()
    const t = name.trim()
    if (t === '') return
    if (naming === 'new') void useNotebooks.getState().create(t)
    else void useNotebooks.getState().rename(t)
    setNaming(null)
    setName('')
  }

  return (
    <section className={page.page} aria-label="Lab, Notebooks" data-page="notebooks">
      <header className={page.head}>
        <div className={page.headText}>
          <div className="label">Lab / Notebooks</div>
          {naming === null ? (
            <h1 className={page.title}>{nb?.title ?? 'Notebooks'}</h1>
          ) : (
            <form onSubmit={submitName} className={s.nameForm}>
              <input
                className={s.input}
                value={name}
                placeholder={naming === 'new' ? 'Name of the new notebook' : 'New name'}
                aria-label={naming === 'new' ? 'Name of the new notebook' : 'New name'}
                onChange={(e) => {
                  setName(e.target.value)
                }}
              />
            </form>
          )}
        </div>
        <div className={page.actions}>
          {list.length > 1 ? (
            <select
              className={s.select}
              aria-label="Open a notebook"
              value={nb?.id ?? ''}
              onChange={(e) => {
                void useNotebooks.getState().open(e.target.value)
              }}
            >
              {list.map((n) => (
                <option key={n.id} value={n.id}>
                  {n.title}
                </option>
              ))}
            </select>
          ) : null}
          <button
            type="button"
            className={page.button}
            onClick={() => {
              setNaming('new')
            }}
          >
            New notebook
          </button>
          {nb === null ? null : (
            <>
              <button
                type="button"
                className={page.button}
                onClick={() => {
                  setName(nb.title)
                  setNaming('rename')
                }}
              >
                Rename
              </button>
              <button
                type="button"
                className={page.button}
                title="A folder with one page and the data, in your record's exports folder. Nothing is uploaded."
                onClick={() => {
                  void useNotebooks.getState().exportFolder()
                }}
              >
                Export
              </button>
            </>
          )}
        </div>
      </header>
      <LabTabs />
      {error !== null ? <div className={s.banner}>{error}</div> : null}
      {exported !== null ? <div className={s.banner}>Exported to {exported}</div> : null}
      <div className={s.body} data-evidence={evOpen}>
        <SourcesColumn />
        <div className={s.center}>{view.type === 'none' ? <Chat /> : <OutputView />}</div>
        <Studio />
        <EvidencePanel />
      </div>
    </section>
  )
}
