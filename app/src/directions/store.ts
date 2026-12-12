// State of Lab → Directions: the filter row, the two columns as the service gave them last, and
// the card that stands open with its evidence. Every action goes to the service; its answer is
// what is shown.
import { z, ZodError } from 'zod'
import { create } from 'zustand'
import { whenRecordOpen } from '../boot/flow'
import { ApiError, getJson, sendJson } from '../lib/api'
import { Detail, Page, reason, type StatusFilter } from './model'

const Any = z.unknown()

function why(e: unknown): string {
  const code = e instanceof ApiError ? e.code : e instanceof ZodError ? 'FORMAT' : 'INTERNAL'
  return reason(code, e instanceof ApiError ? e.message : 'Something went wrong.')
}

export interface Filter {
  status: StatusFilter
  kind: string
  project: string
  q: string
}

export const START: Filter = { status: 'open', kind: 'all', project: 'all', q: '' }

/** The optional fields of "Add a direction" for a hypothesis (spec 24 §4.1). */
export interface CheckDate {
  holds_if: string
  check_by: string
  probability: number | null
}

function query(f: Filter): string {
  const p = new URLSearchParams({ status: f.status, kind: f.kind, project: f.project, q: f.q.trim() })
  return p.toString()
}

interface DirectionsState {
  filter: Filter
  data: Page | null
  /** No answer to the current question yet. */
  loading: boolean
  error: string | null
  /** The card that stands open (`dir_…` or `dead_…`) and what was read for it. */
  openId: string | null
  detail: Detail | null
  detailError: string | null
  load: () => Promise<void>
  setFilter: (f: Partial<Filter>) => void
  open: (id: string | null) => Promise<void>
  /**
   * Returns the reason when it failed. With a check date (spec 24 §4.1) the sentence is sealed as a
   * prediction in its fixed lines.
   */
  add: (statement: string, kind: string, check?: CheckDate) => Promise<string | null>
  record: (id: string, result: string, text: string, evidence: string[]) => Promise<string | null>
  remove: (id: string) => Promise<string | null>
  /** New words for a direction or a dead end; the sealed first entry stays as it is. */
  edit: (id: string, statement: string) => Promise<string | null>
  /** A direction with an outcome is open again; the outcome stays as a dated entry. */
  reopen: (id: string) => Promise<string | null>
}

async function change(
  id: string,
  body: Record<string, string>,
  after: (detail: Detail) => Promise<void>,
): Promise<string | null> {
  const path = id.startsWith('dead_') ? 'dead-ends' : 'directions'
  try {
    const detail = await sendJson(Detail, `/api/${path}/${encodeURIComponent(id)}`, body, 'PATCH')
    await after(detail)
    return null
  } catch (e) {
    return why(e)
  }
}

// the newest question wins: an older answer that arrives late is dropped
let asked = 0

export const useDirections = create<DirectionsState>((set, get) => ({
  filter: START,
  data: null,
  loading: true,
  error: null,
  openId: null,
  detail: null,
  detailError: null,
  load: async () => {
    const mine = ++asked
    // nothing of the record is asked for before the sign-in (21 §0.2)
    await whenRecordOpen()
    try {
      const data = await getJson(Page, `/api/directions?${query(get().filter)}`)
      if (mine === asked) set({ data, loading: false, error: null })
    } catch (e) {
      if (mine === asked) set({ loading: false, error: why(e) })
    }
  },
  setFilter: (f) => {
    set((st) => ({ filter: { ...st.filter, ...f }, loading: true }))
    void get().load()
  },
  open: async (id) => {
    if (id === null || id === get().openId) {
      set({ openId: null, detail: null, detailError: null })
      return
    }
    set({ openId: id, detail: null, detailError: null })
    const path = id.startsWith('dead_') ? 'dead-ends' : 'directions'
    try {
      const detail = await getJson(Detail, `/api/${path}/${encodeURIComponent(id)}`)
      if (get().openId === id) set({ detail })
    } catch (e) {
      if (get().openId === id) set({ detailError: why(e) })
    }
  },
  add: async (statement, kind, check) => {
    try {
      await sendJson(
        Any,
        '/api/directions',
        check === undefined
          ? { statement, kind }
          : {
              statement,
              kind,
              holds_if: check.holds_if,
              check_by: check.check_by,
              ...(check.probability === null ? {} : { probability: check.probability }),
            },
      )
      await get().load()
      return null
    } catch (e) {
      return why(e)
    }
  },
  record: async (id, result, text, evidence) => {
    try {
      const detail = await sendJson(Detail, `/api/directions/${encodeURIComponent(id)}/outcome`, {
        result,
        text,
        evidence,
      })
      if (get().openId === id) set({ detail })
      await get().load()
      return null
    } catch (e) {
      return why(e)
    }
  },
  edit: (id, statement) =>
    change(id, { statement }, async (detail) => {
      if (get().openId === id) set({ detail })
      await get().load()
    }),
  reopen: (id) =>
    change(id, { status: 'open' }, async (detail) => {
      if (get().openId === id) set({ detail })
      await get().load()
    }),
  remove: async (id) => {
    const path = id.startsWith('dead_') ? 'dead-ends' : 'directions'
    try {
      await sendJson(Any, `/api/${path}/${encodeURIComponent(id)}`, {}, 'DELETE')
      if (get().openId === id) set({ openId: null, detail: null })
      await get().load()
      return null
    } catch (e) {
      return why(e)
    }
  },
}))
