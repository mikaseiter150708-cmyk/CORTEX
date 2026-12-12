// Zone A (spec/08 §4.3): wordmark, "Ask or search" with the gradient line, navigation, folders,
// progress bars, mini brain, help text, Record Live line and the status line.
import { useAnat } from '../canvas/anatomy/anatStore'
import { SealStatus } from '../alive/AliveOverlay'
import { useEffect, useRef, useState, type ReactElement } from 'react'
import { useAi } from '../ai/store'
import { AuthorMark, Icon, Seal, type IconName } from '../design/icons'
import { NavCount } from '../inbox/NavCount'
import { LearnCount } from '../learn/LearnCount'
import { useNav, type Page } from '../lib/nav'
import { usePressure } from '../lib/pressure'
import { useStore } from '../lib/store'
import { useViz } from '../canvas/vizStore'
import { usePulse } from '../pulse/store'
import { progressText } from '../settings/builtin'
import { reportFrames } from '../settings/builtinFrames'
import { useActivity } from './Activity'
import { UpdateLine } from './UpdateLine'
import s from './shell.module.css'

const NAV: { label: string; icon: IconName; key: string; ready: boolean; page?: Page }[] = [
  { label: 'Brain', icon: 'brain', key: '⌘1', ready: true, page: 'brain' },
  { label: 'Navigator', icon: 'navigator', key: '⌘2', ready: true, page: 'navigator' },
  { label: 'Numbers', icon: 'numbers', key: '⌘3', ready: true, page: 'numbers' },
  // Pulse (12 §1, phase list) sits between Numbers and Timeline on ⌘5; You moves to ⌘0, the one digit
  // no other entry holds (D-097)
  { label: 'Pulse', icon: 'pulse', key: '⌘5', ready: true, page: 'pulse' },
  { label: 'Timeline', icon: 'timeline', key: '⌘4', ready: false },
  // You opens on Lessons, Lab on Directions, Review on the Inbox: the parts that are built (08 §5.4–5.6)
  { label: 'You', icon: 'you', key: '⌘0', ready: true, page: 'you' },
  { label: 'Lab', icon: 'lab', key: '⌘6', ready: true, page: 'lab' },
  { label: 'Review', icon: 'review', key: '⌘7', ready: true, page: 'review' },
  // Files opens on its Ledger tab, the one part of Files that is built (08 §5.39, §5.12)
  { label: 'Files', icon: 'files', key: '⌘8', ready: true, page: 'files' },
  { label: 'Learn', icon: 'learn', key: '⌘9', ready: true, page: 'learn' },
  // Add opens a new note in the write editor (08 §5.13 "New note ⌘N"); quick capture is ⌥⌘K
  { label: 'Add', icon: 'plus', key: '⌘N', ready: true, page: 'write' },
]

