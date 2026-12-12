// You (08 §4.3, §4.6) as a page of zone C: Looking back, Lessons, Preferences & Decisions, Memory,
// Recall Log. Built here: Memory (the Memory Inspector, §5.10) and Recall Log (§5.8); the others carry
// the LATER tag (D-021). Frame, tab bar, buttons and the dropdown come from the Files page.
import { Fragment, useEffect, useMemo, useRef, useState, type ReactElement } from 'react'
import { clientName, copyText } from '../ai/model'
import { Icon } from '../design/icons'
import { day, time } from '../lib/format'
import { useNav, type YouTab } from '../lib/nav'
import { Dropdown, type Option } from '../ledger/Dropdown'
import page from '../ledger/ledger.module.css'
import {
  GAVE_KEY,
  OVER_MS,
  RANGES,
  STATUS,
  axis,
  bar,
  blockParts,
  dayHead,
  dayKey,
  editable,
  factText,
  forgetText,
  listedFacts,
  gaveLong,
  gaveShort,
  summaryLine,
  typeLabel,
  validity,
  type Fact,
  type Item,
  type LogRow,
} from './model'
import { LookingBack } from '../alive/LookingBack'
import { useMemoryInspector, useRecallLog, type ForgetAnswer } from './store'
import { Modal } from '../spaces/Modal'
import s from './you.module.css'

const TABS: readonly (readonly [string, YouTab | null])[] = [
  ['Looking back', 'looking_back'],
  ['Lessons', 'lessons'],
  ['Preferences & Decisions', null],
  ['Memory', 'memory'],
  ['Recall Log', 'recall_log'],
]

const BADGE: Record<string, string> = {
  active: s.active,
  superseded: s.superseded,
  disputed: s.disputed,
  retracted: s.retracted,
}

// keys the particle canvas behind a page listens for (as on the Files page)
const CANVAS_KEYS = new Set(['ArrowLeft', 'ArrowRight', 'ArrowUp', 'ArrowDown', '0', 'f', 'F', 't', 'T'])

// ---------------- Recall Log ----------------

function Helpful({ r }: { r: LogRow }): ReactElement {
  return (
    <span className={s.helpful}>
      {[true, false].map((h) => (
        <button
          key={String(h)}
          type="button"
          className={s.toggle}
          aria-pressed={r.helpful === h}
          aria-label={h ? 'Helpful' : 'Not helpful'}
          title={h ? 'Helpful' : 'Not helpful'}
          onClick={(e) => {
            e.stopPropagation()
            void useRecallLog.getState().rate(r.id, h)
          }}
        >
          <svg width="12" height="12" viewBox="0 0 12 12" fill="none" aria-hidden="true">
            <path d={h ? 'M2.5 6.5l2.5 2.5l4.5-5.5' : 'M3 3l6 6M9 3l-6 6'} stroke="currentColor" />
          </svg>
        </button>
      ))}
    </span>
  )
}

function Block({ id }: { id: string }): ReactElement {
  const d = useRecallLog((st) => st.open[id])
  const wrap = useRef<HTMLDivElement>(null)
  const loaded = d !== undefined && d !== 'loading' && d !== 'error'
  useEffect(() => {
    // the whole block is shown, down to its closing tag; the page brings it into view
    const el = wrap.current
    if (loaded && el !== null && typeof el.scrollIntoView === 'function')
      el.scrollIntoView({ block: 'nearest' })
  }, [loaded])
  if (d === undefined) return <></>
  if (d === 'loading') return <div className={s.block}>Loading…</div>
  if (d === 'error')
    return (
      <div className={s.block} role="alert">
        The block could not be read.
      </div>
    )
  return (
    <div className={s.blockWrap} ref={wrap}>
      <pre className={`${s.block} selectable`} aria-label="What the AI was given">
        {d.text === ''
          ? 'Nothing was given.'
          : blockParts(d.text).map((p, i) =>
              p.mark ? (
                <span key={i} className={s.mark}>
                  {p.text}
                </span>
              ) : (
                p.text
              ),
            )}
      </pre>
      <button
        type="button"
        className={page.ghost}
        onClick={() => {
          copyText(d.text)
        }}
      >
        Copy
      </button>
    </div>
  )
}

