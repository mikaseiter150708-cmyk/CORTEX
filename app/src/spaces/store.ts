// State of Navigator → Spaces: the list as the service gave it last. Every change goes to the
// service and its answer replaces what is shown; nothing is guessed here.
import { z, ZodError } from 'zod'
import { create } from 'zustand'
import { whenRecordOpen } from '../boot/flow'
import { ApiError, getJson, sendConfirmed, sendJson } from '../lib/api'
import { reason, Space, Spaces, type AiAccess } from './model'

const One = z.object({ space: Space })
const Any = z.unknown()

function why(e: unknown): { code: string; text: string } {
  const code = e instanceof ApiError ? e.code : e instanceof ZodError ? 'FORMAT' : 'INTERNAL'
  return { code, text: reason(code, e instanceof ApiError ? e.message : 'Something went wrong.') }
}

export interface SpacePatch {
  name?: string
  description?: string
  color?: string
  ai_access?: AiAccess
  sealed?: boolean
  confirm?: boolean
}

interface SpacesState {
  data: Spaces | null
  /** The first load has not answered yet. */
  loading: boolean
  /** The list could not be read. */
  error: string | null
  /** What the last change answered when it failed, by space id (`new` for "New space"). */
  rowError: Record<string, string>
  /** A space whose opening to every AI waits for the person's yes. */
  asking: string | null
  load: () => Promise<void>
  create: (name: string) => Promise<boolean>
  patch: (id: string, body: SpacePatch) => Promise<boolean>
  remove: (id: string) => Promise<void>
  reorder: (ids: string[]) => Promise<void>
  setAsking: (id: string | null) => void
  clearError: (id: string) => void
}

export const useSpaces = create<SpacesState>((set, get) => {
  const failed = (id: string, e: unknown): void => {
    set((st) => ({ rowError: { ...st.rowError, [id]: why(e).text } }))
  }
  const fine = (id: string): void => {
    set((st) => ({ rowError: { ...st.rowError, [id]: '' } }))
  }
  return {
    data: null,
    loading: true,
    error: null,
    rowError: {},
    asking: null,
    load: async () => {
      // nothing of the record is asked for before the sign-in (21 §0.2)
      await whenRecordOpen()
      try {
        const data = await getJson(Spaces, '/api/spaces')
        set({ data, loading: false, error: null })
      } catch (e) {
        set({ loading: false, error: why(e).text })
      }
    },
    create: async (name) => {
      try {
        await sendJson(One, '/api/spaces', { name })
        fine('new')
        await get().load()
        return true
      } catch (e) {
        failed('new', e)
        return false
      }
    },
    patch: async (id, body) => {
      try {
        await sendConfirmed(One, `/api/spaces/${encodeURIComponent(id)}`, body, 'PATCH')
        fine(id)
        set({ asking: null })
        await get().load()
        return true
      } catch (e) {
        // the service asks before a sensitive space is opened to every AI (08 §5.6)
        if (e instanceof ApiError && e.code === 'NEEDS_CONFIRMATION' && body.ai_access === 'all') {
          set({ asking: id })
          return false
        }
        failed(id, e)
        await get().load()
        return false
      }
    },
    remove: async (id) => {
      try {
        await sendConfirmed(Any, `/api/spaces/${encodeURIComponent(id)}`, {}, 'DELETE')
        fine(id)
      } catch (e) {
        failed(id, e)
      }
      await get().load()
    },
    reorder: async (ids) => {
      // the rows move at once; the answer of the service is what stays
      const before = get().data
      if (before !== null) {
        const by = new Map(before.spaces.map((s) => [s.id, s]))
        const spaces = ids.flatMap((id) => by.get(id) ?? [])
        if (spaces.length === before.spaces.length) set({ data: { ...before, spaces } })
      }
      try {
        const data = await sendJson(Spaces, '/api/spaces/order', { ids })
        set({ data, error: null })
      } catch (e) {
        set({ data: before, error: why(e).text })
      }
    },
    setAsking: (id) => {
      set({ asking: id })
    },
    clearError: (id) => {
      fine(id)
    },
  }
})
