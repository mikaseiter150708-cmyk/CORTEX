// Zone C (spec/08 §4.5) in phase 1: overlays (find in view, canvas status, activity and view
// buttons) over the provisional records list, plus the floating lens (zone B, §4.4).
import { memo, useDeferredValue, useMemo, useState, type ReactElement, type UIEvent } from 'react'
import { AuthorMark, Icon, Seal, sealWord, type SealState } from '../design/icons'
import { clientName, day, plain, sentenceCount, time } from '../lib/format'
import type { Hit } from '../lib/api'
import { useNav } from '../lib/nav'
import { useStore } from '../lib/store'
import { InboxPage } from '../inbox/InboxPage'
import { FilesPage } from '../ledger/FilesPage'
import { LessonsPage } from '../lessons/LessonsPage'
import { SettingsPage } from '../settings/SettingsPage'
import { SpacesPage } from '../spaces/SpacesPage'
import { CollectionsPage } from '../collections/CollectionsPage'
import { BoardPage } from '../board/BoardPage'
import { LabPage } from '../agents/LabPage'
import { YouPage } from '../you/YouPage'
import { LearnPage } from '../learn/LearnPage'
import { PulsePage } from '../pulse/PulsePage'
import { usePulse } from '../pulse/store'
import { TablesPage } from '../tables/TablesPage'
import { DayPage, TodayPage } from '../alive/TodayPage'
import { WritePage } from '../alive/WritePage'
import { NotebooksPage } from '../notebooks/NotebooksPage'
import { DailyReviewPage } from '../reader/DailyReviewPage'
import { ResearchPage } from '../research/ResearchPage'
import { StudioPage } from '../studio/StudioPage'
import { useLedger } from '../ledger/store'
import { CanvasView } from '../canvas/CanvasView'
import { SplitFlap } from '../design/SplitFlap'
import { useViz } from '../canvas/vizStore'
import { useStartFlow } from '../boot/flow'
import { useOnboarding } from '../onboarding/store'
import { useBirthHold } from '../canvas/birthHold'
import { Lens, type Who } from './Lens'
import { ContextMenu } from '../carry/CarryMenu'
import { Activity, useActivity } from './Activity'
import { useCarry } from '../carry/store'
import s from './shell.module.css'

const SOURCE: Record<string, string> = {
  claude_code: 'Claude Code',
  quick_capture: 'Quick capture',
  chatgpt_export: 'ChatGPT',
  claude_export: 'Claude.ai',
  gemini_takeout: 'Gemini',
  codex_cli: 'Codex',
  markdown_vault: 'Notes',
  apple_notes: 'Apple Notes',
  whatsapp: 'WhatsApp',
  kindle: 'Kindle',
  voice_memos: 'Voice memo',
}

export function sourceLabel(k: string, author?: string, speaker?: string | null): string {
  // a quick capture written by an agent is not the owner's own typing
  if (k === 'quick_capture' && author === 'machine')
    return speaker === undefined ? 'Agent note' : `Agent note · ${clientName(speaker)}`
  return SOURCE[k] ?? k
}

/** The entry's own seal (08 §3.18): live and on time = full, imported = hollow. */
export function entrySeal(verified: boolean): SealState {
  return verified ? 'verified' : 'unverified'
}

export function sealTitle(verified: boolean, sealed: number, claimed: number | null): string {
  return verified
    ? `Verified · sealed ${day(sealed)}, ${time(sealed)}`
    : `Unverified date · claimed ${claimed === null ? 'unknown' : day(claimed)} · sealed ${day(sealed)}`
}

function SortMark(): ReactElement {
  // sort arrow drawn from lines (08 §3.12)
  return (
    <svg className={s.sortMark} width={6} height={6} viewBox="0 0 6 6" aria-hidden="true">
      <path d="M0.5 1.5L3 4.5L5.5 1.5" fill="none" stroke="currentColor" strokeWidth={1} />
    </svg>
  )
}

const OPEN = '\u{e000}'
const CLOSE = '\u{e001}'