function LogRowView({ r }: { r: LogRow }): ReactElement {
  const open = useRecallLog((st) => st.open[r.id] !== undefined)
  const over = r.latency_ms > OVER_MS
  return (
    <>
      <div
        className={`${s.row} ${open ? s.rowOpen : ''}`}
        role="row"
        aria-expanded={open}
        tabIndex={0}
        onClick={() => {
          void useRecallLog.getState().toggle(r.id)
        }}
        onKeyDown={(e) => {
          if (e.key === 'ArrowRight' || e.key === 'ArrowLeft' || e.key === 'Enter') {
            e.preventDefault()
            if ((e.key === 'ArrowRight') !== open || e.key === 'Enter')
              void useRecallLog.getState().toggle(r.id)
          }
        }}
      >
        <span role="cell" className={s.time} title={day(r.at)}>
          <Icon name={open ? 'chevronDown' : 'chevronRight'} />
          {time(r.at)}
        </span>
        <span role="cell" className={s.client}>
          {clientName(r.client)}
        </span>
        <span role="cell" className={s.query} title={r.query ?? r.task ?? ''} dir="auto">
          {r.query ?? r.task ?? '–'}
          <span className={s.tool}>{r.tool}</span>
        </span>
        <span
          role="cell"
          className={`${s.gave} ${s.tip}`}
          data-tip={gaveLong(r.gave)}
          aria-label={gaveLong(r.gave)}
        >
          {gaveShort(r.gave)}
        </span>
        <span role="cell" className={s.num}>
          {r.tokens.toLocaleString('en')}
        </span>
        <span
          role="cell"
          className={`${s.num} ${over ? `${s.over} ${s.tip}` : ''}`}
          data-tip={over ? `Over budget (${String(OVER_MS)} ms)` : undefined}
        >
          {r.latency_ms}
        </span>
        <span role="cell">
          <Helpful r={r} />
        </span>
      </div>
      {open ? <Block id={r.id} /> : null}
    </>
  )
}

