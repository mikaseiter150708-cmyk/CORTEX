// You → Lessons (08 §5.4) as a page of zone C (§4.6): head, filters, the lessons as cards or as a
// table, and the open lesson beside them. Loading, empty, error and narrow as §3.12 and §3.25 say.
import { YouTabs } from '../you/YouPage'
import { useEffect, type ReactElement } from 'react'
import { useStartFlow } from '../boot/flow'
import { Dropdown, type Option } from '../ledger/Dropdown'
import page from '../ledger/ledger.module.css'
import { subscribe } from '../lib/api'
import { day, sentenceCount } from '../lib/format'
import { useStore } from '../lib/store'
import { LessonDetailPane } from './LessonDetail'
import {
  confidenceWord,
  correctedLine,
  emptyText,
  isFiltered,
  severityWord,
  sourceLine,
  usage,
  type Lesson,
  type Severity,
  type SortKey,
  type StatusFilter,
} from './model'
import { useLessons } from './store'
import s from './lessons.module.css'

const STATUS: readonly (readonly [StatusFilter, string])[] = [
  ['all', 'All'],
  ['active', 'Active'],
  ['archived', 'Archived'],
]
const SEVERITIES: Option[] = [
  { value: 'all', label: 'All' },
  { value: 'critical', label: 'Critical' },
  { value: 'high', label: 'High' },
  { value: 'med', label: 'Med' },
  { value: 'low', label: 'Low' },
]
const SORTS: Option[] = [
  { value: 'last', label: 'Last corrected' },
  { value: 'severity', label: 'Severity' },
  { value: 'confidence', label: 'Confidence' },
  { value: 'corrected', label: 'Times corrected' },
  { value: 'triggered', label: 'Times used' },
  { value: 'violated', label: 'Times broken' },
  { value: 'rule', label: 'Rule, A to Z' },
]
const COLUMNS: readonly (readonly [string, SortKey | null, boolean])[] = [
  ['Rule', 'rule', false],
  ['Severity', 'severity', false],
  ['Confidence', 'confidence', true],
  ['Corrected', 'corrected', true],
  ['Triggered', 'triggered', true],
  ['Violated', 'violated', true],
  ['Last seen', 'last', false],
  ['Source', null, false],
  ['Status', null, false],
]

// keys the particle canvas behind a page listens for on the window (as on the Files page)
const CANVAS_KEYS = new Set(['ArrowLeft', 'ArrowRight', 'ArrowUp', 'ArrowDown', '0', 'f', 'F', 't', 'T'])

function Badge({ severity }: { severity: Severity }): ReactElement {
  return (
    <span className={s.badge} data-severity={severity}>
      {severityWord(severity)}
    </span>
  )
}

function Card({ l, selected }: { l: Lesson; selected: boolean }): ReactElement {
  const u = usage(l)
  return (
    <li>
      <button
        type="button"
        className={`${s.card} ${l.status === 'archived' ? s.archived : ''}`}
        data-severity={l.severity}
        aria-pressed={selected}
        onClick={() => {
          void useLessons.getState().select(selected ? null : l.id)
        }}
      >
        <span className={s.cardHead}>
          <Badge severity={l.severity} />
          {l.status === 'archived' ? <span className={s.tag}>ARCHIVED</span> : null}
          {!l.reviewed && l.status === 'active' ? <span className={`${s.tag} ${s.fresh}`}>NEW</span> : null}
          <span className={s.usage} title={u.title}>
            {u.text}
          </span>
        </span>
        <span className={s.rule}>{l.rule}</span>
        <span className={s.meta}>
          <span>
            {correctedLine(l)} · {confidenceWord(l)}
          </span>
          <span className={s.src}>{sourceLine(l)}</span>
        </span>
      </button>
    </li>
  )
}

