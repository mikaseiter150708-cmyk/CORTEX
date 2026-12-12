// State of the phase-6 pages: what the service answered last. Nothing is asked before the sign-in
// (`whenRecordOpen`, boot/flow.ts); every change goes to the service and its answer is shown.
import { z, ZodError } from 'zod'
import { create } from 'zustand'
import { whenRecordOpen } from '../boot/flow'
import { ApiError, getJson, sendJson } from '../lib/api'
import { Captured, Energy, Lookback, Note, Saved, Suggest, TodayAnswer, Versions, type Brief } from './model'

const Any = z.unknown()

export function why(e: unknown): string {
  if (e instanceof ApiError) return e.message
  if (e instanceof ZodError) return 'The answer had an unexpected form.'
  return 'Something went wrong.'
}

// ---------------------------------------------------------------- Today

interface TodayState {
  brief: Brief | null
  loading: boolean
  writing: boolean
  error: string | null
  load: () => Promise<void>
  write: () => Promise<void>
  seen: () => Promise<void>
  bridge: (id: string, useful: boolean) => Promise<string | null>
}

export const useToday = create<TodayState>((set, get) => ({
  brief: null,
  loading: false,
  writing: false,
  error: null,
  load: async () => {
    await whenRecordOpen()
    set({ loading: true, error: null })
    try {
      const a = await getJson(TodayAnswer, '/api/today')
      set({ brief: a.brief, loading: false })
    } catch (e) {
      set({ error: why(e), loading: false })
    }
  },
  write: async () => {
    await whenRecordOpen()
    set({ writing: true, error: null })
    try {
      const a = await sendJson(TodayAnswer, '/api/today/write', {})
      set({ brief: a.brief, writing: false })
    } catch (e) {
      set({ error: why(e), writing: false })
    }
  },
  seen: async () => {
    const b = get().brief
    if (b === null) return
    try {
      await sendJson(Any, '/api/today/seen', { day: b.day })
      set({ brief: { ...b, seen_at: Date.now() } })
    } catch (e) {
      set({ error: why(e) })
    }
  },
  bridge: async (id, useful) => {
    try {
      await sendJson(Any, `/api/bridges/${encodeURIComponent(id)}/feedback`, { useful })
      const b = get().brief
      if (b !== null)
        set({
          brief: { ...b, unconnected_thoughts: b.unconnected_thoughts.filter((t) => t.bridge_id !== id) },
        })
      return null
    } catch (e) {
      return why(e)
    }
  },
}))

// ---------------------------------------------------------------- Looking back

interface LookState {
  data: Lookback | null
  error: string | null
  load: () => Promise<void>
}

export const useLookback = create<LookState>((set) => ({
  data: null,
  error: null,
  load: async () => {
    await whenRecordOpen()
    try {
      set({ data: await getJson(Lookback, '/api/lookback'), error: null })
    } catch (e) {
      set({ error: why(e) })
    }
  },
}))

// ---------------------------------------------------------------- Quick capture

interface CaptureState {
  open: boolean
  text: string
  /** "Sealed · 19:02" for a second after saving. */
  done: string | null
  error: string | null
  setOpen: (o: boolean) => void
  setText: (t: string) => void
  save: () => Promise<boolean>
}

export const useCapture = create<CaptureState>((set, get) => ({
  open: false,
  text: '',
  done: null,
  error: null,
  setOpen: (o) => {
    set({ open: o, error: null, done: null })
  },
  setText: (t) => {
    set({ text: t, error: null })
  },
  save: async () => {
    const text = get().text
    if (text.trim() === '') return false
    try {
      const c = await sendJson(Captured, '/api/capture', { text })
      // the text is only cleared once it is sealed (08 §5.13: on failure it is kept)
      set({ text: '', done: c.confirmation, error: null })
      return true
    } catch {
      set({ error: 'Could not save. Your text is kept here.' })
      return false
    }
  },
}))

// ---------------------------------------------------------------- Write editor

let creating: Promise<void> | null = null

type SaveState = 'idle' | 'saving' | 'saved' | 'error'

