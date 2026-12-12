// Navigator → Collections (02 §4, 08 §5.21): typed entities with their fields, filled from the record
// with evidence. Type list on the left with counts; filter syntax `type:Book status:reading
// rating>=4 author:"Ursula" -tag:essay since:2026-01-01`; views Table · Board · Calendar · Gallery ·
// List. A suggestion of the AI path is a grey ghost value with ✦ and its evidence: Enter accepts, ⌫
// rejects (remembered). A value set here is sealed; moving a card to another Board column too.
import { useEffect, useRef, useState, type KeyboardEvent, type ReactElement } from 'react'
import page from '../ledger/ledger.module.css'
import { NavigatorTabs } from '../spaces/NavigatorTabs'
import type { Cell, Field, Row } from '../superset/api'
import {
  boardField,
  calendarField,
  colourVar,
  columns,
  latestMonth,
  miniature,
  month,
  parseInput,
  ROW_H,
  short,
  VIEW_LABEL,
  VIEWS,
  windowOf,
  type View,
} from './model'
import { useCollections } from './store'
import s from './collections.module.css'

/** Focus the editor of a cell the person opened, once. */
function focusOnce(el: HTMLElement | null): void {
  if (el !== null && document.activeElement !== el) el.focus()
}

declare global {
  interface Window {
    __cortexCollections?: typeof useCollections
  }
}

function readHash(): void {
  const h = new URLSearchParams(window.location.hash.slice(1))
  if (h.get('page') !== 'collections') return
  const st = useCollections.getState()
  const type = h.get('type')
  const view = h.get('view')
  if (type !== null) useCollections.setState({ type })
  if (view !== null && (VIEWS as readonly string[]).includes(view)) st.setView(view as View)
  const q = h.get('q')
  if (q !== null) useCollections.setState({ q })
}

function CellView({ row, field }: { row: Row; field: Field }): ReactElement {
  const c: Cell | undefined = row.cells[field.key]
  const [editing, setEditing] = useState(false)
  const [text, setText] = useState('')
  const st = useCollections.getState()
  const editable = field.field_type !== 'rollup' && !field.storage.startsWith('column:')
  const ghost = c?.ghost ?? null
  const begin = (): void => {
    if (!editable) return
    setText(
      c === undefined || c.value === null
        ? ''
        : field.field_type === 'entity_ref'
          ? ''
          : c.display.replace(/\/\d+$/, ''),
    )
    setEditing(true)
  }
  const onKey = (e: KeyboardEvent<HTMLDivElement>): void => {
    if (editing) return
    if (e.key === 'Enter' && ghost !== null && (c === undefined || c.value === null)) {
      e.preventDefault()
      void st.accept(ghost.id)
    } else if (e.key === 'Backspace' && ghost !== null) {
      e.preventDefault()
      void st.reject(ghost.id)
    } else if (e.key === 'Enter') {
      e.preventDefault()
      begin()
    }
  }
  if (editing) {
    const done = (keep: boolean): void => {
      setEditing(false)
      if (keep) void st.set(row.id, field.key, parseInput(field, text))
    }
    return field.field_type === 'select' ? (
      <select
        className={s.edit}
        ref={focusOnce}
        aria-label={`${field.label} of ${row.name}`}
        value={text}
        onChange={(e) => {
          setEditing(false)
          void st.set(row.id, field.key, e.target.value === '' ? null : e.target.value)
        }}
        onBlur={() => {
          setEditing(false)
        }}
      >
        <option value="">(no value)</option>
        {field.choices.map((ch) => (
          <option key={ch} value={ch}>
            {ch}
          </option>
        ))}
      </select>
    ) : (
      <input
        className={s.edit}
        ref={focusOnce}
        aria-label={`${field.label} of ${row.name}`}
        value={text}
        placeholder={
          field.field_type === 'date'
            ? '2026-03-14 or next friday'
            : field.field_type === 'duration'
              ? '1h 20m'
              : ''
        }
        onChange={(e) => {
          setText(e.target.value)
        }}
        onKeyDown={(e) => {
          if (e.key === 'Enter') done(true)
          if (e.key === 'Escape') done(false)
        }}
        onBlur={() => {
          done(true)
        }}
      />
    )
  }
  const numeric = ['number', 'rating', 'duration', 'rollup'].includes(field.field_type)
  return (
    // a cell of the grid owns its keys (Enter edits or accepts, ⌫ rejects a suggestion)
    <div
      className={`${s.td} ${numeric ? s.num : ''}`}
      tabIndex={0}
      role="gridcell"
      aria-label={`${field.label}: ${c?.display ?? ''}${ghost === null ? '' : `, suggested ${ghost.display}`}`}
      onDoubleClick={begin}
      onKeyDown={onKey}
    >
      {c !== undefined && c.value !== null ? (
        <span
          className={c.source === 'ai' ? s.ai : undefined}
          title={
            c.source === 'ai'
              ? `Set by the AI path (${String(Math.round((c.confidence ?? 0) * 100))} %)`
              : undefined
          }
        >
          {c.display}
        </span>
      ) : null}
      {ghost !== null && (c === undefined || c.value === null) ? (
        <>
          <span className={s.ghost}>{ghost.display}</span>
          <span className={s.ghostMark} title="Suggested from your record: Enter accepts, ⌫ rejects">
            ✦ ?
          </span>
          {ghost.evidence[0] !== undefined ? (
            <span className={s.chip} title={ghost.evidence[0].quote}>
              {ghost.evidence.length} source{ghost.evidence.length === 1 ? '' : 's'}
            </span>
          ) : null}
        </>
      ) : null}
      {c?.has_history === true ? (
        <button
          type="button"
          className={s.hist}
          title="History of this value"
          aria-label={`History of ${field.label}`}
          onClick={() => {
            void st.openHistory(row.id, field.key, `${row.name} · ${field.label}`)
          }}
        >
          ↺
        </button>
      ) : null}
    </div>
  )
}

