// State of Settings → Advanced, Memory: the last answer of `GET /api/memory` as the page shows it.
// While the page is open the answer is asked for every 2 s; closing the page ends that (20 §3.7).
import { ZodError } from 'zod'
import { create } from 'zustand'
import { ApiError, getJson } from '../lib/api'
import { notePressure } from '../lib/pressure'
import { Memory, reason, view, type MemoryView } from './model'

/** How often the numbers are read while the page is open. */
export const REFRESH_MS = 2000

export interface MemoryError {
  /** One sentence for the person. */
  text: string
  /** The service's error code, for "Details". */
  code: string
  at: number
}

interface MemoryState {
  data: MemoryView | null
  /** No answer yet. */
  loading: boolean
  error: MemoryError | null
  load: () => Promise<void>
}

let asking = false

export const useMemory = create<MemoryState>((set) => ({
  data: null,
  loading: true,
  error: null,
  load: async () => {
    // an answer slower than the refresh must not pile up questions
    if (asking) return
    asking = true
    try {
      const data = view(await getJson(Memory, '/api/memory'))
      if (data.pressure !== null) notePressure({ level: data.pressure })
      set({ data, loading: false, error: null })
    } catch (e) {
      const code = e instanceof ApiError ? e.code : e instanceof ZodError ? 'FORMAT' : 'INTERNAL'
      const message = e instanceof ApiError ? e.message : 'Something went wrong.'
      // numbers that no longer follow the service are not shown as if they did
      set({ data: null, loading: false, error: { text: reason(code, message), code, at: Date.now() } })
    } finally {
      asking = false
    }
  },
}))

/**
 * Reads the memory now and then every 2 s until the returned function is called. Nothing is asked
 * while the window is hidden or after an error (Retry asks again); `#static` (screenshots, tests of
 * the page) asks once.
 */
export function watchMemory(): () => void {
  const ask = (): void => {
    void useMemory.getState().load()
  }
  ask()
  const once = new URLSearchParams(window.location.hash.slice(1)).has('static')
  const tick = (): void => {
    if (!document.hidden && useMemory.getState().error === null) ask()
  }
  const timer = once ? 0 : window.setInterval(tick, REFRESH_MS)
  if (!once) document.addEventListener('visibilitychange', tick)
  return () => {
    window.clearInterval(timer)
    document.removeEventListener('visibilitychange', tick)
    // the next visit starts from a fresh answer, not from numbers of the last one
    useMemory.setState({ data: null, loading: true, error: null })
  }
}