function RecallLog(): ReactElement {
  const range = useRecallLog((st) => st.range)
  const client = useRecallLog((st) => st.client)
  const q = useRecallLog((st) => st.q)
  const data = useRecallLog((st) => st.page)
  const loading = useRecallLog((st) => st.loading)
  const error = useRecallLog((st) => st.error)
  useEffect(() => {
    void useRecallLog.getState().load()
  }, [])
  useEffect(() => {
    const t = window.setTimeout(() => void useRecallLog.getState().load(), 200)
    return () => {
      window.clearTimeout(t)
    }
  }, [q])
  const clients = useMemo<Option[]>(
    () => [
      { value: 'all', label: 'All clients' },
      ...(data?.clients ?? []).map((c) => ({ value: c, label: clientName(c) })),
    ],
    [data],
  )
  return (
    <>
      <div className={page.filters}>
        <Dropdown
          text={client === 'all' ? 'All clients' : clientName(client)}
          label="Client"
          value={client}
          options={clients}
          onChange={(v) => {
            useRecallLog.getState().setClient(v)
          }}
        />
        <div className={page.seg} role="tablist" aria-label="Time range">
          {RANGES.map(([r, label]) => (
            <button
              key={r}
              type="button"
              role="tab"
              aria-selected={range === r}
              onClick={() => {
                useRecallLog.getState().setRange(r)
              }}
            >
              {label}
            </button>
          ))}
        </div>
        <input
          className={s.searchQ}
          aria-label="Search queries"
          placeholder="Search queries"
          value={q}
          spellCheck={false}
          onChange={(e) => {
            useRecallLog.getState().setQ(e.target.value)
          }}
        />
      </div>
      <div className={s.body}>
        <p className={s.summary} aria-live="polite">
          {data === null ? (loading ? '' : '–') : summaryLine(data, range)}
        </p>
        {error !== null && data === null ? (
          <div className={s.state} role="alert">
            <p>The Recall Log could not be read. {error}</p>
            <button
              type="button"
              className={page.button}
              onClick={() => {
                void useRecallLog.getState().load()
              }}
            >
              Retry
            </button>
          </div>
        ) : data === null ? (
          <div className={s.state}>
            <i className={s.loadLine} />
          </div>
        ) : data.rows.length === 0 ? (
          <div className={s.state}>
            {data.clients.length === 0 ? (
              <>
                <p>No AI has read your record yet. Connect one in Set Up.</p>
                <button
                  type="button"
                  className={page.button}
                  onClick={() => {
                    useNav.getState().setPage('setup')
                  }}
                >
                  Open Set Up
                </button>
              </>
            ) : (
              <p>No reads in this range. Try a longer one.</p>
            )}
          </div>
        ) : (
          <div className={s.table} role="grid" aria-label="Recall log">
            <div className={`${s.row} ${s.thead} label`} role="row">
              <span role="columnheader">Time</span>
              <span role="columnheader">Client</span>
              <span role="columnheader">Query / task</span>
              <span role="columnheader" title={GAVE_KEY}>
                Gave
              </span>
              <span role="columnheader" className={s.num}>
                Tokens
              </span>
              <span role="columnheader" className={s.num} title={`Over ${String(OVER_MS)} ms: over budget`}>
                Ms
              </span>
              <span role="columnheader">Helpful</span>
            </div>
            {data.rows.map((r, i) => {
              // a range longer than today shows where each day begins (08 §5.8: TIME is HH:mm)
              const prev = data.rows[i - 1]
              const newDay = range !== 'today' && (prev === undefined || dayKey(prev.at) !== dayKey(r.at))
              return (
                <Fragment key={r.id}>
                  {newDay ? (
                    <div className={`label ${s.dayRow}`} role="row">
                      <span role="cell">{dayHead(r.at)}</span>
                    </div>
                  ) : null}
                  <LogRowView r={r} />
                </Fragment>
              )
            })}
            {data.more ? (
              <button
                type="button"
                className={`${page.ghost} ${s.more}`}
                onClick={() => {
                  void useRecallLog.getState().more()
                }}
              >
                Show older reads
              </button>
            ) : null}
          </div>
        )}
      </div>
    </>
  )
}

// ---------------- Memory Inspector ----------------

