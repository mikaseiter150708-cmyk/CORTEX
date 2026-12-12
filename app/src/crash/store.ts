// Crash reports the app has not shown yet (07 §8.10): `GET /api/crashes`, `POST /api/crashes/seen`.
import { z } from 'zod'
import { create } from 'zustand'
import { recordOpen } from '../boot/flow'
import { getJson, sendJson } from '../lib/api'

export const Crashes = z.object({
  crashes: z.array(z.object({ file: z.string(), at: z.number() })),
  log_dir: z.string().optional(),
})
export type Crashes = z.infer<typeof Crashes>

type CrashState = {
  /** newest unseen report, or null */
  newest: { file: string; at: number } | null
  count: number
  load: () => Promise<void>
  dismiss: () => Promise<void>
}

export const useCrashes = create<CrashState>()((set) => ({
  newest: null,
  count: 0,
  load: async () => {
    if (!recordOpen()) return
    try {
      const r = await getJson(Crashes, '/api/crashes')
      set({ newest: r.crashes[0] ?? null, count: r.crashes.length })
    } catch {
      // an older service without the route, or a locked record: nothing to show
      set({ newest: null, count: 0 })
    }
  },
  dismiss: async () => {
    set({ newest: null, count: 0 })
    try {
      await sendJson(z.unknown(), '/api/crashes/seen', {})
    } catch {
      // shown again next start: better than lost
    }
  },
}))
