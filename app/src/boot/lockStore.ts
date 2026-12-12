// The lock's state as the page last heard it (`GET /api/lock`): profile, mode, Touch ID, cool-down and
// the start settings. Nothing here is a secret (docs/api/lock.md: the profile never holds one); passwords
// and recovery keys never enter a store (21 §5, test 7).
import { create } from 'zustand'
import { lockApi, type Lock } from './lockApi'

interface LockState {
  lock: Lock | null
  setLock: (l: Lock | null) => void
  /** Ask the service again; keeps the last answer when it cannot be reached. */
  refresh: () => Promise<Lock | null>
}

export const useLock = create<LockState>((set, get) => ({
  lock: null,
  setLock: (l) => {
    set({ lock: l })
  },
  refresh: async () => {
    try {
      const l = await lockApi.state()
      set({ lock: l })
      return l
    } catch {
      return get().lock
    }
  },
}))