function Picker(): ReactElement {
  const entities = useMemoryInspector((st) => st.entities)
  const chosen = useMemoryInspector((st) => st.chosen)
  const data = useMemoryInspector((st) => st.data)
  const [text, setText] = useState('')
  const [open, setOpen] = useState(false)
  const box = useRef<HTMLDivElement>(null)
  useEffect(() => {
    const t = window.setTimeout(() => void useMemoryInspector.getState().search(text), 150)
    return () => {
      window.clearTimeout(t)
    }
  }, [text])
  useEffect(() => {
    if (!open) return undefined
    const away = (e: MouseEvent): void => {
      if (e.target instanceof Node && box.current?.contains(e.target) !== true) setOpen(false)
    }
    window.addEventListener('mousedown', away)
    return () => {
      window.removeEventListener('mousedown', away)
    }
  }, [open])
  const current = data?.entity ?? entities.find((e) => e.id === chosen)
  return (
    <div className={s.pickRow}>
      <span className={s.ask}>What does the AI know about</span>
      <div className={s.picker} ref={box}>
        <input
          role="combobox"
          aria-expanded={open}
          aria-controls="entity-list"
          aria-label="Person, project, tool or idea"
          placeholder={current?.name ?? 'Choose…'}
          value={text}
          spellCheck={false}
          onFocus={() => {
            setOpen(true)
          }}
          onChange={(e) => {
            setText(e.target.value)
            setOpen(true)
          }}
          onKeyDown={(e) => {
            if (e.key === 'Escape') {
              e.stopPropagation()
              setOpen(false)
            }
            if (e.key === 'Enter' && entities[0] !== undefined) {
              void useMemoryInspector.getState().choose(entities[0].id)
              setText('')
              setOpen(false)
            }
          }}
        />
        <span className={s.pickChevron} aria-hidden="true">
          <Icon name="chevronDown" />
        </span>
        {open ? (
          <div className={s.pickList} id="entity-list" role="listbox">
            {entities.length === 0 ? <div className={s.pickEmpty}>Nothing by that name.</div> : null}
            {entities.map((e) => (
              <div
                key={e.id}
                role="option"
                tabIndex={-1}
                aria-selected={e.id === chosen}
                onMouseDown={(ev) => {
                  ev.preventDefault()
                  void useMemoryInspector.getState().choose(e.id)
                  setText('')
                  setOpen(false)
                }}
              >
                <span>{e.name}</span>
                <span className={s.pickNote}>
                  {typeLabel(e.type)} · {e.mentions.toLocaleString('en')}
                </span>
              </div>
            ))}
          </div>
        ) : null}
      </div>
      {current !== undefined ? (
        <span className={s.entityMeta}>
          {typeLabel(current.type)} · {current.mentions.toLocaleString('en')}{' '}
          {current.mentions === 1 ? 'mention' : 'mentions'}
        </span>
      ) : null}
    </div>
  )
}

function List({ title, items, to }: { title: string; items: Item[]; to: string }): ReactElement {
  return (
    <section className={s.list}>
      <h2 className={`label ${s.sectionHead}`}>
        {title} · {items.length}
      </h2>
      {items.length === 0 ? (
        <p className={s.none}>None.</p>
      ) : (
        <ul>
          {items.slice(0, 8).map((i) => (
            <li key={i.id} title={`${to} · ${day(i.at)}`}>
              {i.severity !== undefined ? <span className={s.sev}>{i.severity.toUpperCase()}</span> : null}
              <span className={s.itemText} dir="auto">
                {i.title}
              </span>
              <span className={s.itemDay}>{day(i.at)}</span>
            </li>
          ))}
        </ul>
      )}
    </section>
  )
}

