// The Ledger table (08 §5.12, data table of §3.12): day separators with their block seal and the
// entries of each day in mono, virtualised over the whole ledger. Rows keep their place while their
// page loads, so nothing jumps.
import {
  memo,
  useCallback,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type KeyboardEvent,
  type ReactElement,
} from 'react'
import { Seal } from '../design/icons'
import type { LedgerDay, LedgerEntry } from '../lib/api'
import {
  authorLabel,
  blockSeal,
  claimedLabel,
  contentLabel,
  DAY_H,
  entrySealState,
  entrySealTitle,
  entryTop,
  layout,
  moveBy,
  opLabel,
  PAGE,
  ROW_H,
  rowIndex,
  sealedLabel,
  separatorText,
  shortHash,
  slotsBetween,
  tsv,
  utcLabel,
} from './model'
import { isFiltered, NO_FILTER, useLedger, type Place } from './store'
import s from './ledger.module.css'

// the last scroll request that was carried out (the store keeps the request for the Day menu)
let handledScroll = 0

const COLUMNS = ['Seq', 'Sealed', 'Claimed', 'Author', 'Op', 'Seal', 'Content', 'Hash'] as const
const HEAD_TITLES: Partial<Record<(typeof COLUMNS)[number], string>> = {
  Seq: 'Position in the sealed chain, newest first',
  Sealed: 'When CORTEX wrote the entry into the chain (local time)',
  Claimed: 'The date the source gives. = means the entry was sealed as it happened.',
  Seal: 'Full: sealed live, the time is proven. Hollow: imported, the date is only claimed.',
  Hash: 'Entry hash. Click to copy it in full.',
}

function DayRow({
  d,
  top,
  index,
  firstBad,
}: {
  d: LedgerDay
  top: number
  index: number
  firstBad: number | null
}): ReactElement {
  const seal = blockSeal(d, firstBad)
  return (
    <div className={s.dayRow} role="row" aria-rowindex={index} style={{ top }} data-day={d.day}>
      <div role="gridcell" aria-colspan={COLUMNS.length} className={s.dayCell}>
        <i className={s.ruleShort} />
        <span className="selectable">{separatorText(d)}</span>
        <span className={s.dayDot}>·</span>
        <Seal state={seal.state} size={8} title={seal.title} />
        <span className={s.dayWord} data-state={seal.state} title={seal.title}>
          {seal.word}
        </span>
        <i className={s.ruleLong} />
      </div>
    </div>
  )
}

