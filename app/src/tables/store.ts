// State of Numbers → table builder (08 §5.15) and of SAVED TABLES (§5.1 item 9): the configuration,
// the table the service counted for it, the saved tables, and the last export. Every number comes from
// the service (`/api/tables/*`); nothing of the record is asked for before the sign-in (21 §0.2).
import { z, ZodError } from 'zod'
import { create } from 'zustand'
import { whenRecordOpen } from '../boot/flow'
import { ApiError, getJson, sendConfirmed, sendJson } from '../lib/api'
import {
  DEFAULT_CONFIG,
  readView,
  SavedList,
  SavedOne,
  Table,
  tableTitle,
  Values,
  Written,
  type Config,
  type Dim,
  type Form,
  type Saved,
  type Scale,
  type Value1,
  type ViewConfig,
} from './model'

const why = (e: unknown): string =>
  e instanceof ApiError
    ? e.message
    : e instanceof ZodError
      ? 'The service answered in a form this page does not know.'
      : 'Something went wrong.'

/** A raw POST (pictures): the same door as `lib/api`, with the token of the window when there is one. */
async function postBytes(path: string, body: Blob, type: string): Promise<unknown> {
  const base = window.__CORTEX_API__?.url ?? ''
  const h: Record<string, string> = { 'Content-Type': type }
  const t = window.__CORTEX_API__?.token
  if (t !== undefined) h['x-cortex-token'] = t
  let res: Response
  try {
    res = await fetch(base + path, { method: 'POST', headers: h, body })
  } catch {
    throw new ApiError('CORTEX_UNAVAILABLE', 'The CORTEX service is not running.')
  }
  if (res.status === 423) window.dispatchEvent(new Event('cortex:locked'))
  const v: unknown = await res.json().catch(() => null)
  if (!res.ok) {
    const e = (v as { error?: { code?: string; message?: string } } | null)?.error
    throw new ApiError(e?.code ?? 'INTERNAL', e?.message ?? `HTTP ${String(res.status)}`)
  }
  return v
}

/** The link that offers a saved export (the service serves only files it wrote). */
export function exportUrl(file: string): string {
  return `${window.__CORTEX_API__?.url ?? ''}/api/tables/exports/${encodeURIComponent(file)}`
}

/** Write rows as CSV into the record's `exports/` folder. */
export async function exportRows(name: string, rows: string[][]): Promise<Written> {
  await whenRecordOpen()
  return sendConfirmed(Written, '/api/tables/export', { name, rows })
}

/** Write a picture (PNG or SVG) the page drew into `exports/`. */
export async function exportPicture(name: string, format: 'png' | 'svg', body: Blob): Promise<Written> {
  await whenRecordOpen()
  const q = `format=${format}&name=${encodeURIComponent(name)}`
  return Written.parse(
    await postBytes(
      `/api/tables/export/picture?${q}`,
      body,
      format === 'png' ? 'image/png' : 'image/svg+xml',
    ),
  )
}

export interface Toast {
  text: string
  file: string | null
  error: boolean
  /** The panel whose export this was. */
  where: 'lens' | 'builder'
}

/** Which axis SHOW OR HIDE and MERGE AND FOLD work on. */
export type Side = 'across' | 'down'

interface TablesState {
  config: Config
  form: Form
  scale: Scale
  /** Waves smoothing 0…1. */
  smoothing: number
  side: Side
  /** Keys chosen in MERGE AND FOLD. */
  chosen: string[]
  table: Table | null
  loading: boolean
  error: string | null
  /** Values of the filter's property, with counts. */
  filterValues: Value1[]
  saved: Saved[]
  savedError: string | null
  /** The saved table on screen, if it was opened from SAVED TABLES. */
  openId: string | null
  toast: Toast | null
  /** Bumped when the morph should play again (form or data changed). */
  morph: number
  setConfig: (c: Config) => void
  setForm: (f: Form) => void
  setScale: (s: Scale) => void
  setSmoothing: (v: number) => void
  setSide: (s: Side) => void
  toggleChosen: (key: string) => void
  count: () => Promise<void>
  loadFilterValues: (dim: Dim) => Promise<void>
  loadSaved: () => Promise<void>
  save: (name: string, view?: ViewConfig) => Promise<boolean>
  rename: (id: string, name: string) => Promise<boolean>
  duplicate: (id: string) => Promise<void>
  remove: (id: string) => Promise<void>
  /** Open a saved table of the builder (a view of the lens is opened by the lens). */
  open: (s: Saved) => boolean
  /** CSV of the table, counted again by the service so the file holds the service's numbers. */
  exportCsv: () => Promise<Written>
  showToast: (t: Toast | null) => void
}

