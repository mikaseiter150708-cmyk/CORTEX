// App state (zustand): service status, the search, the provisional records list of zone C and the
// selection shown in the inspector (zone D).
import { create } from 'zustand'
import { recordOpen } from '../boot/flow'
import { api, ApiError, type Hit, type RecordDetail, type Status } from './api'

type Load = 'idle' | 'loading' | 'ready' | 'error'

interface State {
  status: Status | null
  statusError: string | null
  query: string
  results: Hit[]
  tookMs: number | null
  load: Load
  loadError: string | null
  selectedId: string | null
  detail: RecordDetail | null
  newSinceLayout: number
  setQuery: (q: string) => void
  refreshStatus: () => Promise<void>
  search: (q?: string) => Promise<void>
  select: (id: string | null) => Promise<void>
  noteNew: (n: number) => void
  hasMore: boolean
  loadMore: () => Promise<void>
}

let searchSeq = 0
const PAGE = 200

export const useStore = create<State>((set, get) => ({
  status: null,
  statusError: null,
  query: '',
  results: [],
  tookMs: null,
  load: 'idle',
  loadError: null,
  selectedId: null,
  detail: null,
  newSinceLayout: 0,
  hasMore: false,
  setQuery: (q) => {
    set({ query: q })
  },
  refreshStatus: async () => {
    // the status counts the record: nothing of it is asked for before the sign-in (21 §0.2)
    if (!recordOpen()) return
    try {
      set({ status: await api.status(), statusError: null })
    } catch (e) {
      set({ statusError: e instanceof ApiError ? e.message : 'Status unavailable.' })
    }
  },
  search: async (q) => {
    const text = q ?? get().query
    if (!recordOpen()) return
    const mine = ++searchSeq
    set({ load: 'loading', loadError: null })
    try {
      const r = await api.records(text, PAGE)
      if (mine !== searchSeq) return
      set({
        results: r.records,
        tookMs: r.took_ms,
        load: 'ready',
        newSinceLayout: 0,
        hasMore: r.records.length === PAGE,
      })
    } catch (e) {
      if (mine !== searchSeq) return
      set({ load: 'error', loadError: e instanceof ApiError ? e.message : 'Could not load.' })
    }
  },
  select: async (id) => {
    set({ selectedId: id, detail: null })
    if (id === null || !recordOpen()) return
    try {
      const d = await api.record(id)
      if (get().selectedId === id) set({ detail: d })
    } catch {
      set({ detail: null })
    }
  },
  loadMore: async () => {
    const st = get()
    if (!st.hasMore || st.load !== 'ready' || !recordOpen()) return
    const mine = searchSeq
    set({ load: 'loading' })
    try {
      const r = await api.records(st.query, PAGE, st.results.length)
      if (mine !== searchSeq) return
      set((cur) => ({
        results: [...cur.results, ...r.records],
        load: 'ready',
        hasMore: r.records.length === PAGE,
      }))
    } catch {
      set({ load: 'ready', hasMore: false })
    }
  },
  noteNew: (n) => {
    set((s) => ({ newSinceLayout: s.newSinceLayout + n }))
  },
}))
