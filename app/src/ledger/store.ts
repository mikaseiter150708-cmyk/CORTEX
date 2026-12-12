// State of the Ledger screen (08 §5.12): the filter, the day blocks, the pages of entries loaded so
// far, the keyboard position and the selection that the inspector shows.
import { create } from 'zustand'
import {
  ApiError,
  ledgerDayEntries,
  ledgerDays,
  type LedgerDays,
  type LedgerEntry,
  type LedgerFilter,
} from '../lib/api'
import { useStore } from '../lib/store'
import { locateSeq, PAGE } from './model'

type Load = 'idle' | 'loading' | 'ready' | 'error'

/** A place in the list: day block and entry row in it (`index` −1 = the day separator). */
export interface Place {
  day: number
  index: number
}

interface LedgerState {
  filter: LedgerFilter
  data: LedgerDays | null
  load: Load
  error: string | null
  /** Loaded pages, key `day|page`. */
  pages: Map<string, LedgerEntry[]>
  /** Pages of the list before the last reload: shown until the fresh page arrives, so rows never blank. */
  stale: Map<string, LedgerEntry[]>
  /** Counts up when a page arrives (the maps are mutated in place). */
  tick: number
  /** Page requests in flight. */
  busy: number
  /** Keyboard position: entry row and column. */
  active: Place | null
  col: number
  /** The selected row, and its entry when it has no record (system events, tombstones). */
  selSeq: number | null
  selEntry: LedgerEntry | null
  /** A request to bring a place into view (jump, Day menu); `n` makes every request new. */
  scrollTo: (Place & { n: number; flash: boolean }) | null
  flashSeq: number | null
  /** An entry to open in the inspector as soon as its page has arrived (deep link `#seq=`). */
  openSeq: number | null
  verifyOpen: boolean
  setFilter: (f: Partial<LedgerFilter>) => void
  reload: () => Promise<void>
  ensure: (day: string, page: number) => void
  entryAt: (p: Place) => LedgerEntry | undefined
  setActive: (p: Place | null, col?: number) => void
  select: (e: LedgerEntry | null) => void
  jumpTo: (seq: number) => Promise<boolean>
  showDay: (day: number) => void
  setVerifyOpen: (o: boolean) => void
}

export const NO_FILTER: LedgerFilter = { author: 'all', op: 'all' }
const MAX_PAGES = 60
const MAX_IN_FLIGHT = 4

// every reload starts a new generation; answers of an older one are dropped
let generation = 0
let scrollSeq = 0
let latest: Promise<void> = Promise.resolve()
const inFlight = new Set<string>()

export function isFiltered(f: LedgerFilter): boolean {
  return f.author !== 'all' || f.op !== 'all'
}

export const useLedger = create<LedgerState>((set, get) => ({
  filter: NO_FILTER,
  data: null,
  load: 'idle',
  error: null,
  pages: new Map(),
  stale: new Map(),
  tick: 0,
  busy: 0,
  active: null,
  col: 0,
  selSeq: null,
  selEntry: null,
  scrollTo: null,
  flashSeq: null,
  openSeq: null,
  verifyOpen: false,
  setFilter: (f) => {
    const next = { ...get().filter, ...f }
    if (next.author === get().filter.author && next.op === get().filter.op) return
    // another filter is another list: positions and old rows mean nothing in it
    set({ filter: next, active: null, pages: new Map(), stale: new Map() })
    void get().reload()
  },
  reload: () => {
    const mine = ++generation
    inFlight.clear()
    set({ load: get().data === null ? 'loading' : get().load, error: null, busy: 0 })
    const run = (async (): Promise<void> => {
      try {
        const data = await ledgerDays(get().filter)
        if (mine === generation) {
          // rows of the old list stay on screen until the fresh page for their place has arrived
          const stale = new Map(get().stale)
          for (const [k, v] of get().pages) stale.set(k, v)
          set({ data, load: 'ready', stale, pages: new Map(), tick: get().tick + 1 })
        }
      } catch (e) {
        if (mine === generation)
          set({ load: 'error', error: e instanceof ApiError ? e.message : 'The answer could not be read.' })
      }
      // a newer reload took over: whoever waits for this one waits for that one
      if (mine !== generation) await latest
    })()
    latest = run
    return run
  },
  ensure: (day, page) => {
    const key = `${day}|${String(page)}`
    const st = get()
    if (st.pages.has(key) || inFlight.has(key) || inFlight.size >= MAX_IN_FLIGHT) return
    const mine = generation
    inFlight.add(key)
    set({ busy: inFlight.size })
    ledgerDayEntries(day, st.filter, page * PAGE, PAGE)
      .then((entries) => {
        if (mine !== generation) return
        const pages = get().pages
        pages.set(key, entries)
        get().stale.delete(key)
        const want = get().openSeq
        const hit = want === null ? undefined : entries.find((e) => e.seq === want)
        if (hit !== undefined) {
          set({ openSeq: null })
          get().select(hit)
        }
        // keep memory bounded on a long scroll: the pages loaded longest ago go first
        for (const k of pages.keys()) {
          if (pages.size <= MAX_PAGES) break
          if (k !== key) pages.delete(k)
        }
      })
      .catch((e: unknown) => {
        // a page that does not arrive is the table's error state (08 §3.12), with Retry
        if (mine === generation)
          set({ load: 'error', error: e instanceof ApiError ? e.message : 'The answer could not be read.' })
      })
      .finally(() => {
        if (mine !== generation) return
        inFlight.delete(key)
        set({ busy: inFlight.size, tick: get().tick + 1 })
      })
  },
  entryAt: (p) => {
    const st = get()
    const d = st.data?.days[p.day]
    if (d === undefined || p.index < 0) return undefined
    const key = `${d.day}|${String(Math.floor(p.index / PAGE))}`
    return (st.pages.get(key) ?? st.stale.get(key))?.[p.index % PAGE]
  },
  setActive: (p, col) => {
    set(col === undefined ? { active: p } : { active: p, col })
  },
  select: (e) => {
    if (e === null) {
      set({ selSeq: null, selEntry: null })
      void useStore.getState().select(null)
    } else if (e.record_id !== null && !e.forgotten) {
      set({ selSeq: e.seq, selEntry: null })
      void useStore.getState().select(e.record_id)
    } else {
      void useStore.getState().select(null)
      set({ selSeq: e.seq, selEntry: e })
    }
  },
  jumpTo: async (seq) => {
    // a sequence number is an address in the whole ledger: filters step aside
    if (isFiltered(get().filter)) {
      set({ filter: NO_FILTER, active: null, pages: new Map(), stale: new Map() })
      await get().reload()
    } else if (get().data === null) await get().reload()
    const days = get().data?.days ?? []
    const at = locateSeq(days, seq)
    if (at === null) return false
    set({ active: at, scrollTo: { ...at, n: ++scrollSeq, flash: true }, flashSeq: seq })
    window.setTimeout(() => {
      if (get().flashSeq === seq) set({ flashSeq: null })
    }, 1200)
    return true
  },
  showDay: (day) => {
    set({ scrollTo: { day, index: -1, n: ++scrollSeq, flash: false } })
  },
  setVerifyOpen: (o) => {
    set({ verifyOpen: o })
  },
}))

// closing the inspector (its button, Esc) also lets go of the row
useStore.subscribe((st, prev) => {
  if (prev.selectedId !== null && st.selectedId === null && useLedger.getState().selEntry === null)
    useLedger.setState({ selSeq: null })
})