const EntryRow = memo(function EntryRow({
  e,
  seq,
  top,
  index,
  day,
  at,
  stagger,
  selected,
  active,
  col,
  broken,
  flash,
}: {
  e: LedgerEntry | undefined
  /** Known before the row loads when no filter is set. */
  seq: number | null
  top: number
  index: number
  /** Place in the list: day block and row in it. */
  day: number
  at: number
  stagger: number
  selected: boolean
  active: boolean
  col: number
  broken: boolean
  flash: boolean
}): ReactElement {
  const [copied, setCopied] = useState(false)
  const cell = (i: number, extra = ''): string => `${extra} ${active && col === i ? s.cellActive : ''}`
  const id = (i: number): string | undefined => (active && col === i ? 'ledger-active-cell' : undefined)
  const pick = (i: number): void => {
    const st = useLedger.getState()
    st.setActive({ day, index: at }, i)
    if (e !== undefined) st.select(selected ? null : e)
  }
  if (e === undefined) {
    return (
      <div
        className={`${s.row} ${s.rowPending}`}
        role="row"
        aria-rowindex={index}
        style={{ top }}
        aria-busy="true"
      >
        <span role="gridcell" className={cell(0, s.seq)} id={id(0)}>
          {seq === null ? '' : String(seq)}
        </span>
      </div>
    )
  }
  const state = entrySealState(e, broken)
  const content = contentLabel(e)
  const copy = (): void => {
    void navigator.clipboard.writeText(e.hash).then(() => {
      setCopied(true)
      window.setTimeout(() => {
        setCopied(false)
      }, 1200)
    })
  }
  return (
    // the grid owns the keyboard (arrow keys, Enter, Space); a click does what Enter does
    // eslint-disable-next-line jsx-a11y/click-events-have-key-events
    <div
      className={`${s.row} ${broken ? s.rowBroken : ''} ${flash ? s.rowFlash : ''} ${stagger >= 0 ? s.rowIn : ''}`}
      role="row"
      tabIndex={-1}
      aria-rowindex={index}
      aria-selected={selected}
      style={stagger >= 0 ? { top, animationDelay: `calc(${String(stagger)} * var(--stagger))` } : { top }}
      data-seq={e.seq}
      onClick={(ev) => {
        const c = ev.target instanceof Element ? ev.target.closest('[data-col]') : null
        pick(c instanceof HTMLElement ? Number(c.dataset['col'] ?? 0) : 0)
      }}
    >
      <span role="gridcell" data-col={0} className={cell(0, s.seq)} id={id(0)}>
        {e.seq}
      </span>
      <span role="gridcell" data-col={1} className={cell(1)} id={id(1)} title={utcLabel(e.sealed_at)}>
        {sealedLabel(e.sealed_at)}
      </span>
      <span
        role="gridcell"
        data-col={2}
        className={cell(2)}
        id={id(2)}
        title={
          e.claimed_at === null
            ? 'Same as sealed'
            : `${utcLabel(e.claimed_at)} · claimed by the source, not proven`
        }
      >
        {e.claimed_at === null ? '=' : claimedLabel(e.claimed_at)}
      </span>
      <span role="gridcell" data-col={3} className={cell(3)} id={id(3)} title={authorLabel(e)}>
        {authorLabel(e)}
      </span>
      <span role="gridcell" data-col={4} className={cell(4)} id={id(4)}>
        {e.refers_to !== null && (e.op === 'amend' || e.op === 'outcome') ? (
          <>
            {e.op} →{' '}
            <button
              type="button"
              tabIndex={-1}
              className={s.ref}
              title={`Jump to #${String(e.refers_to)}`}
              onClick={(ev) => {
                ev.stopPropagation()
                if (e.refers_to !== null) void useLedger.getState().jumpTo(e.refers_to)
              }}
            >
              #{e.refers_to}
            </button>
          </>
        ) : (
          <span title={e.refers_to === null ? undefined : `Refers to #${String(e.refers_to)}`}>
            {opLabel(e)}
          </span>
        )}
      </span>
      <span role="gridcell" data-col={5} className={cell(5, s.sealCell)} id={id(5)}>
        <Seal state={state} size={12} title={entrySealTitle(e, state)} />
        <span className={s.sealWord} data-state={state}>
          {state}
        </span>
      </span>
      <span
        role="gridcell"
        data-col={6}
        className={cell(6, `${s.content} ${content.dim ? s.dim : ''} selectable`)}
        id={id(6)}
        dir="auto"
      >
        {content.text}
      </span>
      <span role="gridcell" data-col={7} className={cell(7, s.hash)} id={id(7)}>
        <button
          type="button"
          tabIndex={-1}
          title={copied ? 'Copied' : `${e.hash} · click to copy`}
          onClick={(ev) => {
            ev.stopPropagation()
            copy()
          }}
        >
          {copied ? 'copied' : shortHash(e.hash)}
        </button>
      </span>
    </div>
  )
})