/** One fact (08 §5.10): text, validity, status, Edit inline and Forget (a modal), the validity bar. */
function FactRow({ f, ax }: { f: Fact; ax: ReturnType<typeof axis> }): ReactElement {
  const [editing, setEditing] = useState(false)
  const [draft, setDraft] = useState(f.object)
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState<string | null>(null)
  const [forget, setForget] = useState<ForgetAnswer | 'asking' | null>(null)
  const field = useRef<HTMLInputElement>(null)
  // the field takes the focus when Edit opens it (the Edit button's own click)
  useEffect(() => {
    if (editing) field.current?.focus()
  }, [editing])
  const b = bar(f, ax)
  const save = async (): Promise<void> => {
    if (draft.trim() === '' || draft.trim() === f.object) {
      setEditing(false)
      return
    }
    setBusy(true)
    const err = await useMemoryInspector.getState().editFact(f.id, draft.trim())
    setBusy(false)
    if (err === null) setEditing(false)
    else setError(err)
  }
  const ask = async (): Promise<void> => {
    setForget('asking')
    try {
      setForget(await useMemoryInspector.getState().forgetFact(f.id, false))
    } catch (e) {
      setForget(null)
      setError(e instanceof Error ? e.message : 'Forget could not start.')
    }
  }
  return (
    <li className={s.fact} data-status={f.status} data-editing={editing || undefined}>
      {editing ? (
        <form
          className={s.factEdit}
          onSubmit={(e) => {
            e.preventDefault()
            void save()
          }}
        >
          <span className={s.factFixed}>
            {f.subject} – {f.predicate.replace(/_/g, ' ')}
            {f.negated ? ' not' : ''} –
          </span>
          <input
            className={s.factInput}
            value={draft}
            aria-label={`New value for ${factText(f)}`}
            disabled={busy}
            ref={field}
            onChange={(e) => {
              setDraft(e.target.value)
              setError(null)
            }}
            onKeyDown={(e) => {
              if (e.key === 'Escape') {
                e.stopPropagation()
                setEditing(false)
                setDraft(f.object)
              }
            }}
          />
        </form>
      ) : (
        <span className={s.factText} dir="auto">
          {factText(f)}
        </span>
      )}
      <span className={s.validity}>{editing ? 'a new fact, from today' : validity(f)}</span>
      <span className={`${s.badge} ${BADGE[f.status] ?? ''}`}>{STATUS[f.status] ?? f.status}</span>
      <span className={s.factActs}>
        {editing ? (
          <>
            <button type="button" className={page.ghost} disabled={busy} onClick={() => void save()}>
              Save
            </button>
            <button
              type="button"
              className={page.ghost}
              disabled={busy}
              onClick={() => {
                setEditing(false)
                setDraft(f.object)
                setError(null)
              }}
            >
              Cancel
            </button>
          </>
        ) : (
          <>
            {editable(f) ? (
              <button
                type="button"
                className={page.ghost}
                title="Write it as it is now: a new fact, this one stays as superseded"
                onClick={() => {
                  setDraft(f.object)
                  setEditing(true)
                }}
              >
                Edit
              </button>
            ) : null}
            {f.status !== 'retracted' ? (
              <button type="button" className={page.ghost} onClick={() => void ask()}>
                Forget
              </button>
            ) : null}
          </>
        )}
      </span>
      {editing || error !== null ? (
        <p className={s.factNote} role={error !== null ? 'alert' : undefined}>
          {error ?? 'Enter saves a new fact with these words; this one is kept as superseded. Esc cancels.'}
        </p>
      ) : null}
      <span className={s.track} aria-hidden="true">
        <i style={{ left: `${b.left.toFixed(2)}%`, width: `${b.width.toFixed(2)}%` }} />
      </span>
      {forget !== null && forget !== 'asking' ? (
        <Modal
          title="Forget this fact?"
          onClose={() => {
            setForget(null)
          }}
          actions={
            <>
              <button
                type="button"
                className={page.button}
                data-default
                onClick={() => {
                  setForget(null)
                }}
              >
                Cancel
              </button>
              <button
                type="button"
                className={`${page.button} ${s.dangerButton}`}
                onClick={() => {
                  setForget(null)
                  void useMemoryInspector.getState().forgetFact(f.id, true)
                }}
              >
                Forget
              </button>
            </>
          }
        >
          <p className={s.forgetFact}>{forget.fact}</p>
          <p className={page.modalText}>{forgetText(forget)}</p>
        </Modal>
      ) : null}
    </li>
  )
}

