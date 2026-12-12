// Page side of the views 6.10–6.17: the options the lens sets for them (Quiet's X), the read routes
// they need (fetched before a layout request, checked with zod), and the overlay of the form on screen.
import { z } from 'zod'
import { create } from 'zustand'
import { answersData } from '../../lib/api'
import {
  isAnswerB,
  needsRoute,
  type AnswerBParams,
  type AnswerOverlay,
  type DirectionsData,
  type SealsData,
} from './names'

const Seals = z.object({
  blocks: z.array(
    z.object({
      day: z.string(),
      state: z.enum(['open', 'sealed', 'pending', 'stamped', 'broken']),
      entries: z.number(),
      records: z.number(),
      lo: z.number().nullable(),
      hi: z.number().nullable(),
      fp: z.string().nullable(),
    }),
  ),
  verify: z
    .object({ result: z.string().nullable(), at: z.number().nullable(), broken_day: z.string().nullable() })
    .nullable(),
})

const Directions = z.object({
  directions: z.array(
    z.object({
      id: z.string(),
      status: z.enum(['open', 'tested', 'held', 'failed', 'dropped']),
      kind: z.string(),
      label: z.string(),
      first_at: z.number(),
      first_ref: z.number().nullable(),
      attempts: z.array(z.number()),
      attempt_at: z.array(z.number()),
      outcome_at: z.number().nullable(),
      check_by: z.string().nullable().optional(),
    }),
  ),
  dead_ends: z.array(
    z.object({
      id: z.string(),
      direction: z.string().nullable(),
      label: z.string(),
      first_at: z.number(),
      ref: z.number().nullable(),
    }),
  ),
})

interface AnswerBState {
  /** Quiet: an area counts as quiet after this many days (lens slider, 09 §6.13) */
  quietDays: number
  setQuietDays: (d: number) => void
  /** lines and marks of the answer on screen (null: none) */
  overlay: AnswerOverlay | null
  overlayForm: string
  setOverlay: (form: string, o: AnswerOverlay | null) => void
}

export const useAnswerB = create<AnswerBState>((set) => ({
  quietDays: 30,
  setQuietDays: (d) => {
    set({ quietDays: d })
  },
  overlay: null,
  overlayForm: '',
  setOverlay: (form, o) => {
    set({ overlay: o, overlayForm: form })
  },
}))

/** "Now" of the views (Quiet); a film or test run fixes it in the hash (`#now=<ms>`). */
function now(): number {
  const h = typeof window === 'undefined' ? '' : window.location.hash
  const m = /[#&]now=(\d+)/.exec(h)
  return m !== null ? Number(m[1]) : Date.now()
}

async function read<T>(name: 'seals' | 'directions', schema: z.ZodType<T>): Promise<T | null> {
  try {
    const r = schema.safeParse(await answersData(name))
    return r.success ? r.data : null
  } catch {
    return null
  }
}

/** The layout parameters of a view of 6.10–6.17 (undefined for other forms); reads the route the view
 *  needs first, every time the view is laid out (the record may have grown). */
export async function answerParams(form: string): Promise<AnswerBParams | undefined> {
  if (!isAnswerB(form)) return undefined
  const route = needsRoute(form)
  const base = { now: now(), quietDays: useAnswerB.getState().quietDays }
  if (route === 'seals') return { ...base, extra: { seals: await read<SealsData>('seals', Seals) } }
  if (route === 'directions')
    return { ...base, extra: { directions: await read<DirectionsData>('directions', Directions) } }
  return { ...base, extra: null }
}