function Table({ rows, selected }: { rows: Lesson[]; selected: string | null }): ReactElement {
  const sort = useLessons((st) => st.filter.sort)
  return (
    <div className={s.table} role="grid" aria-label="Lessons" aria-rowcount={rows.length + 1}>
      <div className={`${s.thead} label`} role="row">
        {COLUMNS.map(([name, key, num]) =>
          key === null ? (
            <span key={name} role="columnheader">
              {name}
            </span>
          ) : (
            <button
              key={name}
              type="button"
              role="columnheader"
              className={`label ${num ? s.num : ''}`}
              aria-sort={sort === key ? (key === 'rule' ? 'ascending' : 'descending') : 'none'}
              title={`Sort by ${name.toLowerCase()}`}
              onClick={() => {
                useLessons.getState().setFilter({ sort: key })
              }}
            >
              {name}
              {sort === key ? (key === 'rule' ? ' ▲' : ' ▼') : ''}
            </button>
          ),
        )}
      </div>
      {rows.map((l) => (
        <button
          key={l.id}
          type="button"
          role="row"
          className={`${s.row} ${l.status === 'archived' ? s.archived : ''}`}
          aria-selected={selected === l.id}
          onClick={() => {
            void useLessons.getState().select(selected === l.id ? null : l.id)
          }}
        >
          <span role="gridcell" title={l.rule}>
            {l.rule}
          </span>
          <span role="gridcell">
            <Badge severity={l.severity} />
          </span>
          <span role="gridcell" className={s.num}>
            {confidenceWord(l)}
          </span>
          <span role="gridcell" className={s.num}>
            {String(l.times_corrected)}×
          </span>
          <span role="gridcell" className={s.num}>
            {String(l.times_triggered)}×
          </span>
          <span role="gridcell" className={s.num}>
            {String(l.times_violated)}×
          </span>
          <span role="gridcell">{day(l.last_seen_at)}</span>
          <span role="gridcell" title={sourceLine(l)}>
            {l.clients.join(', ') || '–'}
          </span>
          <span role="gridcell" className={s.tag}>
            {l.status === 'archived' ? 'ARCHIVED' : 'ACTIVE'}
          </span>
        </button>
      ))}
    </div>
  )
}

function List(): ReactElement {
  const data = useLessons((st) => st.data)
  const loading = useLessons((st) => st.loading)
  const error = useLessons((st) => st.error)
  const filter = useLessons((st) => st.filter)
  const view = useLessons((st) => st.view)
  const selected = useLessons((st) => st.selected)
  if (data === null) {
    if (error !== null)
      return (
        <p className={s.note} role="alert">
          Could not load. {error}
          <button
            type="button"
            className={page.ghost}
            onClick={() => {
              void useLessons.getState().load()
            }}
          >
            Retry
          </button>
        </p>
      )
    return loading ? <div className={s.loadingLine} role="progressbar" aria-label="Loading lessons" /> : <></>
  }
  if (data.lessons.length === 0) return <p className={s.note}>{emptyText(filter, data.counts)}</p>
  return (
    <>
      {error !== null ? (
        <p className={`${page.notice} ${s.danger}`} role="alert">
          Could not refresh. {error}
        </p>
      ) : null}
      {view === 'table' ? (
        <Table rows={data.lessons} selected={selected} />
      ) : (
        <ul className={s.cards} aria-label="Lessons">
          {data.lessons.map((l) => (
            <Card key={l.id} l={l} selected={selected === l.id} />
          ))}
        </ul>
      )}
    </>
  )
}