function Memory(): ReactElement {
  const data = useMemoryInspector((st) => st.data)
  const chosen = useMemoryInspector((st) => st.chosen)
  const loading = useMemoryInspector((st) => st.loading)
  const error = useMemoryInspector((st) => st.error)
  const all = useMemoryInspector((st) => st.all)
  const facts = useMemo(() => (data === null ? [] : listedFacts(data.facts, all)), [data, all])
  const [now] = useState(() => Date.now())
  const ax = useMemo(() => axis(data?.facts ?? [], now), [data, now])
  const empty =
    data !== null &&
    data.facts.length +
      data.notes.length +
      data.lessons.length +
      data.preferences.length +
      data.decisions.length +
      data.dead_ends.length ===
      0
  return (
    <div className={s.body}>
      <Picker />
      {chosen === null ? (
        <div className={s.state}>
          <p>Choose something to see what your AIs know about it.</p>
        </div>
      ) : error !== null ? (
        <div className={s.state} role="alert">
          <p>Memory could not be read. {error}</p>
          <button
            type="button"
            className={page.button}
            onClick={() => {
              void useMemoryInspector.getState().choose(chosen)
            }}
          >
            Retry
          </button>
        </div>
      ) : data === null ? (
        <div className={s.state}>{loading ? <i className={s.loadLine} /> : null}</div>
      ) : empty ? (
        <div className={s.state}>
          <p>Your AIs know nothing about {data.entity.name} yet.</p>
        </div>
      ) : (
        <>
          <section className={s.facts}>
            <div className={s.factsHead}>
              <h2
                className={`label ${s.sectionHead}`}
                title={all ? 'Every fact, also the ones that no longer hold' : 'Facts that hold now'}
              >
                Facts · {facts.length}
                {all ? null : <span className={s.headNote}> of {data.facts.length}</span>}
              </h2>
              <div className={page.seg} role="tablist" aria-label="Which facts">
                {[false, true].map((a) => (
                  <button
                    key={String(a)}
                    type="button"
                    role="tab"
                    aria-selected={all === a}
                    onClick={() => {
                      useMemoryInspector.getState().setAll(a)
                    }}
                  >
                    {a ? 'All' : 'Active'}
                  </button>
                ))}
              </div>
            </div>
            {facts.length === 0 ? (
              <p className={s.none}>No active facts. “All” shows the ones that no longer hold.</p>
            ) : (
              <ul className={s.factList}>
                {facts.map((f) => (
                  <FactRow key={f.id} f={f} ax={ax} />
                ))}
              </ul>
            )}
          </section>
          <div className={s.lists}>
            <List title="Notes" items={data.notes} to="Notes" />
            <List title="Lessons" items={data.lessons} to="You → Lessons" />
            <List title="Preferences" items={data.preferences} to="You → Preferences & Decisions" />
            <List title="Decisions" items={data.decisions} to="You → Preferences & Decisions" />
            <List title="Dead ends" items={data.dead_ends} to="Lab → Directions" />
          </div>
          <div className={s.given}>
            <span className="label">
              Given to <span className={s.keepCase}>AIs</span> · {data.given.count.toLocaleString('en')}× in{' '}
              {data.given.days} days
            </span>
            <button
              type="button"
              className={page.ghost}
              onClick={() => {
                useNav.getState().setYouTab('recall_log')
              }}
            >
              Open Recall Log
            </button>
          </div>
        </>
      )}
    </div>
  )
}

/** The tab bar of You (08 §4.6): also shown by the Lessons page of phase 3. */
export function YouTabs(): ReactElement {
  const tab = useNav((st) => st.youTab)
  return (
    <div className={page.tabs}>
      <div className={page.seg} role="tablist" aria-label="You">
        {TABS.map(([t, to]) => (
          <button
            key={t}
            type="button"
            role="tab"
            aria-selected={to === tab}
            disabled={to === null}
            title={to === null ? `${t} arrives in a later phase` : undefined}
            onClick={() => {
              if (to !== null) useNav.getState().setYouTab(to)
            }}
          >
            {t}
          </button>
        ))}
      </div>
    </div>
  )
}

export function YouPage({ detailOpen }: { detailOpen: boolean }): ReactElement {
  const tab = useNav((st) => st.youTab)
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
  const name = tab === 'memory' ? 'Memory' : tab === 'looking_back' ? 'Looking back' : 'Recall Log'
  return (
    <section
      className={`${page.page} ${detailOpen ? page.withDetail : ''}`}
      aria-label={`You, ${name}`}
      data-page="you"
      data-tab={tab}
    >
      <header className={page.head}>
        <div className={page.headText}>
          <div className="label">You / {name}</div>
          <h1 className={page.title}>{name}</h1>
        </div>
      </header>
      <YouTabs />
      {tab === 'memory' ? <Memory /> : tab === 'looking_back' ? <LookingBack /> : <RecallLog />}
    </section>
  )
}