let seq = 0

export const useTables = create<TablesState>((set, get) => ({
  config: DEFAULT_CONFIG,
  form: 'columns',
  scale: 'linear',
  smoothing: 0.5,
  side: 'down',
  chosen: [],
  table: null,
  loading: true,
  error: null,
  filterValues: [],
  saved: [],
  savedError: null,
  openId: null,
  toast: null,
  morph: 0,
  setConfig: (c) => {
    set({ config: c, chosen: [] })
    void get().count()
  },
  setForm: (f) => {
    if (f === get().form) return
    set((st) => ({ form: f, morph: st.morph + 1 }))
  },
  setScale: (s) => {
    set({ scale: s })
  },
  setSmoothing: (v) => {
    set({ smoothing: Math.min(1, Math.max(0, v)) })
  },
  setSide: (s) => {
    set({ side: s, chosen: [] })
  },
  toggleChosen: (key) => {
    const c = get().chosen
    set({ chosen: c.includes(key) ? c.filter((k) => k !== key) : [...c, key] })
  },
  count: async () => {
    await whenRecordOpen()
    const mine = ++seq
    set({ loading: true })
    try {
      const t = await sendJson(Table, '/api/tables/count', get().config)
      // a later change answered first: keep the newest
      if (mine !== seq) return
      // new numbers grow in again (the morph of the motion mode)
      set((st) => ({ table: t, loading: false, error: null, morph: st.morph + 1 }))
    } catch (e) {
      if (mine === seq) set({ loading: false, error: why(e) })
    }
  },
  loadFilterValues: async (dim) => {
    await whenRecordOpen()
    try {
      const v = await getJson(Values, `/api/tables/values?dim=${dim}&limit=200`)
      set({ filterValues: v.values })
    } catch (e) {
      set({ filterValues: [], error: why(e) })
    }
  },
  loadSaved: async () => {
    await whenRecordOpen()
    try {
      const v = await getJson(SavedList, '/api/tables/saved')
      set({ saved: v.tables, savedError: null })
    } catch (e) {
      set({ savedError: why(e) })
    }
  },
  save: async (name, view) => {
    const st = get()
    const view_config: ViewConfig = view ?? {
      kind: 'table',
      table: st.config,
      form: st.form,
      scale: st.scale,
      smoothing: st.smoothing,
    }
    try {
      const v = await sendJson(SavedOne, '/api/tables/saved', { name, view_config })
      set({ openId: view === undefined ? v.table.id : get().openId, savedError: null })
      await get().loadSaved()
      return true
    } catch (e) {
      set({ savedError: why(e) })
      return false
    }
  },
  rename: async (id, name) => {
    try {
      await sendJson(SavedOne, `/api/tables/saved/${encodeURIComponent(id)}`, { name }, 'PATCH')
      await get().loadSaved()
      return true
    } catch (e) {
      set({ savedError: why(e) })
      return false
    }
  },
  duplicate: async (id) => {
    try {
      await sendJson(SavedOne, `/api/tables/saved/${encodeURIComponent(id)}/duplicate`, {})
      await get().loadSaved()
    } catch (e) {
      set({ savedError: why(e) })
    }
  },
  remove: async (id) => {
    try {
      await sendJson(z.unknown(), `/api/tables/saved/${encodeURIComponent(id)}`, {}, 'DELETE')
      if (get().openId === id) set({ openId: null })
      await get().loadSaved()
    } catch (e) {
      set({ savedError: why(e) })
    }
  },
  open: (s) => {
    const v = readView(s.view_config)
    if (v?.kind !== 'table') return false
    set((st) => ({
      config: v.table,
      form: v.form,
      scale: v.scale ?? 'linear',
      smoothing: v.smoothing ?? 0,
      openId: s.id,
      chosen: [],
      morph: st.morph + 1,
    }))
    void get().count()
    return true
  },
  exportCsv: () =>
    sendConfirmed(Written, '/api/tables/export', { name: tableTitle(get().config), table: get().config }),
  showToast: (t) => {
    set({ toast: t })
  },
}))