function TableView({ rows, fields }: { rows: Row[]; fields: Field[] }): ReactElement {
  const ref = useRef<HTMLDivElement>(null)
  const [scroll, setScroll] = useState({ top: 0, height: 800 })
  const sort = useCollections((st) => st.sort)
  const w = windowOf(scroll.top, scroll.height, rows.length, ROW_H)
  // a column holding a suggestion gets room for its ghost value, mark and chip (critic 8A C7)
  const ghostIn = new Set(
    fields.filter((f) => rows.some((r) => r.cells[f.key]?.ghost != null)).map((f) => f.key),
  )
  const template = `minmax(180px, 2fr) ${fields.map((f) => (ghostIn.has(f.key) ? 'minmax(200px, 1.4fr)' : f.field_type === 'rating' || f.field_type === 'rollup' || f.field_type === 'number' ? '90px' : 'minmax(110px, 1fr)')).join(' ')}`
  const head = (key: string, label: string): ReactElement => {
    const cur = sort[0]
    const desc = cur === `${key}:desc`
    const asc = cur === key || cur === `${key}:asc`
    return (
      <button
        key={key}
        type="button"
        role="columnheader"
        className={s.th}
        aria-sort={asc ? 'ascending' : desc ? 'descending' : 'none'}
        onClick={() => {
          void useCollections
            .getState()
            .setSort([asc ? `${key}:desc` : key, ...sort.filter((x) => !x.startsWith(key))].slice(0, 3))
        }}
      >
        {label}
        {asc ? ' ↑' : desc ? ' ↓' : ''}
      </button>
    )
  }
  return (
    <div
      ref={ref}
      className={s.view}
      role="grid"
      aria-rowcount={rows.length}
      onScroll={(e) => {
        setScroll({ top: e.currentTarget.scrollTop, height: e.currentTarget.clientHeight })
      }}
    >
      <div className={s.thead} style={{ gridTemplateColumns: template }} role="row">
        {head('name', 'Name')}
        {fields.map((f) => head(f.key, f.label))}
      </div>
      <div style={{ height: w.padTop }} />
      {rows.slice(w.from, w.to).map((r) => (
        <div key={r.id} className={s.tr} style={{ gridTemplateColumns: template }} role="row">
          <div className={`${s.td} ${s.name}`} role="rowheader" title={r.name}>
            {r.name}
          </div>
          {fields.map((f) => (
            <CellView key={f.key} row={r} field={f} />
          ))}
        </div>
      ))}
      <div style={{ height: w.padBottom }} />
      <Suggestions rows={rows} fields={fields} />
    </div>
  )
}

/** The open suggestions of this view, each with its evidence sentence (02 §4.4, critic 8A C10):
 *  what the value would be, where in the record it was read, accept or reject. */
