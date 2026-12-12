// Tutorial mode (08 §5.17): on, the steps done so far, and the service's tutorial record. The service
// opens the built-in demo record beside the real one (`POST /api/tutorial`); the real record is not
// touched while the tutorial runs.
import { z } from 'zod'
import { create } from 'zustand'
import { ApiError, sendJson } from '../lib/api'
import { useAi } from '../ai/store'
import { useNav } from '../lib/nav'
import { useStore } from '../lib/store'
import { useViz } from '../canvas/vizStore'
import { STEPS, stepOf } from './model'
import { announceRecordSwitch } from '../lib/recordSwitch'

/** Whether the lens was put away before the tutorial took its place. */
let lensBefore = false

const Tutorial = z.object({
  on: z.boolean(),
  record: z.string().optional(),
  /** the entry step 4 corrects: opened in the inspector before its sentence */
  correct_entry: z.string().nullable().optional(),
})

/** The demo record's entry for step 4 ("it should say 400, not 4,000"). */
let correctEntry: string | null = null

interface TutorialState {
  on: boolean
  done: number[]
  error: string | null
  start: () => Promise<void>
  leave: () => Promise<void>
  tryIt: (i: number) => void
  mark: (i: number) => void
}

export const useTutorial = create<TutorialState>((set, get) => ({
  on: false,
  done: [],
  error: null,
  start: async () => {
    try {
      const t = await sendJson(Tutorial, '/api/tutorial', { on: true })
      correctEntry = t.correct_entry ?? null
      set({ on: true, done: [], error: null })
      // the service now shows the demo record: the canvas and the lists load it
      announceRecordSwitch()
      // the step list takes the lens's place on the left of the Brain (08 §5.17)
      lensBefore = useViz.getState().lens.closed
      useViz.getState().setLens({ closed: true })
      useAi.getState().reset()
      useAi.getState().setOpen(true)
      useNav.getState().setPage('brain')
    } catch (e) {
      set({ error: e instanceof ApiError ? e.message : 'The tutorial could not start.' })
    }
  },
  leave: async () => {
    try {
      await sendJson(Tutorial, '/api/tutorial', { on: false })
    } catch {
      // leaving never blocks: the window goes back to the record either way
    }
    announceRecordSwitch()
    set({ on: false, done: [] })
    useViz.getState().setLens({ closed: lensBefore })
    useAi.getState().setOpen(false)
    useNav.getState().setPage('learn')
  },
  tryIt: (i) => {
    const st = STEPS[i]
    if (st === undefined) return
    useAi.getState().setOpen(true)
    // every step but the table's happens on the Brain: from the table builder, "Try it" goes back first
    if (st.kind !== 'table' && useNav.getState().page !== 'brain') useNav.getState().setPage('brain')
    // step 4 corrects the entry open in the inspector: the tutorial opens its entry first
    if (st.kind === 'correct' && correctEntry !== null && useStore.getState().selectedId === null) {
      void useStore
        .getState()
        .select(correctEntry)
        .then(() => useAi.getState().send(st.sentence))
      return
    }
    void useAi.getState().send(st.sentence)
  },
  mark: (i) => {
    if (i < 0 || get().done.includes(i)) return
    set((s) => ({ done: [...s.done, i] }))
  },
}))

// a step is done when its sentence was answered without an error
useAi.subscribe((st, prev) => {
  if (!useTutorial.getState().on || st.messages === prev.messages) return
  const ms = st.messages
  for (let k = 1; k < ms.length; k++) {
    const ai = ms[k]
    const you = ms[k - 1]
    if (ai?.role !== 'ai' || you?.role !== 'you' || ai.pending === true || ai.error !== undefined) continue
    useTutorial.getState().mark(stepOf(you.text))
  }
})