function SearchField(): ReactElement {
  const query = useStore((st) => st.query)
  const load = useStore((st) => st.load)
  const setQuery = useStore((st) => st.setQuery)
  const search = useStore((st) => st.search)
  const [focused, setFocused] = useState(false)
  const ref = useRef<HTMLInputElement>(null)

  useEffect(() => {
    const t = window.setTimeout(() => void search(query), 120)
    return () => {
      window.clearTimeout(t)
    }
  }, [query, search])

  useEffect(() => {
    const onKey = (e: KeyboardEvent): void => {
      const inField = e.target instanceof HTMLInputElement
      if ((e.key === 'k' && e.metaKey) || (e.key === '/' && !inField)) {
        e.preventDefault()
        ref.current?.focus()
      } else if (e.metaKey && (e.code === 'Digit1' || e.code === 'Digit8')) {
        // ⌘1 Brain, ⌘8 Files (08 §4.3); by key position, so every keyboard layout works (§9)
        e.preventDefault()
        useNav.getState().setPage(e.code === 'Digit1' ? 'brain' : 'files')
      } else if (e.metaKey && ['Digit2', 'Digit3', 'Digit5', 'Digit6', 'Digit7', 'Digit9'].includes(e.code)) {
        // ⌘2 Navigator (Spaces), ⌘3 Numbers, ⌘5 Pulse, ⌘6 Lab (Directions), ⌘7 Review (Inbox), ⌘9 Learn (Tutorial)
        e.preventDefault()
        const to: Record<string, Page> = {
          Digit2: 'navigator',
          Digit3: 'numbers',
          Digit5: 'pulse',
          Digit6: 'lab',
          Digit7: 'review',
          Digit9: 'learn',
        }
        const p = to[e.code]
        if (p !== undefined) useNav.getState().setPage(p)
      } else if (e.metaKey && e.code === 'KeyJ') {
        // ⌘J: Your AI (zone D2) in or out; out of D2 the inspector returns when something is selected
        e.preventDefault()
        useAi.getState().toggle()
      } else if (e.metaKey && e.code === 'Digit0' && !e.shiftKey) {
        // ⌘0 You (D-097: Pulse took ⌘5, its key in spec 12)
        e.preventDefault()
        useNav.getState().setPage('you')
      } else if (e.metaKey && e.shiftKey && e.code === 'KeyP') {
        // ⇧⌘P Pulse as a wall (12 §1, §5); again: back to the page
        e.preventDefault()
        const wall = useNav.getState().page === 'pulse' && usePulse.getState().wall
        useNav.getState().setPage('pulse')
        usePulse.getState().setWall(!wall)
      } else if (e.metaKey && e.key === ',') {
        // ⌘, Settings (08 §5.31)
        e.preventDefault()
        useNav.getState().setPage('settings')
      }
    }
    // "Settings…" of the app menu (⌘,) comes from the shell as this event
    const onSettings = (): void => {
      useNav.getState().setPage('settings')
    }
    window.addEventListener('keydown', onKey)
    window.addEventListener('cortex:open-settings', onSettings)
    return () => {
      window.removeEventListener('keydown', onKey)
      window.removeEventListener('cortex:open-settings', onSettings)
    }
  }, [])

  const lineClass = [
    s.searchLine,
    focused ? s.searchFocused : '',
    load === 'loading' ? s.searching : '',
  ].join(' ')
  return (
    <>
      <div className={s.search}>
        <input
          ref={ref}
          role="combobox"
          aria-expanded={false}
          aria-controls="records-list"
          aria-label="Ask or search"
          placeholder="Ask or search"
          value={query}
          spellCheck={false}
          onFocus={() => {
            setFocused(true)
          }}
          onBlur={() => {
            setFocused(false)
          }}
          onChange={(e) => {
            setQuery(e.target.value)
            void useStore.getState().select(null)
            // the answer to a search is shown in the Brain
            if (e.target.value !== '') useNav.getState().setPage('brain')
          }}
          onKeyDown={(e) => {
            if (e.key === 'Escape') {
              if (query !== '') setQuery('')
              else e.currentTarget.blur()
            }
          }}
        />
        {!focused && query === '' ? <span className={s.kbd}>⌘K</span> : null}
        {query !== '' ? (
          <button
            className={s.clear}
            aria-label="Clear search"
            title="Clear"
            onMouseDown={(e) => {
              e.preventDefault()
              setQuery('')
            }}
          >
            <Icon name="close" />
          </button>
        ) : null}
      </div>
      <div className={lineClass} />
    </>
  )
}