interface WriteState {
  note: Note | null
  title: string
  body: string
  status: SaveState
  savedAt: number | null
  reason: string
  /** The other text after a conflict ("This note changed outside cortex."). */
  theirs: string | null
  versions: z.infer<typeof Versions>['versions']
  open: (id: string) => Promise<void>
  create: () => Promise<void>
  edit: (title: string, body: string) => void
  save: (keepMine?: boolean) => Promise<void>
  takeTheirs: () => void
  suggest: (q: string, kind: 'note' | 'tag') => Promise<z.infer<typeof Suggest>>
  loadVersions: () => Promise<void>
}

export const useWrite = create<WriteState>((set, get) => ({
  note: null,
  title: '',
  body: '',
  status: 'idle',
  savedAt: null,
  reason: '',
  theirs: null,
  versions: [],
  open: async (id) => {
    await whenRecordOpen()
    const n = await getJson(Note, `/api/write/notes/${encodeURIComponent(id)}`)
    set({
      note: n,
      // a fresh note is "Untitled" in the record; the field shows the placeholder instead
      title: n.title === 'Untitled' && n.body === '' ? '' : n.title,
      body: n.body,
      status: 'idle',
      theirs: n.changed_outside ?? null,
      versions: [],
    })
  },
  create: () => {
    // one new note at a time (React runs a mount effect twice in development)
    creating ??= (async () => {
      await whenRecordOpen()
      const r = await sendJson(z.object({ id: z.string() }), '/api/write/notes', { title: '', body: '' })
      await get().open(r.id)
    })().finally(() => {
      creating = null
    })
    return creating
  },
  edit: (title, body) => {
    set({ title, body })
  },
  save: async (keepMine = false) => {
    const { note, title, body } = get()
    if (note === null) return
    set({ status: 'saving' })
    try {
      const r = await sendJson(
        Saved,
        `/api/write/notes/${encodeURIComponent(note.id)}`,
        { title, body, base: note.version, keep_mine: keepMine },
        'PUT',
      )
      set({
        note: { ...note, version: r.version, title, body },
        status: 'saved',
        savedAt: Date.now(),
        theirs: null,
      })
    } catch (e) {
      if (e instanceof ApiError && e.code === 'CONFLICT') {
        // read the other text again: the service keeps it
        const fresh = await getJson(Note, `/api/write/notes/${encodeURIComponent(note.id)}`).catch(() => null)
        set({
          status: 'error',
          reason: 'changed elsewhere',
          theirs: fresh?.changed_outside ?? fresh?.body ?? null,
          note: fresh === null ? note : { ...note, version: fresh.version },
        })
      } else {
        set({ status: 'error', reason: why(e) })
      }
    }
  },
  takeTheirs: () => {
    const t = get().theirs
    if (t !== null) set({ body: t, theirs: null })
  },
  suggest: async (q, kind) => {
    try {
      return await getJson(Suggest, `/api/write/suggest?kind=${kind}&q=${encodeURIComponent(q)}`)
    } catch {
      return {}
    }
  },
  loadVersions: async () => {
    const n = get().note
    if (n === null) return
    const v = await getJson(Versions, `/api/write/notes/${encodeURIComponent(n.id)}/versions`)
    // an answer for a note that is no longer open is dropped (two notes' "v1" stood in one history,
    // critic A finding 11); one row per version
    if (get().note?.id !== n.id) return
    const one = new Map<number, (typeof v.versions)[number]>()
    for (const x of v.versions) if (!one.has(x.version)) one.set(x.version, x)
    set({ versions: [...one.values()] })
  },
}))

// ---------------------------------------------------------------- Energy (Pulse)

interface EnergyState {
  data: Energy | null
  error: string | null
  load: () => Promise<void>
}

export const useEnergy = create<EnergyState>((set) => ({
  data: null,
  error: null,
  load: async () => {
    await whenRecordOpen()
    try {
      set({ data: await getJson(Energy, '/api/energy'), error: null })
    } catch (e) {
      set({ error: why(e) })
    }
  },
}))
