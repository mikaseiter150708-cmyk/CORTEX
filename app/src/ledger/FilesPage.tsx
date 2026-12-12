// Files → Ledger (08 §5.39, §5.12) as a page in zone C (§4.6): head with breadcrumb, title and
// actions, the tab bar of Files (only Ledger is built), the filter bar and the table.
import { useEffect, useMemo, useState, type ReactElement } from 'react'
import { claimedLabel, dayLabel, parseSeq, sealedLabel } from './model'
import { sentenceCount } from '../lib/format'
import { useNav, type FilesTab } from '../lib/nav'
import { useStore } from '../lib/store'
import { SourcesBody, SourcesHead } from '../hub/SourcesPage'
import { ReaderBody, ReaderHead } from '../reader/ReaderPage'
import { Dropdown, type Option } from './Dropdown'
import { LedgerTable } from './LedgerTable'
import { isFiltered, useLedger } from './store'
import { VerifyModal } from './VerifyModal'
import s from './ledger.module.css'

const TABS = ['Sources', 'Documents', 'Reader', 'Meetings', 'Screen Memory', 'Ledger'] as const
const BUILT: Partial<Record<(typeof TABS)[number], FilesTab>> = {
  Sources: 'sources',
  Reader: 'reader',
  Ledger: 'ledger',
}
const NAME: Record<FilesTab, string> = { sources: 'Sources', reader: 'Reader', ledger: 'Ledger' }

const AUTHORS: Option[] = [
  { value: 'all', label: 'All' },
  { value: 'human', label: 'Human' },
  { value: 'machine', label: 'Machine' },
  { value: 'quoted', label: 'Quoted' },
  { value: 'system', label: 'System' },
]
const OPS: Option[] = [
  { value: 'all', label: 'All' },
  { value: 'add', label: 'Add' },
  { value: 'amend', label: 'Amend' },
  { value: 'tombstone', label: 'Tombstone' },
  { value: 'outcome', label: 'Outcome' },
]

// keys the particle canvas behind a page listens for on the window (orbit, start view, focus,
// turning): while a page is open they must not move a canvas nobody sees
const CANVAS_KEYS = new Set(['ArrowLeft', 'ArrowRight', 'ArrowUp', 'ArrowDown', '0', 'f', 'F', 't', 'T'])

function Jump(): ReactElement {
  const [text, setText] = useState('')
  const [miss, setMiss] = useState<string | null>(null)
  return (
    <input
      className={`${s.jump} ${miss !== null ? s.jumpMiss : ''}`}
      aria-label="Jump to sequence number"
      aria-invalid={miss !== null}
      title={miss ?? 'Type a sequence number and press Return'}
      placeholder="Jump to #…"
      inputMode="numeric"
      spellCheck={false}
      value={text}
      onChange={(e) => {
        setText(e.target.value)
        setMiss(null)
      }}
      onKeyDown={(e) => {
        if (e.key === 'Escape' && text !== '') {
          e.stopPropagation()
          setText('')
          setMiss(null)
        }
        if (e.key !== 'Enter') return
        const seq = parseSeq(text)
        if (seq === null) {
          setMiss('A sequence number is a whole number, like 48211.')
          return
        }
        void useLedger
          .getState()
          .jumpTo(seq)
          .then((found) => {
            if (found) {
              setText('')
              document.querySelector<HTMLElement>('[role="grid"][aria-label="Ledger entries"]')?.focus()
            } else setMiss(`There is no entry #${String(seq)}.`)
          })
      }}
    />
  )
}

function LastVerify(): ReactElement | null {
  const v = useLedger((st) => st.data?.last_verify)
  if (v === undefined || v === null || v.at === null) return null
  const when = `${claimedLabel(v.at)} ${sealedLabel(v.at).slice(7, 12)}`
  if (v.result === 'broken')
    return (
      <span className={`${s.lastVerify} ${s.danger}`}>
        Chain broken{v.first_bad_seq === null ? '' : ` at #${String(v.first_bad_seq)}`} · checked {when}
      </span>
    )
  return (
    <span className={s.lastVerify}>
      Verified {when} · {v.result === 'ok' ? 'all green' : 'green, with notes'}
    </span>
  )
}