function StatusLine(): ReactElement {
  const status = useStore((st) => st.status)
  const builtinRunning = status?.builtin_running === true
  // spec 22 §5: the window keeps the built-in AI from making it stutter
  useEffect(() => (builtinRunning ? reportFrames() : undefined), [builtinRunning])
  const error = useStore((st) => st.statusError)
  // 20 §3.6: while macOS reports memory pressure the line says that CORTEX is giving memory back;
  // under "critical" the service holds its background jobs
  const pressure = usePressure((st) => st.level)
  const held = usePressure((st) => st.jobsHeld)
  const saving = pressure !== 'normal'
  // the anatomy's fallback on weak hardware says itself once (16 §2.4, test 20)
  const weak = useAnat((st) => st.weakNote)
  if (error !== null) {
    return (
      <div className={s.statusLine} aria-live="polite">
        <strong>Offline</strong>
        <span>{error}</span>
      </div>
    )
  }
  const job = status?.jobs[0]
  if (weak !== null && !saving) {
    return (
      <div
        className={s.statusLine}
        aria-live="polite"
        data-weak=""
        title="This Mac stays smooth with the simpler brain: no fine level, no depth blur"
      >
        <strong>Simpler brain</strong>
        <span>{weak.replace(/^Simpler brain: /, '')}</span>
      </div>
    )
  }
  if (job === undefined) {
    return (
      <div className={`${s.statusLine} ${s.caps}`} aria-live="polite" data-pressure={pressure}>
        {saving ? 'Saving memory' : 'No AI running now'}
      </div>
    )
  }
  const pct = Math.round(job.progress * 100)
  const more = (status?.jobs.length ?? 1) - 1
  if (job.type === 'model_download' && !saving) {
    // spec 22 §1: the download as a job, with size, speed and time left
    return (
      <div className={s.statusLine} aria-live="polite" data-pressure={pressure}>
        <strong>Downloading the built-in AI</strong>
        <span>{progressText(job.detail)}</span>
      </div>
    )
  }
  if (status?.builtin_running === true && !saving) {
    // spec 22 §1: "Built-in AI · organising 42 / 310"
    const d = (job.detail ?? {}) as { done?: unknown; total?: unknown }
    const count =
      typeof d.done === 'number' && typeof d.total === 'number' && d.total > 0
        ? `${String(d.done)} / ${String(d.total)}`
        : `${String(pct)}%`
    return (
      <div className={s.statusLine} aria-live="polite" data-pressure={pressure}>
        <strong>Built-in AI</strong>
        <span>
          organising {count}
          {more > 0 ? ` · +${String(more)} more` : ''}
        </span>
      </div>
    )
  }
  return (
    <div className={s.statusLine} aria-live="polite" data-pressure={pressure}>
      <strong>{saving ? 'Saving memory' : 'Running now'}</strong>
      <span>
        {job.type === 'import_source' ? 'importing' : job.type.replace('_', ' ')} {String(pct)}%
        {more > 0 ? ` · +${String(more)} more` : ''}
        {held ? ' · waiting' : ''}
      </span>
      <div className={s.progressLine}>
        <div style={{ width: `${String(pct)}%` }} />
      </div>
    </div>
  )
}

/** In the 48 px rail (08 §4.8) search becomes an icon; it opens the field as an overlay. */
function RailSearch(): ReactElement {
  const query = useStore((st) => st.query)
  return (
    <button
      className={`${s.railSearch} ${query !== '' ? s.railActive : ''}`}
      aria-label={query === '' ? 'Ask or search' : `Search: ${query}`}
      title={query === '' ? 'Ask or search ⌘K' : `Search active: ${query}`}
      onClick={() => {
        document.documentElement.dataset['railSearch'] =
          document.documentElement.dataset['railSearch'] === 'open' ? '' : 'open'
        window.setTimeout(
          () => document.querySelector<HTMLInputElement>('input[role="combobox"]')?.focus(),
          0,
        )
      }}
    >
      <Icon name="search" size={16} />
    </button>
  )
}