/** Matches arrive wrapped in U+E000…U+E001; render them as marks, never as HTML. */
function Excerpt({ text }: { text: string }): ReactElement {
  // excerpts use the single ellipsis character (08 §0), whatever the source wrote
  // adjacent matches ("vector clocks") share one highlight
  const parts = plain(text)
    .replace(/\.{3}/g, '…')
    .replace(new RegExp(`${CLOSE}(\\s+)${OPEN}`, 'g'), '$1')
    .split(new RegExp(`(${OPEN}[^${CLOSE}]*${CLOSE})`, 'g'))
  return (
    <>
      {parts.map((p, i) =>
        p.startsWith(OPEN) ? <mark key={String(i)}>{p.slice(1, -1)}</mark> : <span key={String(i)}>{p}</span>,
      )}
    </>
  )
}

// memoised: a new page of results or a filter keystroke re-renders only the rows that changed
const Row = memo(function Row({ h }: { h: Hit }): ReactElement {
  const selected = useStore((st) => st.selectedId === h.id)
  const select = useStore((st) => st.select)
  const state = entrySeal(h.verified)
  // the row's conversation in a context menu: "Carry over…" (08 §3.20, spec 25 §5 "Liste")
  const [menu, setMenu] = useState<{ x: number; y: number; row: { top: number; bottom: number } } | null>(
    null,
  )
  const conv = h.conversation_id ?? null
  const openMenu = (x: number, y: number, el: HTMLElement): void => {
    const r = el.getBoundingClientRect()
    setMenu({ x, y, row: { top: r.top, bottom: r.bottom } })
  }
  return (
    <>
      <button
        className={s.row}
        role="row"
        aria-selected={selected}
        data-conv={conv ?? undefined}
        title={conv === null ? undefined : 'Right-click to carry this conversation over'}
        onClick={() => {
          void select(selected ? null : h.id)
        }}
        onContextMenu={(e) => {
          if (conv === null) return
          e.preventDefault()
          openMenu(e.clientX, e.clientY, e.currentTarget)
        }}
        onKeyDown={(e) => {
          if (conv === null) return
          if ((e.shiftKey && e.key === 'F10') || e.key === 'ContextMenu') {
            e.preventDefault()
            const r = e.currentTarget.getBoundingClientRect()
            openMenu(r.left + 24, r.bottom, e.currentTarget)
          }
        }}
      >
        <span className={s.sealCell} role="gridcell">
          <Seal state={state} size={12} title={sealTitle(h.verified, h.sealed_at, h.claimed_at)} />
          <span className={s.sealWord} data-state={state}>
            {sealWord(state)}
          </span>
        </span>
        <span className={s.when} role="gridcell">
          {day(h.created_at)} {time(h.created_at)}
        </span>
        <span role="gridcell">
          <AuthorMark author={h.author} client={clientName(h.source)} />
        </span>
        <span className={s.text} role="gridcell" dir="auto">
          {plain(h.excerpt) === '' ? <span className={s.dim}>(no text)</span> : <Excerpt text={h.excerpt} />}
        </span>
        <span className={s.src} role="gridcell">
          {sourceLabel(h.source, h.author)}
        </span>
        <span className={s.id} role="gridcell">
          {h.short}
        </span>
      </button>
      {menu !== null && conv !== null ? (
        <ContextMenu
          x={menu.x}
          y={menu.y}
          row={menu.row}
          items={[
            {
              label: h.conversation === null ? 'Carry over…' : `Carry over “${shortTitle(h.conversation)}”…`,
              onSelect: () => {
                void useCarry.getState().open(conv)
              },
            },
            {
              label: 'Open entry',
              onSelect: () => {
                void select(h.id)
              },
            },
          ]}
          onClose={() => {
            setMenu(null)
          }}
        />
      ) : null}
    </>
  )
})

