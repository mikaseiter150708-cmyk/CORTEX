// State of the Pulse page: the last snapshot of `GET /api/pulse`, and the wall mode (12 §1, §5).
// Nothing of the record is asked for before the sign-in (spec 21, `recordOpen`).
import { create } from 'zustand'
import { recordOpen } from '../boot/flow'
import { ApiError, getJson } from '../lib/api'
import { Pulse } from './model'

const message = (e: unknown): string => (e instanceof ApiError ? e.message : 'Something went wrong.')

interface PulseState {
  data: Pulse | null
  loading: boolean
  error: string | null
  /** Wall mode: the page fills the window, the cursor hides after 3 s (12 §5). */
  wall: boolean
  load: () => Promise<void>
  setWall: (on: boolean) => void
}

let asked = 0

export const usePulse = create<PulseState>((set) => ({
  data: null,
  loading: true,
  error: null,
  wall: false,
  load: async () => {
    if (!recordOpen()) return
    const mine = ++asked
    try {
      const data = await getJson(Pulse, '/api/pulse')
      if (mine === asked) set({ data, loading: false, error: null })
    } catch (e) {
      if (mine === asked) set({ loading: false, error: message(e) })
    }
  },
  setWall: (on) => {
    set({ wall: on })
  },
}))
