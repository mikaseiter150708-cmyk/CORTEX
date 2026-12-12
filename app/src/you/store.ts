// State of You → Recall Log and You → Memory. Every list comes from the service; nothing is asked for
// before the sign-in (`recordOpen`, 21 §0.2).
import { create } from 'zustand'
import { feedback } from '../ai/api'
import { recordOpen } from '../boot/flow'
import { ApiError, getJson, sendJson } from '../lib/api'
import { Entity, Inspect, LogDetail, LogPage, sinceOf, type Range } from './model'
import { z } from 'zod'

const message = (e: unknown): string => (e instanceof ApiError ? e.message : 'Something went wrong.')

interface LogState {
  range: Range
  client: string
  q: string
  page: LogPage | null
  loading: boolean
  error: string | null
  open: Record<string, LogDetail | 'loading' | 'error'>
  setRange: (r: Range) => void
  setClient: (c: string) => void
  setQ: (q: string) => void
  load: () => Promise<void>
  more: () => Promise<void>
  toggle: (id: string) => Promise<void>
  rate: (id: string, helpful: boolean) => Promise<void>
}

function query(st: Pick<LogState, 'range' | 'client' | 'q'>, before?: number): string {
  const p = new URLSearchParams()
  const since = sinceOf(st.range)
  if (since !== null) p.set('since', String(since))
  if (st.client !== 'all') p.set('client', st.client)
  if (st.q.trim() !== '') p.set('q', st.q.trim())
  if (before !== undefined) p.set('before', String(before))
  p.set('limit', '100')
  return `/api/recall-log?${p.toString()}`
}

let loadSeq = 0

export const useRecallLog = create<LogState>((set, get) => ({
  range: 'today',
  client: 'all',
  q: '',
  page: null,
  loading: true,
  error: null,
  open: {},
  setRange: (r) => {
    set({ range: r })
    void get().load()
  },
  setClient: (c) => {
    set({ client: c })
    void get().load()
  },
  setQ: (q) => {
    set({ q })
  },
  load: async () => {
    if (!recordOpen()) return
    const mine = ++loadSeq
    set({ loading: true })
    try {
      const page = await getJson(LogPage, query(get()))
      if (mine === loadSeq) set({ page, loading: false, error: null })
    } catch (e) {
      if (mine === loadSeq) set({ loading: false, error: message(e) })
    }
  },
  more: async () => {
    const cur = get().page
    const last = cur?.rows[cur.rows.length - 1]
    if (cur === null || last === undefined || !cur.more) return
    try {
      const next = await getJson(LogPage, query(get(), last.at))
      set({ page: { ...cur, rows: [...cur.rows, ...next.rows], more: next.more } })
    } catch (e) {
      set({ error: message(e) })
    }
  },
  toggle: async (id) => {
    const open = get().open
    if (open[id] !== undefined) {
      set({ open: Object.fromEntries(Object.entries(open).filter(([k]) => k !== id)) })
      return
    }
    set({ open: { ...open, [id]: 'loading' } })
    try {
      const d = await getJson(LogDetail, `/api/recall-log/${encodeURIComponent(id)}`)
      set((st) => ({ open: { ...st.open, [id]: d } }))
    } catch {
      set((st) => ({ open: { ...st.open, [id]: 'error' } }))
    }
  },
  rate: async (id, helpful) => {
    const page = get().page
    if (page === null) return
    const was = page.rows.find((r) => r.id === id)?.helpful ?? null
    const put = (h: boolean | null): void => {
      const p = get().page
      if (p !== null)
        set({ page: { ...p, rows: p.rows.map((r) => (r.id === id ? { ...r, helpful: h } : r)) } })
    }
    put(helpful)
    try {
      await feedback(id, helpful)
    } catch (e) {
      put(was)
      set({ error: message(e) })
    }
  },
}))

interface MemState {
  q: string
  entities: Entity[]
  chosen: string | null
  data: Inspect | null
  loading: boolean
  error: string | null
  all: boolean
  search: (q: string) => Promise<void>
  choose: (id: string | null) => Promise<void>
  setAll: (a: boolean) => void
  /** Edit inline (08 §5.10): a new fact with these words, the old one superseded; null when done */
  editFact: (id: string, object: string) => Promise<string | null>
  /** Forget (08 §5.10): what happens (`confirm` false), or done; the inspector reloads after */
  forgetFact: (id: string, confirm: boolean) => Promise<ForgetAnswer>
}

export const ForgetAnswer = z.object({
  forgotten: z.boolean(),
  fact: z.string(),
  status: z.string(),
  sources: z.number(),
  given: z.number(),
})
export type ForgetAnswer = z.infer<typeof ForgetAnswer>

const Entities = z.object({ entities: z.array(Entity) })
let entSeq = 0

export const useMemoryInspector = create<MemState>((set, get) => ({
  q: '',
  entities: [],
  chosen: null,
  data: null,
  loading: false,
  error: null,
  all: false,
  search: async (q) => {
    if (!recordOpen()) return
    const mine = ++entSeq
    set({ q })
    try {
      const r = await getJson(Entities, `/api/memory/entities?q=${encodeURIComponent(q)}&limit=40`)
      if (mine === entSeq) set({ entities: r.entities, error: null })
    } catch (e) {
      if (mine === entSeq) set({ error: message(e) })
    }
  },
  choose: async (id) => {
    set({ chosen: id, data: null, error: null })
    if (id === null || !recordOpen()) return
    set({ loading: true })
    try {
      const data = await getJson(Inspect, `/api/memory/inspect?entity=${encodeURIComponent(id)}`)
      if (get().chosen === id) set({ data, loading: false })
    } catch (e) {
      if (get().chosen === id) set({ loading: false, error: message(e) })
    }
  },
  setAll: (a) => {
    set({ all: a })
  },
  editFact: async (id, object) => {
    try {
      await sendJson(z.unknown(), `/api/memory/facts/${encodeURIComponent(id)}/edit`, { object })
    } catch (e) {
      return message(e)
    }
    const chosen = get().chosen
    if (chosen !== null) {
      // the list as the service has it now, without the loading state (the row stays in place)
      const data = await getJson(Inspect, `/api/memory/inspect?entity=${encodeURIComponent(chosen)}`).catch(
        () => null,
      )
      if (data !== null && get().chosen === chosen) set({ data })
    }
    return null
  },
  forgetFact: async (id, confirm) => {
    const r = await sendJson(ForgetAnswer, `/api/memory/facts/${encodeURIComponent(id)}/forget`, { confirm })
    const chosen = get().chosen
    if (confirm && chosen !== null) {
      const data = await getJson(Inspect, `/api/memory/inspect?entity=${encodeURIComponent(chosen)}`).catch(
        () => null,
      )
      if (data !== null && get().chosen === chosen) set({ data })
    }
    return r
  },
}))

declare global {
  interface Window {
    /** the Recall Log's and Memory Inspector's stores, for the screenshot scripts (scripts/p4_shots.mjs) */
    __cortexYou?: { log: typeof useRecallLog; memory: typeof useMemoryInspector }
  }
}
if (typeof window !== 'undefined') window.__cortexYou = { log: useRecallLog, memory: useMemoryInspector }