export function LedgerTable(): ReactElement {
  const data = useLedger((st) => st.data)
  const load = useLedger((st) => st.load)
  const error = useLedger((st) => st.error)
  const filter = useLedger((st) => st.filter)
  const busy = useLedger((st) => st.busy)
  const active = useLedger((st) => st.active)
  const col = useLedger((st) => st.col)
  const selSeq = useLedger((st) => st.selSeq)
  const flashSeq = useLedger((st) => st.flashSeq)
  const scrollTo = useLedger((st) => st.scrollTo)

  const scroller = useRef<HTMLDivElement>(null)
  const [scrollTop, setScrollTop] = useState(0)
  const [viewH, setViewH] = useState(600)
  // the first rows fade in staggered (08 §3.25); after that rows appear at once
  const [fresh, setFresh] = useState(true)

  const days = useMemo(() => data?.days ?? [], [data])
  const l = useMemo(() => layout(days), [days])
  const filtered = isFiltered(filter)
  const broken = useMemo(() => new Set(data?.last_verify?.broken_seqs ?? []), [data])
  const firstBad = data?.last_verify?.first_bad_seq ?? null

  useLayoutEffect(() => {
    const el = scroller.current
    if (el === null) return undefined
    const measure = (): void => {
      setViewH(el.clientHeight)
    }
    measure()
    const ro = new ResizeObserver(measure)
    ro.observe(el)
    return () => {
      ro.disconnect()
    }
  }, [])

  const slots = useMemo(() => slotsBetween(l, scrollTop, scrollTop + viewH), [l, scrollTop, viewH])

  // ask for the pages the window shows; the tick re-renders when one arrives (the page maps are
  // mutated in place) and brings us back here for the next
  const tick = useLedger((st) => st.tick)
  useEffect(() => {
    const st = useLedger.getState()
    const seen = new Set<string>()
    for (const sl of slots) {
      if (sl.kind !== 'entry') continue
      const d = days[sl.day]
      if (d === undefined) continue
      const page = Math.floor(sl.index / PAGE)
      const key = `${d.day}|${String(page)}`
      if (seen.has(key)) continue
      seen.add(key)
      st.ensure(d.day, page)
    }
  }, [slots, days, tick])

  useEffect(() => {
    if (load !== 'ready' || !fresh) return undefined
    const t = window.setTimeout(() => {
      setFresh(false)
    }, 900)
    return () => {
      window.clearTimeout(t)
    }
  }, [load, fresh])

  const reveal = useCallback(
    (p: Place, center: boolean): void => {
      const el = scroller.current
      if (el === null) return
      if (p.index < 0) {
        el.scrollTop = l.tops[p.day] ?? 0
        return
      }
      const top = entryTop(l, p.day, p.index)
      if (center) el.scrollTop = Math.max(0, top - (el.clientHeight - ROW_H) / 2)
      // keep the day separator of the first row in view as well
      else if (top - (p.index === 0 ? DAY_H : 0) < el.scrollTop)
        el.scrollTop = top - (p.index === 0 ? DAY_H : 0)
      else if (top + ROW_H > el.scrollTop + el.clientHeight) el.scrollTop = top + ROW_H - el.clientHeight
    },
    [l],
  )

  // jump to a sequence number or a day: once per request, not again when the list reloads
  useLayoutEffect(() => {
    if (scrollTo === null || scrollTo.n === handledScroll || l.tops.length === 0) return
    handledScroll = scrollTo.n
    reveal(scrollTo, true)
  }, [scrollTo, reveal, l])

  const onKey = (e: KeyboardEvent<HTMLDivElement>): void => {
    // the store, not this render: two keys can arrive before the next paint
    const st = useLedger.getState()
    const { active, col, selSeq } = st
    if ((e.metaKey || e.ctrlKey) && e.key === 'c') {
      const sel = window.getSelection()
      if (sel !== null && !sel.isCollapsed) return // the reader copies the words they marked
      const row = active === null ? undefined : st.entryAt(active)
      if (row !== undefined) {
        e.preventDefault()
        void navigator.clipboard.writeText(tsv(row))
      }
      return
    }
    if (e.metaKey || e.ctrlKey || e.altKey) return
    const page = Math.max(1, Math.floor(viewH / ROW_H) - 1)
    let next: Place | null | undefined
    if (e.key === 'ArrowDown') next = moveBy(l, active, 1)
    else if (e.key === 'ArrowUp') next = moveBy(l, active, -1)
    else if (e.key === 'PageDown') next = moveBy(l, active, page)
    else if (e.key === 'PageUp') next = moveBy(l, active, -page)
    else if (e.key === 'Home') next = moveBy(l, null, 1)
    else if (e.key === 'End') next = moveBy(l, null, -1)
    else if (e.key === 'ArrowRight') st.setActive(active, Math.min(COLUMNS.length - 1, col + 1))
    else if (e.key === 'ArrowLeft') st.setActive(active, Math.max(0, col - 1))
    else if (e.key === 'Enter' || e.key === ' ') {
      const row = active === null ? undefined : st.entryAt(active)
      if (row !== undefined) st.select(e.key === ' ' && selSeq === row.seq ? null : row)
    } else if (e.key === 'Escape') {
      // the inspector's own Esc closes a record; an entry without a record is let go here
      if (st.selEntry !== null) st.select(null)
      return
    } else return
    e.preventDefault()
    e.stopPropagation()
    if (next !== undefined && next !== null) {
      st.setActive(next)
      reveal(next, false)
    }
  }

  const empty = load === 'ready' && days.length === 0
  const firstVisible = slots.find((sl) => sl.kind === 'entry')
  return (
    <div className={s.table}>
      <div className={`${s.thead} label`} role="presentation">
        {COLUMNS.map((c) => (
          <span key={c} className={c === 'Seq' ? s.seq : undefined} title={HEAD_TITLES[c]}>
            {c}
            {c === 'Seq' ? (
              <svg className={s.sortMark} width={6} height={6} viewBox="0 0 6 6" aria-hidden="true">
                <path d="M0.5 1.5L3 4.5L5.5 1.5" fill="none" stroke="currentColor" strokeWidth={1} />
              </svg>
            ) : null}
          </span>
        ))}
        <i className={load === 'loading' || busy > 0 ? s.loadingLine : undefined} />
      </div>
      <div
        ref={scroller}
        className={s.scroller}
        role="grid"
        tabIndex={0}
        aria-label="Ledger entries"
        aria-rowcount={l.count + 1}
        aria-colcount={COLUMNS.length}
        aria-busy={load === 'loading' || busy > 0}
        aria-activedescendant={active === null ? undefined : 'ledger-active-cell'}
        data-ledger-ready={load === 'ready' && busy === 0 ? '1' : '0'}
        onScroll={(e) => {
          setScrollTop(e.currentTarget.scrollTop)
        }}
        onKeyDown={onKey}
        onFocus={() => {
          // arriving by Tab: the first row in view is where the arrow keys start
          if (useLedger.getState().active === null && firstVisible?.kind === 'entry')
            useLedger.getState().setActive({ day: firstVisible.day, index: firstVisible.index })
        }}
      >
        {/* header for assistive technology: the visible one sits above the scroller so it never moves */}
        <div role="row" aria-rowindex={1} className="sr-only">
          {COLUMNS.map((c) => (
            <span key={c} role="columnheader" aria-sort={c === 'Seq' ? 'descending' : undefined}>
              {c}
            </span>
          ))}
        </div>
        {load === 'loading' && data === null ? <div className={s.loadingText}>Loading…</div> : null}
        {load === 'error' ? (
          <div className={s.notice} role="row">
            <span role="gridcell">Could not load. {error}</span>
            <button
              type="button"
              className={s.linkButton}
              onClick={() => {
                void useLedger.getState().reload()
              }}
            >
              Retry
            </button>
          </div>
        ) : empty ? (
          <div className={s.emptyState}>
            <p>
              {filtered ? 'No entries match these filters.' : 'Your ledger starts with your first entry.'}
            </p>
            {filtered ? (
              <button
                type="button"
                className={s.button}
                onClick={() => {
                  useLedger.getState().setFilter(NO_FILTER)
                }}
              >
                Show all entries
              </button>
            ) : null}
          </div>
        ) : (
          <div className={s.body} style={{ height: l.height }} role="presentation">
            {slots.map((sl) => {
              const d = days[sl.day]
              if (d === undefined) return null
              if (sl.kind === 'day')
                return (
                  <DayRow
                    key={`d${d.day}`}
                    d={d}
                    top={sl.top}
                    index={rowIndex(l, sl.day, -1)}
                    firstBad={firstBad}
                  />
                )
              const e = useLedger.getState().entryAt({ day: sl.day, index: sl.index })
              const seq = e?.seq ?? (filtered ? null : d.last_seq - sl.index)
              return (
                <EntryRow
                  key={`${d.day}|${String(sl.index)}`}
                  e={e}
                  seq={seq}
                  top={sl.top}
                  index={rowIndex(l, sl.day, sl.index)}
                  day={sl.day}
                  at={sl.index}
                  stagger={fresh ? Math.min(20, Math.max(0, Math.round((sl.top - scrollTop) / ROW_H))) : -1}
                  selected={seq !== null && seq === selSeq}
                  active={active !== null && active.day === sl.day && active.index === sl.index}
                  col={col}
                  broken={seq !== null && broken.has(seq)}
                  flash={seq !== null && seq === flashSeq}
                />
              )
            })}
            {data !== null && !data.has_content && !filtered ? (
              <p className={s.emptyBelow} style={{ top: l.height }}>
                Your ledger starts with your first entry.
              </p>
            ) : null}
          </div>
        )}
      </div>
    </div>
  )
}