export function FilesPage({ detailOpen }: { detailOpen: boolean }): ReactElement {
  const tab = useNav((st) => st.filesTab)
  const data = useLedger((st) => st.data)
  const filter = useLedger((st) => st.filter)
  const verifyOpen = useLedger((st) => st.verifyOpen)
  const scrollTo = useLedger((st) => st.scrollTo)
  // the record grows while the page is open: a new head, a sealed or stamped block
  const head = useStore((st) => st.status?.head?.seq ?? null)
  const blocks = useStore((st) =>
    st.status === null
      ? null
      : `${String(st.status.counts.sealed_blocks)}|${st.status.last_block?.status ?? ''}`,
  )

  useEffect(() => {
    void useLedger.getState().reload()
  }, [head, blocks])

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

  const days = useMemo(() => data?.days ?? [], [data])
  const dayOptions = useMemo<Option[]>(
    () =>
      days.map((d) => ({
        value: d.day,
        label: dayLabel(d.day),
        note: d.verify === 'broken' ? 'broken' : d.seal,
      })),
    [days],
  )
  // the Day menu marks the block the last jump went to (or the newest)
  const shown = scrollTo?.day ?? 0
  const filtered = isFiltered(filter)
  const count =
    data === null
      ? '–'
      : filtered
        ? `${sentenceCount(data.matching)} of ${sentenceCount(data.total)} entries`
        : `${sentenceCount(data.total)} ${data.total === 1 ? 'entry' : 'entries'}`

  return (
    <section
      className={`${s.page} ${detailOpen ? s.withDetail : ''}`}
      aria-label={`Files, ${NAME[tab]}`}
      data-page="files"
      data-tab={tab}
    >
      <header className={s.head}>
        <div className={s.headText}>
          <div className="label">Files / {NAME[tab]}</div>
          <h1 className={s.title}>{NAME[tab]}</h1>
        </div>
        {tab === 'sources' ? (
          <SourcesHead />
        ) : tab === 'reader' ? (
          <ReaderHead />
        ) : (
          <>
            <LastVerify />
            <div className={s.actions}>
              <button
                type="button"
                className={s.button}
                onClick={() => {
                  useLedger.getState().setVerifyOpen(true)
                }}
              >
                Verify ledger
              </button>
              <button
                type="button"
                className={s.button}
                disabled
                title="Amend arrives with the Write editor in a later phase"
              >
                Amend… <span className={s.later}>later</span>
              </button>
            </div>
          </>
        )}
      </header>
      <div className={s.tabs}>
        <div className={s.seg} role="tablist" aria-label="Files">
          {TABS.map((t) => (
            <button
              key={t}
              type="button"
              role="tab"
              aria-selected={BUILT[t] === tab}
              disabled={BUILT[t] === undefined}
              title={BUILT[t] === undefined ? `${t} arrives in a later phase` : undefined}
              onClick={() => {
                const to = BUILT[t]
                if (to !== undefined) useNav.getState().setFilesTab(to)
              }}
            >
              {t}
            </button>
          ))}
        </div>
      </div>
      {tab === 'sources' ? (
        <SourcesBody />
      ) : tab === 'reader' ? (
        <ReaderBody />
      ) : (
        <>
          <div className={s.filters}>
            <Dropdown
              text="Day"
              label="Go to day"
              value={days[shown]?.day ?? null}
              options={dayOptions}
              disabled={days.length === 0}
              onChange={(v) => {
                const i = days.findIndex((d) => d.day === v)
                if (i >= 0) useLedger.getState().showDay(i)
              }}
            />
            <Dropdown
              text={`Author: ${AUTHORS.find((o) => o.value === filter.author)?.label ?? 'All'}`}
              label="Author"
              value={filter.author}
              options={AUTHORS}
              onChange={(v) => {
                useLedger.getState().setFilter({ author: v })
              }}
            />
            <Dropdown
              text={`Op: ${OPS.find((o) => o.value === filter.op)?.label ?? 'All'}`}
              label="Op"
              value={filter.op}
              options={OPS}
              onChange={(v) => {
                useLedger.getState().setFilter({ op: v })
              }}
            />
            <Jump />
            <span className={s.total} aria-live="polite">
              {count}
            </span>
          </div>
          <LedgerTable />
        </>
      )}
      {verifyOpen ? <VerifyModal /> : null}
    </section>
  )
}