export function LessonsPage(): ReactElement {
  const data = useLessons((st) => st.data)
  const filter = useLessons((st) => st.filter)
  const view = useLessons((st) => st.view)
  const selected = useLessons((st) => st.selected)
  const recordOpen = useStore((st) => st.selectedId !== null)
  const app = useStartFlow((st) => st.stage === 'app')

  useEffect(() => {
    if (!app) return undefined
    // `#page=lessons&lesson=<id>&view=table&status=all` (tests, screenshots)
    const h = new URLSearchParams(window.location.hash.slice(1))
    const st = useLessons.getState()
    if (h.get('view') === 'table') st.setView('table')
    const status = STATUS.find(([v]) => v === h.get('status'))?.[0]
    if (status !== undefined) st.setFilter({ status })
    else void st.load()
    const want = h.get('lesson')
    if (want !== null && st.selected === null) void st.select(want)
    if (h.has('static')) return undefined
    // the list follows the service: a lessons job that ends may have learned something
    let timer = 0
    const stop = subscribe((kind) => {
      if (kind !== 'job.done') return
      window.clearTimeout(timer)
      timer = window.setTimeout(() => void useLessons.getState().load(), 300)
    })
    return () => {
      window.clearTimeout(timer)
      stop()
    }
  }, [app])

  useEffect(() => {
    const guard = (e: KeyboardEvent): void => {
      if (e.metaKey || e.ctrlKey) return
      if (
        e.key === 'Escape' &&
        !(e.target instanceof HTMLInputElement || e.target instanceof HTMLTextAreaElement)
      )
        void useLessons.getState().select(null)
      if (CANVAS_KEYS.has(e.key) || (e.altKey && /^Digit[1-6]$/.test(e.code))) e.stopPropagation()
    }
    document.addEventListener('keydown', guard)
    return () => {
      document.removeEventListener('keydown', guard)
    }
  }, [])

  const scopes: Option[] = [
    { value: 'all', label: 'All' },
    { value: 'global', label: 'Everywhere' },
    ...(data?.projects ?? []).map((p) => ({ value: p.id, label: p.name, note: 'project' })),
    ...(data?.spaces ?? []).map((p) => ({ value: p.id, label: p.name, note: 'space' })),
  ]
  const scopeName = scopes.find((o) => o.value === filter.scope)?.label ?? 'All'
  const shown = data === null ? '–' : sentenceCount(data.total)
  const count =
    data === null
      ? '–'
      : isFiltered(filter)
        ? `${shown} of ${sentenceCount(data.counts[filter.status])} lessons`
        : `${shown} ${data.total === 1 ? 'lesson' : 'lessons'}`
  const fresh = data?.counts.new ?? 0

  return (
    <section
      className={`${page.page} ${recordOpen ? s.withDetail : ''}`}
      aria-label="You, Lessons"
      data-page="you"
    >
      <header className={page.head}>
        <div className={page.headText}>
          <div className="label">You / Lessons</div>
          <h1 className={page.title}>Lessons</h1>
        </div>
        <span className={page.lastVerify}>{fresh > 0 ? `${String(fresh)} new, not looked at yet` : ''}</span>
        <div className={page.actions}>
          <button
            type="button"
            className={page.button}
            disabled
            title="Writing a lesson by hand arrives in a later phase"
          >
            New lesson <span className={page.later}>later</span>
          </button>
        </div>
      </header>
      {/* You's tabs: Lessons, Memory, Recall Log (phase 4) */}
      <YouTabs />
      <div className={s.bar}>
        <div className={page.seg} role="tablist" aria-label="Status">
          {STATUS.map(([value, text]) => (
            <button
              key={value}
              type="button"
              role="tab"
              aria-selected={filter.status === value}
              onClick={() => {
                useLessons.getState().setFilter({ status: value })
              }}
            >
              {text}
              {data === null ? null : <span className={s.segCount}>{String(data.counts[value])}</span>}
            </button>
          ))}
        </div>
        <label className={s.check}>
          <input
            type="checkbox"
            checked={filter.violated}
            onChange={(e) => {
              useLessons.getState().setFilter({ violated: e.target.checked })
            }}
          />
          Violated in the last 7 days
        </label>
        <div className={page.seg} role="tablist" aria-label="Show as" style={{ marginLeft: 'auto' }}>
          {(['cards', 'table'] as const).map((v) => (
            <button
              key={v}
              type="button"
              role="tab"
              aria-selected={view === v}
              onClick={() => {
                useLessons.getState().setView(v)
              }}
            >
              {v === 'cards' ? 'Cards' : 'Table'}
            </button>
          ))}
        </div>
      </div>
      <div className={s.bar}>
        <Dropdown
          text={`Severity: ${SEVERITIES.find((o) => o.value === filter.severity)?.label ?? 'All'}`}
          label="Severity"
          value={filter.severity}
          options={SEVERITIES}
          onChange={(v) => {
            useLessons.getState().setFilter({ severity: v as Severity | 'all' })
          }}
        />
        <Dropdown
          text={`Applies: ${scopeName}`}
          label="Where the rule applies"
          value={filter.scope}
          options={scopes}
          onChange={(v) => {
            useLessons.getState().setFilter({ scope: v })
          }}
        />
        <Dropdown
          text={`Sort: ${SORTS.find((o) => o.value === filter.sort)?.label ?? ''}`}
          label="Sort"
          value={filter.sort}
          options={SORTS}
          onChange={(v) => {
            useLessons.getState().setFilter({ sort: v as SortKey })
          }}
        />
        <input
          className={s.find}
          type="search"
          aria-label="Find in lessons"
          placeholder="Find in lessons"
          spellCheck={false}
          value={filter.q}
          onChange={(e) => {
            useLessons.getState().setFilter({ q: e.target.value })
          }}
          onKeyDown={(e) => {
            if (e.key === 'Escape' && filter.q !== '') {
              e.stopPropagation()
              useLessons.getState().setFilter({ q: '' })
            }
          }}
        />
        <span className={s.count} aria-live="polite">
          {count}
        </span>
      </div>
      <div className={s.split}>
        <div className={s.list}>
          <List />
        </div>
        {selected !== null ? (
          <LessonDetailPane key={selected} spaces={data?.spaces ?? []} projects={data?.projects ?? []} />
        ) : null}
      </div>
    </section>
  )
}
