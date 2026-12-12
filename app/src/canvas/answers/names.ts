// The ANSWERS views 6.10–6.17 of spec 09 (Columns, Bars, Ranks, Quiet, Strata, Seals, Origins,
// Directions): names, the shapes the worker and the page exchange, the questions. Nothing here loads
// the worker's code (09 §1.3, spec 20 §3.3: the page must not run the worker's module).

export const ANSWER_B_FORMS = [
  'columns',
  'bars',
  'ranks',
  'quiet',
  'strata',
  'seals',
  'origins',
  'directions',
] as const

export type AnswerBName = (typeof ANSWER_B_FORMS)[number]

export function isAnswerB(f: string): f is AnswerBName {
  return (ANSWER_B_FORMS as readonly string[]).includes(f)
}

/** Views that need a read route of the service besides the snapshot (`/api/answers/…`). */
export function needsRoute(f: string): 'seals' | 'directions' | null {
  if (f === 'seals') return 'seals'
  if (f === 'directions' || f === 'strata') return 'directions'
  return null
}

export const ANSWER_B_QUESTIONS: Record<AnswerBName, string> = {
  columns: 'How much did I write over time, and of what?',
  bars: 'What is the largest?',
  ranks: 'What is rising, what is falling?',
  quiet: 'What have I forgotten?',
  strata: 'How did my thinking grow over the years?',
  seals: 'What is proven?',
  origins: 'Human or machine?',
  directions: 'Which ideas are open, which came true?',
}

/** `GET /api/answers/seals` (crates/cortex/src/answers_b_api.rs). */
export interface SealsData {
  blocks: {
    day: string
    state: 'open' | 'sealed' | 'pending' | 'stamped' | 'broken'
    entries: number
    records: number
    lo: number | null
    hi: number | null
    fp: string | null
  }[]
  verify: { result: string | null; at: number | null; broken_day: string | null } | null
}

/** `GET /api/answers/directions`. */
export interface DirectionsData {
  directions: {
    id: string
    status: 'open' | 'tested' | 'held' | 'failed' | 'dropped'
    kind: string
    label: string
    first_at: number
    first_ref: number | null
    attempts: number[]
    attempt_at: number[]
    outcome_at: number | null
    /** Spec 24: the check date (`YYYY-MM-DD`) of a committed hypothesis. */
    check_by?: string | null | undefined
  }[]
  dead_ends: { id: string; direction: string | null; label: string; first_at: number; ref: number | null }[]
}

export interface AnswerBExtra {
  seals?: SealsData | null
  directions?: DirectionsData | null
}

/** What the page sends with a layout request of one of these views. */
export interface AnswerBParams {
  /** "now" for days since last activity (Quiet), ms */
  now: number
  /** Quiet: quiet for at least this many days (slider, 09 §6.13) */
  quietDays: number
  extra: AnswerBExtra | null
}

/** Lines and marks over the particles, in world coordinates (drawn by `AnswerLines.tsx`). Classes
 *  name the look (tokens in canvas.module.css); `color` is a data colour index (`--data-k`). */
export interface OverlayPath {
  pts: number[] // x, y, z triples
  cls: string
  color?: number
}
export interface OverlayDot {
  x: number
  y: number
  z: number
  /** radius in CSS px */
  r: number
  cls: string
  color?: number
}
export interface AnswerOverlay {
  paths: OverlayPath[]
  dots: OverlayDot[]
}
