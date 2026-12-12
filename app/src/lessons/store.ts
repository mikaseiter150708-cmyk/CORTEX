// State of the Lessons page: the list for the filter, the open lesson, what an action answered.
// Every action goes to the service and its answer replaces what is shown.
import { z } from 'zod'
import { create } from 'zustand'
import { recordOpen } from '../boot/flow'
import { ApiError, getJson, sendConfirmed, sendJson } from '../lib/api'
import { LessonDetail, LessonList, START, listQuery, type Filter } from './model'

const One = z.object({ lesson: LessonDetail })

const message = (e: unknown): string => (e instanceof ApiError ? e.message : 'Something went wrong.')

interface LessonsState {
  filter: Filter
  view: 'cards' | 'table'
  data: LessonList | null
  /** The first answer has not arrived yet. */
  loading: boolean
  error: string | null
  selected: string | null
  detail: LessonDetail | null
  detailError: string | null
  /** An action is on its way. */
  busy: boolean
  /** What the last action answered when it failed. */
  actionError: string | null
  setFilter: (f: Partial<Filter>) => void
  setView: (v: 'cards' | 'table') => void
  load: () => Promise<void>
  select: (id: string | null) => Promise<void>
  act: (action: 'confirm' | 'archive' | 'restore') => Promise<void>
  save: (body: Record<string, string>) => Promise<boolean>
}

let asked = 0

export const useLessons = create<LessonsState>((set, get) => ({
  filter: START,
  view: 'cards',
  data: null,
  loading: true,
  error: null,
  selected: null,
  detail: null,
  detailError: null,
  busy: false,
  actionError: null,
  setFilter: (f) => {
    set((st) => ({ filter: { ...st.filter, ...f } }))
    void get().load()
  },
  setView: (v) => {
    set({ view: v })
  },
  load: async () => {
    // nothing of the record is asked for before the sign-in (spec 21)
    if (!recordOpen()) return
    const mine = ++asked
    try {
      const data = await getJson(LessonList, `/api/lessons?${listQuery(get().filter)}`)
      if (mine === asked) set({ data, loading: false, error: null })
    } catch (e) {
      if (mine === asked) set({ loading: false, error: message(e) })
    }
  },
  select: async (id) => {
    set({ selected: id, detailError: null, actionError: null })
    if (id === null) {
      set({ detail: null })
      return
    }
    if (get().detail?.id !== id) set({ detail: null })
    if (!recordOpen()) return
    try {
      const r = await getJson(One, `/api/lessons/${encodeURIComponent(id)}`)
      if (get().selected === id) set({ detail: r.lesson })
    } catch (e) {
      if (get().selected === id) set({ detailError: message(e) })
    }
  },
  act: async (action) => {
    const id = get().selected
    if (id === null || get().busy) return
    set({ busy: true, actionError: null })
    try {
      const r = await sendJson(One, `/api/lessons/${encodeURIComponent(id)}/${action}`, {})
      if (get().selected === id) set({ detail: r.lesson })
    } catch (e) {
      set({ actionError: message(e) })
    }
    set({ busy: false })
    await get().load()
  },
  save: async (body) => {
    const id = get().selected
    if (id === null || get().busy) return false
    set({ busy: true, actionError: null })
    let ok = true
    try {
      const r = await sendConfirmed(One, `/api/lessons/${encodeURIComponent(id)}`, body, 'PATCH')
      if (get().selected === id) set({ detail: r.lesson })
    } catch (e) {
      ok = false
      set({ actionError: message(e) })
    }
    set({ busy: false })
    await get().load()
    return ok
  },
}))
