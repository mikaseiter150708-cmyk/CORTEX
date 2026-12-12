// Events of the service that the AI's moments follow (05 §18.12, 09 §9.7, §9.10): another client's
// recall makes the canvas show the AI thinking ("CLAUDE CODE" reads your record), the end of a recall
// ends it, a new lesson flashes pink. Your AI's own recalls are drawn by the column itself.
import { z } from 'zod'
import { searchNums } from '../lib/api'
import { useNav } from '../lib/nav'
import { useRecallLog } from '../you/store'
import { recordNums } from './api'
import { think, thinkDone, thinkHits } from './fx'
import { newLesson } from './store'
import { oidOfNum } from './window'

const Started = z.object({ query: z.string(), client: z.string() })
const Lesson = z.object({ id: z.string(), rule: z.string(), record_id: z.string().nullable().optional() })

/** The kinds this module answers; `subscribe` in lib/api.ts listens for them. */
export const AI_EVENTS = ['recall.started', 'recall.finished', 'lesson.created'] as const

/** Handles an AI event; false when the kind is not one of them. */
export function onAiEvent(kind: string, data: unknown): boolean {
  if (kind === 'recall.started') {
    const d = Started.safeParse(data)
    if (d.success && d.data.client !== 'app' && d.data.query.trim() !== '') {
      think(d.data.query, d.data.client)
      void searchNums(d.data.query)
        .then((nums) => {
          thinkHits(Array.from(nums.slice(0, 200), (n) => oidOfNum(n)))
        })
        .catch(() => undefined)
    }
    return true
  }
  if (kind === 'recall.finished') {
    thinkDone()
    const nav = useNav.getState()
    if (nav.page === 'you' && nav.youTab === 'recall_log') void useRecallLog.getState().load()
    return true
  }
  if (kind === 'lesson.created') {
    const d = Lesson.safeParse(data)
    if (!d.success) return true
    const rec = d.data.record_id ?? null
    void (rec === null ? Promise.resolve({} as Record<string, number>) : recordNums([rec])).then((nums) => {
      const n = rec === null ? undefined : nums[rec]
      newLesson(d.data.rule, d.data.id, n === undefined ? -1 : oidOfNum(n), null)
    })
    return true
  }
  return false
}