/** A conversation title short enough for a menu line, cut at a word with "…". */
function shortTitle(t: string, max = 36): string {
  const one = t.replace(/\s+/g, ' ').trim()
  if (one.length <= max) return one
  const cut = one.slice(0, max)
  const at = cut.lastIndexOf(' ')
  return `${(at > 8 ? cut.slice(0, at) : cut).replace(/[,;:\s-]+$/, '')}…`
}

/** The counters of the canvas head live in their own small components: they change every 300–500 ms
 *  (birth, time scrubbing) and must not re-render the whole canvas zone (a 33 ms frame each time). */
function BirthCounts(): ReactElement | null {
  const birth = useViz((st) => st.birthCounts)
  const motion = useViz((st) => st.motion)
  if (birth === null) return null
  return (
    <>
      {/* birth (09 §9.2): what has arrived, as split-flap counters */}
      records <SplitFlap value={sentenceCount(birth.records)} motion={motion} /> · conversations{' '}
      <SplitFlap value={sentenceCount(birth.conversations)} motion={motion} /> · sources{' '}
      <SplitFlap value={String(birth.sources)} motion={motion} />
    </>
  )
}

function HeadCount({ total }: { total: number }): ReactElement {
  const windowCount = useViz((st) => st.windowCount)
  const lit = useViz((st) => st.aiLit)
  const motion = useViz((st) => st.motion)
  return (
    <>
      <SplitFlap value={sentenceCount(windowCount ?? total)} motion={motion} />
      {windowCount === null
        ? ' entries'
        : windowCount === 1
          ? ' entry in this time range'
          : ' entries in this time range'}
      {lit !== null ? <> · {sentenceCount(lit)} lit</> : null}
    </>
  )
}