function Suggestions({ rows, fields }: { rows: Row[]; fields: Field[] }): ReactElement | null {
  const st = useCollections.getState()
  const open = rows.flatMap((r) =>
    fields.flatMap((f) => {
      const c = r.cells[f.key]
      const g = c?.ghost ?? null
      return g !== null && (c === undefined || c.value === null) ? [{ r, f, g }] : []
    }),
  )
  if (open.length === 0) return null
  return (
    <section className={s.suggest} aria-label="Suggestions to check">
      <div className="label">Suggested from your record · {open.length} to check</div>
      {open.slice(0, 6).map(({ r, f, g }) => (
        <div key={g.id} className={s.suggestRow}>
          <div>
            <span className={s.name}>{r.name}</span> · {f.label} <span className={s.ghost}>{g.display}</span>{' '}
            <span className={s.ghostMark}>✦</span>
            {g.confidence === null ? null : (
              <span className={s.count}> {Math.round(g.confidence * 100)} % sure</span>
            )}
          </div>
          {g.evidence.slice(0, 1).map((e) => (
            <div key={e.record_id} className={s.quote}>
              “{e.quote}”{' '}
              <span className={s.count}>· entry of {new Date(e.at).toISOString().slice(0, 10)}</span>
            </div>
          ))}
          <div className={s.suggestActions}>
            <button
              type="button"
              className={page.ghost}
              onClick={() => {
                void st.accept(g.id)
              }}
            >
              Accept
            </button>
            <button
              type="button"
              className={page.ghost}
              onClick={() => {
                void st.reject(g.id)
              }}
            >
              Reject
            </button>
          </div>
        </div>
      ))}
    </section>
  )
}

function BoardView({ rows, fields }: { rows: Row[]; fields: Field[] }): ReactElement {
  const by = useCollections((st) => st.boardBy)
  const f = boardField(fields, by)
  const [over, setOver] = useState<string | null>(null)
  if (f === null) return <div className={s.empty}>A Board needs a field with options (select).</div>
  const cols = columns(rows, f)
  const others = fields.filter((x) => x.key !== f.key && x.field_type !== 'rollup').slice(0, 2)
  return (
    <div className={s.view}>
      <div className={s.board} role="list" aria-label={`Board by ${f.label}`}>
        {cols.map((c) => (
          // a column takes the cards dropped on it
          // eslint-disable-next-line jsx-a11y/no-noninteractive-element-interactions
          <div
            key={c.key}
            className={s.column}
            role="listitem"
            data-over={over === c.key}
            onDragOver={(e) => {
              e.preventDefault()
              setOver(c.key)
            }}
            onDragLeave={() => {
              setOver(null)
            }}
            onDrop={(e) => {
              e.preventDefault()
              setOver(null)
              const id = e.dataTransfer.getData('text/cortex-entity')
              const from = e.dataTransfer.getData('text/cortex-column')
              // a card moved within its column is no value (and no ledger entry)
              if (id !== '' && from !== c.key)
                void useCollections.getState().set(id, f.key, c.key === '' ? null : c.key)
            }}
          >
            <div className={s.columnHead}>
              <span className="label">{c.label}</span>
              <span className={s.count}>{c.rows.length}</span>
            </div>
            {c.rows.map((r) => (
              // a card is dragged to another column, or moved with ← / →
              <div
                key={r.id}
                className={s.card}
                draggable
                role="button"
                tabIndex={0}
                aria-label={`${r.name}, ${f.label} ${c.label}`}
                onDragStart={(e) => {
                  e.dataTransfer.setData('text/cortex-entity', r.id)
                  e.dataTransfer.setData('text/cortex-column', c.key)
                }}
                onKeyDown={(e) => {
                  // keyboard: ← / → moves the card one column
                  const i = cols.findIndex((x) => x.key === c.key)
                  const to =
                    e.key === 'ArrowRight' ? cols[i + 1] : e.key === 'ArrowLeft' ? cols[i - 1] : undefined
                  if (to !== undefined) {
                    e.preventDefault()
                    void useCollections.getState().set(r.id, f.key, to.key === '' ? null : to.key)
                  }
                }}
              >
                <div className={s.name}>{r.name}</div>
                {others.map((o) => {
                  const v = r.cells[o.key]
                  return v !== undefined && v.display !== '' ? (
                    <div key={o.key} className={s.cardMeta}>
                      {o.label}: {v.display}
                    </div>
                  ) : null
                })}
              </div>
            ))}
          </div>
        ))}
      </div>
    </div>
  )
}

