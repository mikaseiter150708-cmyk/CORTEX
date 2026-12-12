// The first nine ANSWERS of 09 §6 (6.1 Stream … 6.9 Waves): names and the one entry the worker calls.
import type { Columns, VizMeta } from '../data/columns'
import type { FormOut } from '../layouts/forms'
import { balance } from './balance'
import { calendar } from './calendar'
import { chord } from './chord'
import { clock } from './clock'
import type { AnswerInput } from './common'
import { flow } from './flow'
import { lifelines } from './lifelines'
import { returns } from './returns'
import { stream } from './stream'
import { waves } from './waves'

export const ANSWERS_A = [
  'stream',
  'flow',
  'chord',
  'clock',
  'calendar',
  'returns',
  'lifelines',
  'balance',
  'waves',
] as const
export type AnswerA = (typeof ANSWERS_A)[number]

export const isAnswerA = (f: string): f is AnswerA => (ANSWERS_A as readonly string[]).includes(f)

/** Views that need the person's calendar days from the service (`/api/answers/days`). */
export const NEEDS_DAYS: readonly AnswerA[] = ['stream', 'clock', 'calendar', 'returns', 'waves']

export function answerA(form: AnswerA, c: Columns, meta: VizMeta, inp: AnswerInput): FormOut {
  switch (form) {
    case 'stream':
      return stream(c, meta, inp)
    case 'flow':
      return flow(c, meta, inp)
    case 'chord':
      return chord(c, meta, inp)
    case 'clock':
      return clock(c, meta, inp, inp.around ?? 'hour')
    case 'calendar':
      return calendar(c, meta, inp)
    case 'returns':
      return returns(c, meta, inp)
    case 'lifelines':
      return lifelines(c, meta, inp)
    case 'balance':
      return balance(c, meta, inp)
    default:
      return waves(c, meta, inp)
  }
}