export function Sidebar(): ReactElement {
  const status = useStore((st) => st.status)
  const page = useNav((st) => st.page)
  const setPage = useNav((st) => st.setPage)
  const records = status?.counts.records ?? 0
  const help =
    status === null
      ? 'Connecting to the CORTEX service…'
      : records === 0
        ? 'Nothing here yet. Add a source to begin.'
        : ''
  return (
    <aside className={s.sidebar} aria-label="Sidebar" data-boot-scramble="300">
      {/* as the website (website/styles.css `.wordmark`, 21 §4): "cor" 700, "tex" 400 */}
      <div className={s.wordmark}>
        <b>cor</b>tex
      </div>
      <RailSearch />
      <SearchField />
      <nav className={s.nav} aria-label="Main">
        {NAV.map((n) => (
          <button
            key={n.label}
            className={s.navItem}
            disabled={!n.ready}
            aria-current={
              n.page === page ||
              (n.page === 'lab' && (page === 'notebooks' || page === 'studio' || page === 'research'))
                ? 'page'
                : undefined
            }
            title={
              n.label === 'Brain'
                ? `Brain (${n.key})`
                : n.label === 'Files'
                  ? `Files (${n.key}) · the Ledger`
                  : n.page === 'you'
                    ? `You (${n.key}) · Lessons, Memory, Recall Log`
                    : n.page === 'review'
                      ? `Review (${n.key}) · Today and the Inbox`
                      : n.page === 'write'
                        ? `Add (${n.key}) · a new note; quick capture ⌥⌘K`
                        : n.label === 'Navigator'
                          ? `Navigator (${n.key}) · Spaces`
                          : n.label === 'Lab'
                            ? `Lab (${n.key}) · Directions`
                            : n.label === 'Learn'
                              ? `Learn (${n.key}) · Cards, the Talk to it tutorial`
                              : n.page === 'pulse'
                                ? `Pulse (${n.key}) · wall ⇧⌘P`
                                : n.page === 'numbers'
                                  ? `Numbers (${n.key}) · the table builder`
                                  : n.ready
                                    ? `${n.label} (${n.key})`
                                    : `${n.label} arrives in a later phase (${n.key})`
            }
            onClick={() => {
              if (n.page !== undefined) setPage(n.page)
            }}
          >
            <Icon name={n.icon} />
            <span className={s.navLabel}>{n.label}</span>
            {n.page === 'you' ? <NavCount of="lessons" /> : null}
            {n.page === 'review' ? <NavCount of="inbox" /> : null}
            {n.page === 'learn' ? <LearnCount /> : null}
            {n.ready ? null : <span className={s.count}>later</span>}
          </button>
        ))}
      </nav>
      <div className={s.section}>
        <div className={s.sectionHead}>
          <span className="label">Folders</span>
          <span className={`${s.count} ${s.caps}`} style={{ marginLeft: 0 }}>
            Later
          </span>
        </div>
        {/* folders exist (made, filed and merged by the service and Your AI, shown by the Brain's form
            Folders); only this list of them is not built yet: say that, and lead to where they are */}
        <button
          type="button"
          className={s.empty}
          title="Show the Brain as Folders (7)"
          onClick={() => {
            useNav.getState().setPage('brain')
            useViz.getState().setForm('folders')
          }}
        >
          Your folders show in the Brain as Folders (7). This list comes later.
        </button>
      </div>
      <div className={s.grow} />
      {status !== null && records > 0 ? (
        <div className={s.legend} aria-label="Legend">
          <span>
            <Seal state="verified" size={8} title="Verified" />
            Verified
          </span>
          <em>sealed live</em>
          <span>
            <Seal state="unverified" size={8} title="Unverified" />
            Unverified
          </span>
          <em>date not proven</em>
          <span>
            <AuthorMark author="human" />
            Yours
          </span>
          <em>you wrote it</em>
          <span>
            <AuthorMark author="machine" />
            Machine
          </span>
          <em>an AI wrote it</em>
        </div>
      ) : (
        <div className={s.help}>{help}</div>
      )}
      <div className={s.live}>
        <span className={status?.record_live === true ? s.sq : s.sqHollow} />
        {status?.record_live === true ? 'Recording live' : 'Record live paused'}
      </div>
      {status?.demo === true ? (
        <div
          className={s.demoMark}
          title="This record holds the demo corpus or invented entries, not only your own"
        >
          Demo corpus
        </div>
      ) : null}
      {/* the seal of a day and its public stamp, once such an event happened (09 §9.11, §9.12) */}
      <SealStatus />
      {/* a click on the status line opens Activity (08 §3.14, §5.37) */}
      <button
        type="button"
        className={s.statusButton}
        title="Open Activity"
        onClick={() => {
          useActivity.getState().setOpen(!useActivity.getState().open)
        }}
      >
        <StatusLine />
        <UpdateLine />
      </button>
      <span
        className={`${s.railDot} ${(status?.jobs.length ?? 0) > 0 ? s.railDotOn : ''}`}
        aria-hidden="true"
        title={(status?.jobs.length ?? 0) > 0 ? 'AI work running' : 'No AI running now'}
      />
    </aside>
  )
}