function CalendarView({ rows, fields }: { rows: Row[]; fields: Field[] }): ReactElement {
  const f = calendarField(fields, null)
  // the month to open: the latest month that holds an entry, else this month (critic 8A C9)
  const [ym, setYm] = useState(
    () =>
      (f === null ? null : latestMonth(rows, f)) ?? { y: new Date().getFullYear(), m: new Date().getMonth() },
  )
  if (f === null) return <div className={s.empty}>A Calendar needs a date field.</div>
  const { weeks, undated } = month(rows, f, ym.y, ym.m)
  const title = new Date(Date.UTC(ym.y, ym.m, 1)).toLocaleString('en', {
    month: 'long',
    year: 'numeric',
    timeZone: 'UTC',
  })
  return (
    <div className={s.view}>
      <div className={s.bar}>
        <button
          type="button"
          className={page.ghost}
          aria-label="Month before"
          onClick={() => {
            setYm(ym.m === 0 ? { y: ym.y - 1, m: 11 } : { y: ym.y, m: ym.m - 1 })
          }}
        >
          ←
        </button>
        <span className="label">
          {title} · {f.label}
        </span>
        <button
          type="button"
          className={page.ghost}
          aria-label="Month after"
          onClick={() => {
            setYm(ym.m === 11 ? { y: ym.y + 1, m: 0 } : { y: ym.y, m: ym.m + 1 })
          }}
        >
          →
        </button>
      </div>
      <div className={s.calendar}>
        <div className={s.month} role="grid" aria-label={title}>
          {['Mon', 'Tue', 'Wed', 'Thu', 'Fri', 'Sat', 'Sun'].map((d) => (
            <div key={d} className={s.weekday} role="columnheader">
              {d}
            </div>
          ))}
          {weeks.flat().map((d) => (
            <div key={d.day} className={s.day} data-out={!d.inMonth} role="gridcell">
              <div className={s.dayNum}>{Number(d.day.slice(8))}</div>
              {d.rows.map((r) => (
                <span key={r.id} className={s.dayItem} title={r.name}>
                  {r.name}
                </span>
              ))}
            </div>
          ))}
        </div>
        <aside aria-label="No date">
          <div className="label">No date</div>
          {undated.map((r) => (
            <div key={r.id} className={s.dayItem}>
              {r.name}
            </div>
          ))}
        </aside>
      </div>
    </div>
  )
}

/** Gallery (02 §4.5): a tile per entry with its cover when it has one, else its type mark; below,
 *  the values that tell entries apart, and how often the record names it. The particle miniature
 *  is drawn only from real mentions (critic 8A C8: nine random dot fields that meant nothing). */
function GalleryView({
  rows,
  fields,
  color,
  mark,
}: {
  rows: Row[]
  fields: Field[]
  color: string
  mark: string
}): ReactElement {
  const shown = fields.filter((f) => f.field_type !== 'rollup').slice(0, 3)
  return (
    <div className={s.view}>
      <div className={s.gallery}>
        {rows.map((r) => (
          <figure key={r.id} className={s.tile} style={{ margin: 0 }}>
            {r.mentions > 0 ? (
              <svg viewBox="0 0 1 1" role="img" aria-label={`${r.name}: ${String(r.mentions)} mentions`}>
                {miniature(r.id, Math.min(48, 6 + r.mentions * 2)).map((p, i) => (
                  <circle key={i} cx={p.x} cy={p.y} r={p.r * 0.012} fill={colourVar(color)} />
                ))}
              </svg>
            ) : (
              <div className={s.tileMark} style={{ color: colourVar(color) }} aria-hidden>
                {mark}
              </div>
            )}
            <figcaption className={s.name}>{r.name}</figcaption>
            {shown.map((f) => {
              const v = r.cells[f.key]
              return v !== undefined && v.display !== '' ? (
                <div key={f.key} className={s.cardMeta}>
                  {f.label}: {v.display}
                </div>
              ) : null
            })}
            <div className={s.cardMeta}>
              {r.mentions === 0
                ? 'not named in the record yet'
                : `named ${String(r.mentions)}× in the record`}
            </div>
          </figure>
        ))}
      </div>
    </div>
  )
}