export function Canvas(): ReactElement {
  const results = useStore((st) => st.results)
  const load = useStore((st) => st.load)
  const loadError = useStore((st) => st.loadError)
  const query = useStore((st) => st.query)
  const status = useStore((st) => st.status)
  const search = useStore((st) => st.search)
  const setQuery = useStore((st) => st.setQuery)
  const loadMore = useStore((st) => st.loadMore)
  const hasMore = useStore((st) => st.hasMore)
  const [find, setFind] = useState('')
  const [findOpen, setFindOpen] = useState(false)
  const [who, setWho] = useState<Who>('all')
  // page mode of zone C (08 §4.6): the canvas stays mounted behind the page, its overlays step aside
  const page = useNav((st) => st.page)
  const navTab = useNav((st) => st.navTab)
  const youTab = useNav((st) => st.youTab)
  const reviewTab = useNav((st) => st.reviewTab)
  const detailOpen = useStore((st) => st.selectedId !== null)
  const entryOpen = useLedger((st) => st.selEntry !== null)
  // before the sign-in (21 §0.2) zone C holds no page and no overlay; the canvas stands only when the
  // film drives it (it then shows the template brain, never the record). The same key in both trees keeps
  // it mounted when the app's pages arrive (by slot alone it was remounted once pages were added, and
  // act E of the film lost its engine: a black canvas).
  const started = useStartFlow((st) => st.stage === 'app')
  // Pulse's wall mode (12 §5): zone C with its canvas fills the window
  const pulseWall = usePulse((st) => st.wall) && page === 'pulse'
  const filmDriven = useStartFlow((st) => st.filmDriven)

  const visible = useMemo(() => {
    const f = find.trim().toLowerCase()
    return results.filter(
      (h) => (who === 'all' || h.author === who) && (f === '' || plain(h.excerpt).toLowerCase().includes(f)),
    )
  }, [results, find, who])

  // the rows render with low priority, in slices: 200 rows at once blocked a frame for 40 ms while the
  // search wave ran on the canvas
  const shownRows = useDeferredValue(visible)
  const total = status?.counts.records ?? 0
  const birth = useViz((st) => st.birthCounts !== null)
  // after the onboarding the first imports run (08 §5.34)
  const living = useOnboarding((st) => st.living)
  // the first start's brain is held until it is born from the record's points: the head says so
  // instead of "21 entries" over an empty canvas (critic 7A round 2, finding 3; D-119)
  // (with nothing coming in — no source brought in, no entry yet — nothing forms: the empty state shows)
  const held = useBirthHold((st) => st.held)
  const q = query.trim()
  const first = load === 'idle' || (load === 'loading' && results.length === 0)
  // a record with no entries shows no brain (the anatomy's structure alone read as a full brain with
  // "0 entries"); it says what to do instead (D-119)
  const emptyRecord = status !== null && total === 0 && !birth && !living
  const forming = held && !emptyRecord
  const statusText = first
    ? q === ''
      ? 'Loading your record…'
      : `Searching for “${q}”…`
    : q === ''
      ? `${sentenceCount(total)} entries`
      : `${sentenceCount(visible.length)}${hasMore ? '+' : ''} found for “${q}”${hasMore ? ' · scroll for more' : ''}`
  const rows = q === '' && who === 'all' && find === '' ? total : visible.length

  const onScroll = (e: UIEvent<HTMLDivElement>): void => {
    const el = e.currentTarget
    if (el.scrollTop + el.clientHeight > el.scrollHeight - 600) void loadMore()
  }

  if (!started)
    return (
      <main className={s.canvas} aria-hidden="true">
        {filmDriven ? <CanvasView key="canvas-view" /> : null}
      </main>
    )
  return (
    <main
      className={`${s.canvas} ${page === 'brain' ? '' : s.pageMode} ${page === 'pulse' ? s.pulseHero : ''} ${pulseWall ? s.pulseWall : ''}`}
      aria-label="Canvas"
    >
      {page === 'files' ? <FilesPage detailOpen={detailOpen || entryOpen} /> : null}
      {page === 'settings' ? <SettingsPage /> : null}
      {page === 'you' ? (
        youTab === 'lessons' ? (
          <LessonsPage />
        ) : (
          <YouPage detailOpen={detailOpen || entryOpen} />
        )
      ) : null}
      {page === 'review' ? (
        reviewTab === 'today' ? (
          <TodayPage />
        ) : reviewTab === 'day' ? (
          <DayPage />
        ) : reviewTab === 'daily' ? (
          <DailyReviewPage />
        ) : (
          <InboxPage />
        )
      ) : null}
      {page === 'write' ? <WritePage /> : null}
      {page === 'navigator' && navTab === 'spaces' ? <SpacesPage /> : null}
      {page === 'navigator' && navTab === 'collections' ? <CollectionsPage /> : null}
      {page === 'navigator' && navTab === 'canvases' ? <BoardPage /> : null}
      {page === 'lab' ? <LabPage /> : null}
      {page === 'learn' ? <LearnPage /> : null}
      {page === 'pulse' ? <PulsePage /> : null}
      {page === 'numbers' ? <TablesPage /> : null}
      {page === 'notebooks' ? <NotebooksPage /> : null}
      {page === 'studio' ? <StudioPage /> : null}
      {page === 'research' ? <ResearchPage /> : null}
      <CanvasView key="canvas-view" />
      <div className={s.tools} data-boot-scramble="520">
        <button
          aria-label="Activity"
          title="Activity ⌥⌘A"
          onClick={() => {
            useActivity.getState().setOpen(!useActivity.getState().open)
          }}
        >
          <Icon name="activity" />
        </button>
        <button
          aria-label="View settings"
          title="View settings"
          onClick={() => {
            useViz.getState().setDrawer(!useViz.getState().drawerOpen)
          }}
        >
          <Icon name="settings" />
        </button>
      </div>
      <Activity />
      <button
        data-boot-scramble="520"
        className={`${s.findIcon} ${find !== '' ? s.findActive : ''}`}
        aria-label="Find in view"
        title="Find in view"
        onClick={() => {
          setFindOpen(!findOpen)
        }}
      >
        <Icon name="search" />
        <span className={s.findWord}>Find</span>
      </button>
      <div className={`${s.find} ${findOpen ? s.findOpen : ''}`} data-boot-scramble="520" data-label-block="">
        <input
          aria-label="Find in view"
          placeholder={q === '' ? 'Find in view' : 'Filter these results'}
          value={find}
          spellCheck={false}
          onChange={(e) => {
            setFind(e.target.value)
          }}
        />
      </div>
      <div className={s.canvasStatus} data-boot-scramble="520" data-label-block="">
        <span className={s.statusRow}>
          {/* the record count rolls as a split-flap when it changes (08 §3, 09 §9.15) */}
          {birth ? (
            <BirthCounts />
          ) : forming && q === '' ? (
            'Your brain is forming…'
          ) : !first && q === '' ? (
            <HeadCount total={total} />
          ) : (
            statusText
          )}
          {q !== '' && !first ? (
            <button
              className={s.statusClear}
              aria-label="Clear search"
              title="Clear search"
              onClick={() => {
                setQuery('')
              }}
            >
              <Icon name="close" />
            </button>
          ) : null}
        </span>
        <i className={load === 'loading' || birth || living ? s.loadingLine : undefined} />
        {birth || living ? <span className={s.statusSub}>Living files are loading.</span> : null}
      </div>
      {emptyRecord && page === 'brain' && q === '' ? (
        <div className={s.emptyBrain} role="status" data-label-block="">
          <p>Your record is empty. The brain grows from your first entry.</p>
          <button
            type="button"
            onClick={() => {
              useNav.getState().setPage('files')
              useNav.getState().setFilesTab('sources')
            }}
          >
            Add a source
          </button>
        </div>
      ) : null}
      <Lens
        who={who}
        setWho={setWho}
        inView={sentenceCount(rows) + (hasMore && rows === visible.length ? '+' : '')}
      />
      {/* the list answers a search; without one the canvas shows the record as particles */}
      <div
        className={`${s.list} ${q === '' ? s.listHidden : ''}`}
        role="grid"
        aria-label="Entries"
        id="records-list"
        data-label-block={q === '' ? undefined : ''}
        aria-rowcount={rows}
        aria-hidden={q === ''}
      >
        <div className={s.rows} onScroll={onScroll}>
          <div className={`${s.thead} label`} role="row">
            <span
              role="columnheader"
              title="VERIFIED (full seal): sealed live, the time is proven. UNVERIFIED (hollow seal): imported, the date is only what the source claims. Both are sealed in the ledger."
            >
              Seal
            </span>
            <span
              role="columnheader"
              aria-sort={q === '' ? 'descending' : 'none'}
              title="When the words were written: the claimed date for imported entries, the sealed time for live ones"
            >
              When{q === '' ? <SortMark /> : null}
            </span>
            <span
              role="columnheader"
              title="Whose words: filled = yours, outlined = machine, dashed = quoted"
            >
              By
            </span>
            <span role="columnheader" aria-sort={q === '' ? 'none' : 'descending'}>
              Entry
              {q === '' ? null : (
                <>
                  {' '}
                  · best match
                  <SortMark />
                </>
              )}
            </span>
            <span role="columnheader" className={s.src}>
              Source
            </span>
            <span role="columnheader" className={s.id} title="Record ID">
              Record
            </span>
          </div>
          {load === 'error' ? (
            <div className={s.centerMsg}>
              Search failed. {loadError}{' '}
              <button
                className={s.linkButton}
                onClick={() => {
                  void search()
                }}
              >
                Retry
              </button>
            </div>
          ) : visible.length === 0 && load === 'ready' ? (
            <div className={s.centerMsg}>
              {total === 0
                ? 'Nothing here yet. Add a source to begin.'
                : 'No entries match. Try fewer words.'}
            </div>
          ) : (
            shownRows.map((h) => <Row key={h.id} h={h} />)
          )}
        </div>
        <div className={s.listFoot}>
          {/* the count already sits in the status line; the foot only speaks when a filter narrows it */}
          {find !== '' || who !== 'all'
            ? `${sentenceCount(visible.length)} of ${sentenceCount(results.length)}${hasMore ? '+' : ''} shown`
            : ''}
        </div>
      </div>
    </main>
  )
}
