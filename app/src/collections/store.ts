// State of Navigator → Collections (02 §4, 08 §5.21): the types with their counts, the query on
// view, the view, and the history of one cell. Every value change goes to the service (a sealed
// entry); the answer is read again so cells, rollups and ghost values are the service's.
import { create } from 'zustand'
import { whenRecordOpen } from '../boot/flow'
import { ApiError } from '../lib/api'
import { collectionsApi, type Answer, type History, type Saved, type TypeInfo } from '../superset/api'
import type { View } from './model'

const why = (e: unknown): string => (e instanceof ApiError ? e.message : 'Something went wrong.')

interface CollectionsState {
  types: TypeInfo[]
  saved: Saved[]
  type: string | null
  q: string
  sort: string[]
  view: View
  boardBy: string | null
  calendarBy: string | null
  answer: Answer | null
  loading: boolean
  error: string | null
  toast: string | null
  history: { entity: string; field: string; label: string; rows: History } | null
  load: () => Promise<void>
  choose: (type: string) => Promise<void>
  setQuery: (q: string) => Promise<void>
  setView: (v: View) => void
  setSort: (s: string[]) => Promise<void>
  setBoardBy: (k: string) => void
  refresh: () => Promise<void>
  set: (entity: string, field: string, value: unknown) => Promise<boolean>
  accept: (valueId: string) => Promise<void>
  reject: (valueId: string) => Promise<void>
  openHistory: (entity: string, field: string, label: string) => Promise<void>
  closeHistory: () => void
  create: (name: string) => Promise<void>
  fill: () => Promise<void>
  saveView: (name: string) => Promise<void>
  openSaved: (s: Saved) => Promise<void>
  exportAs: (f: 'csv' | 'md' | 'json') => Promise<string | null>
}

export const useCollections = create<CollectionsState>((set, get) => {
  const typeQuery = (): string => {
    const t = get().types.find((x) => x.key === get().type)
    const base = t === undefined ? '' : `type:${t.label.includes(' ') ? `"${t.label}"` : t.label}`
    return [base, get().q].filter((x) => x.trim() !== '').join(' ')
  }
  return {
    types: [],
    saved: [],
    type: null,
    q: '',
    sort: [],
    view: 'table',
    boardBy: null,
    calendarBy: null,
    answer: null,
    loading: false,
    error: null,
    toast: null,
    history: null,
    load: async () => {
      await whenRecordOpen()
      try {
        const [t, s] = await Promise.all([collectionsApi.types(), collectionsApi.saved()])
        set({ types: t.types, saved: s.collections })
        const cur = get().type
        const first = t.types.find((x) => x.count > 0) ?? t.types[0]
        if (cur === null && first !== undefined) set({ type: first.key })
        await get().refresh()
      } catch (e) {
        set({ error: why(e) })
      }
    },
    choose: async (type) => {
      set({ type, history: null, boardBy: null, calendarBy: null })
      await get().refresh()
    },
    setQuery: async (q) => {
      set({ q })
      await get().refresh()
    },
    setView: (v) => {
      set({ view: v })
    },
    setSort: async (s) => {
      set({ sort: s })
      await get().refresh()
    },
    setBoardBy: (k) => {
      set({ boardBy: k })
    },
    refresh: async () => {
      set({ loading: true })
      try {
        const a = await collectionsApi.query({ q: typeQuery(), sort: get().sort, limit: 100_000 })
        // above 2,000 entries the List view opens first (02 §4.5)
        const view = a.view_hint === 'list' && get().answer === null ? 'list' : get().view
        set({ answer: a, loading: false, error: null, view })
      } catch (e) {
        set({ loading: false, error: why(e) })
      }
    },
    set: async (entity, field, value) => {
      try {
        const r = await collectionsApi.set(entity, field, value)
        set({ toast: r.changed ? `Sealed · #${String(r.ledger_seq ?? '')}` : null })
        await get().refresh()
        return true
      } catch (e) {
        set({ toast: why(e) })
        return false
      }
    },
    accept: async (valueId) => {
      try {
        await collectionsApi.accept(valueId)
        set({ toast: 'Accepted' })
        await get().refresh()
      } catch (e) {
        set({ toast: why(e) })
      }
    },
    reject: async (valueId) => {
      try {
        await collectionsApi.reject(valueId)
        set({ toast: 'Rejected · not suggested again' })
        await get().refresh()
      } catch (e) {
        set({ toast: why(e) })
      }
    },
    openHistory: async (entity, field, label) => {
      try {
        const h = await collectionsApi.history(entity, field)
        set({ history: { entity, field, label, rows: h.history } })
      } catch (e) {
        set({ toast: why(e) })
      }
    },
    closeHistory: () => {
      set({ history: null })
    },
    create: async (name) => {
      const t = get().type
      if (t === null || name.trim() === '') return
      try {
        await collectionsApi.create(t, name)
        await get().load()
      } catch (e) {
        set({ toast: why(e) })
      }
    },
    fill: async () => {
      const t = get().type
      if (t === null) return
      set({ toast: 'Reading the record…' })
      try {
        const r = await collectionsApi.fill(t)
        set({
          toast: `${String(r.proposed)} values found in ${String(r.entities)} entries · ${String(r.set)} set · ${String(r.asked)} to check`,
        })
        await get().refresh()
      } catch (e) {
        set({ toast: why(e) })
      }
    },
    saveView: async (name) => {
      try {
        await collectionsApi.save(name, { q: typeQuery(), sort: get().sort }, get().view, {
          board_by: get().boardBy,
          calendar_by: get().calendarBy,
        })
        const s = await collectionsApi.saved()
        set({ saved: s.collections, toast: 'Saved' })
      } catch (e) {
        set({ toast: why(e) })
      }
    },
    openSaved: async (s) => {
      const q = s.query.q ?? ''
      const m = /type:("([^"]+)"|\S+)/.exec(q)
      const label = m?.[2] ?? m?.[1] ?? null
      const t = get().types.find((x) => x.label === label || x.key === label)
      set({
        type: t?.key ?? null,
        q: q.replace(/type:("[^"]+"|\S+)\s*/, '').trim(),
        sort: s.query.sort ?? [],
        view:
          (['table', 'board', 'calendar', 'gallery', 'list'] as const).find((v) => v === s.view) ?? 'table',
        boardBy: typeof s.view_config['board_by'] === 'string' ? s.view_config['board_by'] : null,
      })
      await get().refresh()
    },
    exportAs: async (f) => {
      try {
        return (await collectionsApi.exportAs({ q: typeQuery(), sort: get().sort }, f)).text
      } catch (e) {
        set({ toast: why(e) })
        return null
      }
    },
  }
})