function ListView({ rows, fields }: { rows: Row[]; fields: Field[] }): ReactElement {
  const g = boardField(fields, null)
  const groups = g === null ? [{ key: '', label: '', rows }] : columns(rows, g)
  const shown = fields.filter((f) => f.field_type !== 'rollup').slice(0, 3)
  return (
    <div className={s.view}>
      {groups.map((grp) =>
        grp.rows.length === 0 ? null : (
          <div key={grp.key} className={s.listGroup}>
            {grp.label !== '' ? (
              <div className="label">{`${grp.label} · ${String(grp.rows.length)}`}</div>
            ) : null}
            {grp.rows.map((r) => (
              <div key={r.id} className={s.listRow}>
                <span className={s.name}>{r.name}</span>
                {shown.map((f) => (
                  <span key={f.key} className={s.count}>
                    {r.cells[f.key]?.display ?? ''}
                  </span>
                ))}
              </div>
            ))}
          </div>
        ),
      )}
    </div>
  )
}

export function CollectionsPage(): ReactElement {
  const types = useCollections((st) => st.types)
  const saved = useCollections((st) => st.saved)
  const type = useCollections((st) => st.type)
  const q = useCollections((st) => st.q)
  const view = useCollections((st) => st.view)
  const answer = useCollections((st) => st.answer)
  const loading = useCollections((st) => st.loading)
  const error = useCollections((st) => st.error)
  const toast = useCollections((st) => st.toast)
  const history = useCollections((st) => st.history)
  const [draft, setDraft] = useState(q)
  const [shownQ, setShownQ] = useState(q)
  // the field follows a query set elsewhere (a saved collection, the address)
  if (shownQ !== q) {
    setShownQ(q)
    setDraft(q)
  }
  const [adding, setAdding] = useState('')

  useEffect(() => {
    window.__cortexCollections = useCollections
    readHash()
    void useCollections.getState().load()
  }, [])
  useEffect(() => {
    if (toast === null) return
    const t = window.setTimeout(() => {
      useCollections.setState({ toast: null })
    }, 2600)
    return () => {
      window.clearTimeout(t)
    }
  }, [toast])

  const t = types.find((x) => x.key === type) ?? null
  const rows = answer?.rows ?? []
  const fields = answer?.columns ?? []
  const st = useCollections.getState()

  return (
    <section
      className={page.page}
      aria-label="Navigator, Collections"
      data-page="navigator"
      data-tab="collections"
    >
      <header className={page.head}>
        <div className={page.headText}>
          <div className="label">Navigator / Collections</div>
          <h1 className={page.title}>{t?.plural ?? 'Collections'}</h1>
        </div>
        <div className={page.actions}>
          <span className={s.add}>
            <input
              className={s.addInput}
              aria-label={`New ${t?.label ?? 'entry'}`}
              placeholder={`New ${t?.label.toLowerCase() ?? 'entry'}…`}
              value={adding}
              onChange={(e) => {
                setAdding(e.target.value)
              }}
              onKeyDown={(e) => {
                if (e.key === 'Enter' && adding.trim() !== '') {
                  void st.create(adding)
                  setAdding('')
                }
              }}
            />
          </span>
          <button
            type="button"
            className={page.button}
            disabled={t === null}
            title="Read the entries that mention them and suggest values with evidence"
            onClick={() => {
              void st.fill()
            }}
          >
            Fill from record
          </button>
          <button
            type="button"
            className={page.button}
            disabled={answer === null}
            onClick={() => {
              const name = `${t?.plural ?? 'Collection'}${q === '' ? '' : ` · ${q}`}`
              void st.saveView(name)
            }}
          >
            Save view
          </button>
          <button
            type="button"
            className={page.button}
            disabled={answer === null}
            title="Copy as CSV"
            onClick={() => {
              void st.exportAs('csv').then((text) => {
                if (text !== null)
                  void navigator.clipboard.writeText(text).then(
                    () => {
                      useCollections.setState({ toast: 'Copied as CSV' })
                    },
                    () => undefined,
                  )
              })
            }}
          >
            Copy CSV
          </button>
        </div>
      </header>
      <NavigatorTabs />
      <div className={s.body}>
        <nav className={s.side} aria-label="Types">
          <div className="label">Types</div>
          {types.map((x) => (
            <button
              key={x.key}
              type="button"
              className={s.type}
              aria-current={x.key === type}
              onClick={() => {
                void st.choose(x.key)
              }}
            >
              <span className={s.mark} style={{ background: colourVar(x.color) }} aria-hidden>
                {x.mark}
              </span>
              <span className={s.typeName}>{x.plural}</span>
              <span className={s.count} title={x.count.toLocaleString('en')}>
                {short(x.count)}
              </span>
            </button>
          ))}
          {saved.length > 0 ? (
            <>
              <div className={`label ${s.sideHead}`}>Saved</div>
              {saved.map((c) => (
                <button
                  key={c.id}
                  type="button"
                  className={s.type}
                  onClick={() => {
                    void st.openSaved(c)
                  }}
                >
                  <span className={s.typeName}>{c.name}</span>
                  <span className={s.count}>{c.view}</span>
                </button>
              ))}
            </>
          ) : null}
        </nav>
        <div className={s.main}>
          <div className={s.bar}>
            <input
              className={s.filter}
              aria-label="Filter"
              placeholder="Filter, for example status:reading rating>=4"
              value={draft}
              spellCheck={false}
              onChange={(e) => {
                setDraft(e.target.value)
              }}
              onKeyDown={(e) => {
                if (e.key === 'Enter') void st.setQuery(draft)
                if (e.key === 'Escape') {
                  setDraft('')
                  void st.setQuery('')
                }
              }}
            />
            <div className={page.seg} role="tablist" aria-label="Layout">
              {VIEWS.map((v) => (
                <button
                  key={v}
                  type="button"
                  role="tab"
                  aria-selected={view === v}
                  onClick={() => {
                    st.setView(v)
                  }}
                >
                  {VIEW_LABEL[v]}
                </button>
              ))}
            </div>
            <span className={s.count} aria-live="polite">
              {answer === null ? '' : `${short(answer.total)} · ${String(answer.suggestions)} to check`}
            </span>
          </div>
          {error !== null ? (
            <div className={`${s.empty} ${s.error}`} role="alert">
              {error}
            </div>
          ) : answer === null ? (
            <div className={s.empty}>{loading ? 'Reading the record…' : ''}</div>
          ) : rows.length === 0 ? (
            <div className={s.empty}>
              {q === ''
                ? `No ${t?.plural.toLowerCase() ?? 'entries'} yet. Name one above, or let your AI find them in your record.`
                : 'Nothing matches this filter.'}
            </div>
          ) : view === 'table' ? (
            <TableView rows={rows} fields={fields} />
          ) : view === 'board' ? (
            <BoardView rows={rows} fields={fields} />
          ) : view === 'calendar' ? (
            <CalendarView rows={rows} fields={fields} />
          ) : view === 'gallery' ? (
            <GalleryView rows={rows} fields={fields} color={t?.color ?? 'palette:2'} mark={t?.mark ?? '·'} />
          ) : (
            <ListView rows={rows} fields={fields} />
          )}
        </div>
      </div>
      {history !== null ? (
        <div className={s.history} role="dialog" aria-label={`History of ${history.label}`}>
          <div className={s.bar}>
            <span className="label">{history.label}</span>
            <button
              type="button"
              className={page.ghost}
              style={{ marginLeft: 'auto' }}
              onClick={st.closeHistory}
            >
              Close
            </button>
          </div>
          {history.rows.map((h) => (
            <div key={h.id} className={s.histRow} data-current={h.current}>
              <div>
                {h.display === '' ? '(no value)' : h.display}{' '}
                <span className={s.count}>
                  {h.source === 'user' ? 'you' : h.source === 'ai' ? 'AI path' : h.source} · {h.status}
                  {h.valid_from === null
                    ? ''
                    : ` · from ${new Date(h.valid_from).toISOString().slice(0, 10)}`}
                  {h.valid_to === null ? '' : ` · to ${new Date(h.valid_to).toISOString().slice(0, 10)}`}
                </span>
              </div>
              {h.evidence.slice(0, 2).map((e) => (
                <div key={e.record_id} className={s.quote}>
                  “{e.quote}”
                </div>
              ))}
            </div>
          ))}
        </div>
      ) : null}
      {toast !== null ? (
        <div className={s.toast} role="status">
          {toast}
        </div>
      ) : null}
    </section>
  )
}
