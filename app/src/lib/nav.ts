// Which area zone C shows (08 §4.3, §4.6): the Brain canvas or a page. Built so far: Files (Sources,
// Ledger), You (Lessons, Memory, Recall Log), Review (Inbox), Navigator (Spaces), Lab (Directions),
// Learn (Tutorial) and Settings (`⌘,`, 08 §5.31). The Set-Up screen (08 §5.32) and the onboarding
// (08 §5.34) are the whole window.
import { create } from 'zustand'

export type Page =
  | 'brain'
  | 'files'
  | 'settings'
  | 'you'
  | 'review'
  | 'navigator'
  | 'lab'
  | 'learn'
  | 'setup'
  | 'pulse'
  | 'numbers'
  | 'write'
  | 'onboarding'
  | 'notebooks'
  | 'studio'
  | 'research'
/** Tabs of Files that are built (08 §5.39). */
export type FilesTab = 'sources' | 'reader' | 'ledger'
/** Tabs of You that are built (08 §5.4, §5.8, §5.10). */
export type YouTab = 'lessons' | 'memory' | 'recall_log' | 'looking_back'
/** The parts of Review (08 §5.2, §5.5, §5.24). */
export type ReviewTab = 'today' | 'day' | 'inbox' | 'daily'
/** Tabs of the Navigator that are built (08 §5.3, §5.6, §5.20, §5.21). */
export type NavTab = 'spaces' | 'collections' | 'canvases'

interface NavState {
  page: Page
  filesTab: FilesTab
  youTab: YouTab
  reviewTab: ReviewTab
  navTab: NavTab
  setReviewTab: (t: ReviewTab) => void
  setNavTab: (t: NavTab) => void
  setPage: (p: Page) => void
  setFilesTab: (t: FilesTab) => void
  setYouTab: (t: YouTab) => void
  /** the part of Settings to open next (lower case, as in `#part=`); null: the page's own choice */
  settingsPart: string | null
  /** Settings at one part ("models") */
  openSettings: (part: string) => void
}

export const useNav = create<NavState>((set) => ({
  page: 'brain',
  filesTab: 'ledger',
  youTab: 'lessons',
  reviewTab: 'inbox',
  navTab: 'spaces',
  setReviewTab: (t) => {
    set({ reviewTab: t })
  },
  setNavTab: (t) => {
    set({ navTab: t })
  },
  setPage: (p) => {
    set({ page: p })
  },
  setFilesTab: (t) => {
    set({ filesTab: t })
  },
  setYouTab: (t) => {
    set({ youTab: t })
  },
  settingsPart: null,
  openSettings: (part) => {
    set({ settingsPart: part.toLowerCase(), page: 'settings' })
  },
}))

const YOU: Record<YouTab, string> = {
  lessons: 'Lessons',
  memory: 'Memory',
  recall_log: 'Recall Log',
  looking_back: 'Looking back',
}

/** Window title of 08 §4.1: "cortex — {view}". */
export function pageTitle(
  p: Page,
  tab: FilesTab = 'ledger',
  you: YouTab = 'lessons',
  review: ReviewTab = 'inbox',
  nav: NavTab = 'spaces',
  /** the Brain's view, when it is not the brain itself (a Lab view: critic 8A V6) */
  view: string | null = null,
  /** the Lab's tab (critic 6A #10: Council and Code said "Directions") */
  lab: 'Directions' | 'Council' | 'Code' = 'Directions',
): string {
  if (p === 'settings') return 'cortex — Settings'
  if (p === 'setup') return 'cortex — Set up'
  if (p === 'onboarding') return 'cortex — Get started'
  if (p === 'learn') return 'cortex — Learn'
  if (p === 'write') return 'cortex — Write'
  // You opens on Lessons, Review on the Inbox: the parts of them that are built (08 §5.4, §5.5)
  if (p === 'you') return `cortex — ${YOU[you]}`
  if (p === 'review')
    return review === 'today'
      ? 'cortex — Today'
      : review === 'day'
        ? 'cortex — Day'
        : review === 'daily'
          ? 'cortex — Daily Review'
          : 'cortex — Inbox'
  if (p === 'navigator')
    return nav === 'collections'
      ? 'cortex — Collections'
      : nav === 'canvases'
        ? 'cortex — Canvases'
        : 'cortex — Spaces'
  if (p === 'lab')
    return lab === 'Council'
      ? 'cortex — Council'
      : lab === 'Code'
        ? 'cortex — Code Swarm'
        : 'cortex — Directions'
  if (p === 'pulse') return 'cortex — Pulse'
  if (p === 'numbers') return 'cortex — Numbers'
  if (p === 'notebooks') return 'cortex — Notebooks'
  if (p === 'studio') return 'cortex — Studio'
  if (p === 'research') return 'cortex — Research'
  if (p !== 'files') return view === null ? 'cortex — Brain' : `cortex — ${view}`
  return tab === 'sources' ? 'cortex — Sources' : tab === 'reader' ? 'cortex — Reader' : 'cortex — Ledger'
}
