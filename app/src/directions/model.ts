// Lab → Directions (08 §5.11): the objects of `GET /api/directions` and what a card says. Pure
// functions; the service decides what an outcome does.
import { z } from 'zod'
import { day, sentenceCount } from '../lib/format'

export const Status = z.enum(['open', 'tested', 'held', 'failed', 'dropped'])
export type Status = z.infer<typeof Status>

const Group = z.object({ id: z.string(), name: z.string() }).nullable()

/** One point on the lifeline as `directions::store` gives it. */
export const LifeEvent = z.object({
  at: z.number(),
  /** `raised`, `mentioned`, `dead_end`, or the status an outcome led to. */
  what: z.string(),
  seq: z.number().nullable(),
  note: z.string().nullable(),
})
export type LifeEvent = z.infer<typeof LifeEvent>

/**
 * The check date of a committed hypothesis (spec 24): every value is parsed from the sealed
 * commitment record. `result` is its bucket in the count: `held`, `failed`, `void` or `open`.
 */
export const Prediction = z.object({
  commit_seq: z.number(),
  check_by: z.string(),
  criterion: z.string(),
  probability: z.number().nullable(),
  committed_at: z.number().nullable(),
  amended: z.boolean(),
  result: z.enum(['held', 'failed', 'void', 'open']),
})
export type Prediction = z.infer<typeof Prediction>

export const Direction = z.object({
  id: z.string(),
  statement: z.string(),
  kind: z.string(),
  status: Status,
  space: Group,
  project: Group,
  first_seq: z.number(),
  sealed_at: z.number(),
  first_claimed_at: z.number().nullable(),
  verified: z.boolean(),
  by_person: z.boolean(),
  unconfirmed: z.boolean(),
  sources: z.number(),
  attempts: z.number(),
  lifeline: z.array(LifeEvent),
  prediction: Prediction.nullable().default(null),
})
export type Direction = z.infer<typeof Direction>

export const DeadEnd = z.object({
  id: z.string(),
  statement: z.string(),
  reason: z.string(),
  kind: z.string().nullable(),
  direction: z.object({ id: z.string(), statement: z.string() }).nullable(),
  project: Group,
  first_seq: z.number(),
  sealed_at: z.number(),
  claimed_at: z.number().nullable(),
  unconfirmed: z.boolean(),
  sources: z.number(),
})
export type DeadEnd = z.infer<typeof DeadEnd>

export const Counts = z.object({
  open: z.number(),
  tested: z.number(),
  held: z.number(),
  failed: z.number(),
  dropped: z.number(),
  all: z.number(),
  dead_ends: z.number(),
  /** Spec 24 §6: committed hypotheses due within 14 days or past, without the person's result. */
  due: z.number().default(0),
})
export type Counts = z.infer<typeof Counts>

/** The count of spec 24 §6, always with its base: `checked + open = total`. */
export const PredictionCounts = z.object({
  checked: z.number(),
  held: z.number(),
  failed: z.number(),
  void: z.number(),
  open: z.number(),
  total: z.number(),
})
export type PredictionCounts = z.infer<typeof PredictionCounts>

export const Page = z.object({
  counts: Counts,
  directions: z.array(Direction),
  dead_ends: z.array(DeadEnd),
  projects: z.array(z.object({ id: z.string(), name: z.string() })),
  /** Today in the ledger time zone (`YYYY-MM-DD`), as the filter Due was counted. */
  today: z.string().optional(),
  /** Only for the person: the count never goes to an AI. */
  predictions: PredictionCounts.optional(),
})
export type Page = z.infer<typeof Page>

export const Evidence = z.object({
  record_id: z.string(),
  short: z.string(),
  speaker: z.string(),
  author: z.string(),
  created_at: z.number(),
  verified: z.boolean(),
  seq: z.number().nullable(),
  withheld: z.boolean(),
  conversation: z.string().nullable(),
  quote: z.string().nullable(),
  whole: z.boolean(),
})
export type Evidence = z.infer<typeof Evidence>

export const Outcome = z.object({
  id: z.string(),
  status: Status,
  note: z.string().nullable(),
  seq: z.number(),
  at: z.number(),
  detected_by: z.string(),
})
export type Outcome = z.infer<typeof Outcome>

/** `GET /api/directions/{id}` for a direction or a dead end. */
export const Detail = z.object({
  direction: Direction.optional(),
  dead_end: DeadEnd.optional(),
  evidence: z.array(Evidence),
  outcomes: z.array(Outcome).optional(),
})
export type Detail = z.infer<typeof Detail>

export type StatusFilter = Status | 'all' | 'due'

/** The status segment, in the order of 08 §5.11, with `Due` of spec 24 §6 after Open. */
export const STATUS_TABS: readonly { value: StatusFilter; label: string }[] = [
  { value: 'open', label: 'Open' },
  { value: 'due', label: 'Due' },
  { value: 'tested', label: 'Tested' },
  { value: 'held', label: 'Held' },
  { value: 'failed', label: 'Failed' },
  { value: 'dropped', label: 'Dropped' },
  { value: 'all', label: 'All' },
]

/** The results of "Record outcome", in the order of the dialog. */
export const RESULTS: readonly { value: Exclude<Status, 'open'>; label: string }[] = [
  { value: 'held', label: 'Held' },
  { value: 'failed', label: 'Failed' },
  { value: 'tested', label: 'Tested' },
  { value: 'dropped', label: 'Dropped' },
]

export const KINDS: readonly { value: string; label: string }[] = [
  { value: 'idea', label: 'Idea' },
  { value: 'hypothesis', label: 'Hypothesis' },
  { value: 'question', label: 'Question' },
  { value: 'plan', label: 'Plan' },
]

/** Longest statement and longest text of an outcome (05 §13.2). */
export const MAX_TEXT = 240

export interface Point {
  type: 'idea' | 'attempt' | 'outcome'
  /** What the point says in a tooltip. */
  title: string
}

/** Most points a lifeline of 200 px shows; older attempts in between are left out. */
export const MAX_POINTS = 12

const WORDS: Record<string, string> = {
  dead_end: 'Dead end',
  tested: 'Tested',
  held: 'Held',
  failed: 'Failed',
  dropped: 'Dropped',
}

/**
 * The lifeline of a card (08 §5.11): a hollow circle for the idea, a dot for every attempt (an
 * earlier outcome or a dead end), a diamond for the outcome that set the status. Mentions of the
 * idea are not attempts and are not drawn.
 */
export function lifelinePoints(
  d: Pick<Direction, 'status' | 'lifeline' | 'sealed_at' | 'first_claimed_at'>,
): Point[] {
  const first = d.first_claimed_at ?? d.sealed_at
  const out: Point[] = [{ type: 'idea', title: `Idea · ${day(first)}` }]
  const after = d.lifeline.filter((e) => e.what !== 'raised' && e.what !== 'mentioned')
  let last = -1
  if (d.status !== 'open') {
    after.forEach((e, i) => {
      if (e.what !== 'dead_end') last = i
    })
  }
  const points = after.map((e, i): Point => ({
    type: i === last ? 'outcome' : 'attempt',
    title: `${WORDS[e.what] ?? e.what} · ${day(e.at)}${e.note === null || e.note === '' ? '' : ` · ${e.note}`}`,
  }))
  const room = MAX_POINTS - 1
  const shown = points.length <= room ? points : points.slice(points.length - room)
  return out.concat(shown)
}

/** `3 attempts · HELD` — the count and the status word next to the lifeline. */
export function attemptsLabel(d: Pick<Direction, 'attempts'>): string {
  return d.attempts === 0
    ? 'no attempt yet'
    : `${sentenceCount(d.attempts)} attempt${d.attempts === 1 ? '' : 's'}`
}

/**
 * `first 12 Oct 2026` (08 §5.11). When the idea comes from an import of older conversations the
 * date is what the source claims, and the card says since when it is sealed (05 §13.4).
 */
export function firstLabel(d: Pick<Direction, 'sealed_at' | 'first_claimed_at' | 'verified'>): string {
  const claimed = d.first_claimed_at
  if (d.verified || claimed === null || day(claimed) === day(d.sealed_at)) return `first ${day(d.sealed_at)}`
  return `first ${day(claimed)} (claimed) · sealed since ${day(d.sealed_at)}`
}

/** `9 May 2026 · 2 sources` — the last line of a dead-end card. */
export function deadEndMeta(d: Pick<DeadEnd, 'sealed_at' | 'claimed_at' | 'sources'>): string {
  return `${day(d.claimed_at ?? d.sealed_at)} · ${sentenceCount(d.sources)} source${d.sources === 1 ? '' : 's'}`
}

/** The sentence of an empty Directions column (08 §5.11 for Open; the same form for the others). */
export function emptyDirections(status: StatusFilter, q: string): string {
  if (q.trim() !== '') return `No direction matches “${q.trim()}”.`
  if (status === 'due')
    return 'Nothing is due in the next 14 days. A hypothesis gets a check date when you add one.'
  if (status === 'open' || status === 'all')
    return 'No open ideas found yet. Ideas appear when you write ‘what if’ or ‘we should’.'
  return `No ${status} directions yet. They appear when you record an outcome.`
}

export function emptyDeadEnds(q: string): string {
  if (q.trim() !== '') return `No dead end matches “${q.trim()}”.`
  return 'No dead ends yet. Failed attempts are kept here with their reason.'
}

/** Record ids typed into the evidence field: `rec_…` separated by spaces or commas. */
export function parseEvidence(text: string): { ids: string[]; bad: string | null } {
  const parts = text.split(/[\s,]+/).filter((p) => p !== '')
  const bad = parts.find((p) => !/^rec_[0-9A-Za-z]+$/.test(p)) ?? null
  return { ids: bad === null ? [...new Set(parts)] : [], bad }
}

/** Who said the words of a piece of evidence. */
export function speakerLabel(e: Pick<Evidence, 'speaker' | 'author'>): string {
  if (e.author === 'human' && e.speaker === 'user') return 'You'
  if (e.speaker === 'assistant') return 'AI'
  if (e.speaker === 'machine') return 'Tool'
  return 'Someone else'
}

/** One sentence for what the service answered when something did not go through. */
export function reason(code: string, message: string): string {
  if (code === 'CORTEX_UNAVAILABLE') return 'The CORTEX service is not running.'
  if (code === 'CORTEX_LOCKED') return 'cortex is locked. Sign in to go on.'
  if (code === 'NOT_FOUND') return 'This entry no longer exists.'
  if (code === 'FORMAT') return 'The answer could not be read.'
  return message
}

// ---------- check dates (spec 24) ----------

/** `2027-06-30` → `30 Jun 2027`; the date is a calendar day of the ledger, not an instant. */
export function dateLabel(ymd: string): string {
  const [y, m, d] = ymd.split('-').map(Number)
  if (y === undefined || m === undefined || d === undefined || [y, m, d].some(Number.isNaN)) return ymd
  return day(new Date(y, m - 1, d, 12).getTime())
}

const MONTHS = ['jan', 'feb', 'mar', 'apr', 'may', 'jun', 'jul', 'aug', 'sep', 'oct', 'nov', 'dec']

/**
 * A day typed in the check-date field, in the house format `31 Mar 2027` (09 §6.0) or as
 * `2027-03-31`, `31.03.2027`, `31/03/2027`, `31 March 2027` → `2027-03-31`; null when it is no real day.
 * The field shows the house format, not the system's date format (critic p5 item 12).
 */
export function parseDay(text: string): string | null {
  const t = text.trim().toLowerCase()
  let y = NaN
  let m = NaN
  let d = NaN
  let hit = /^(\d{4})-(\d{1,2})-(\d{1,2})$/.exec(t)
  if (hit !== null) {
    y = Number(hit[1])
    m = Number(hit[2])
    d = Number(hit[3])
  } else if ((hit = /^(\d{1,2})[./](\d{1,2})[./](\d{4})$/.exec(t)) !== null) {
    d = Number(hit[1])
    m = Number(hit[2])
    y = Number(hit[3])
  } else if ((hit = /^(\d{1,2})\.?\s+([a-zä]{3,9})\.?\s+(\d{4})$/.exec(t)) !== null) {
    d = Number(hit[1])
    const name = (hit[2] ?? '').replace('ä', 'a').replace('mrz', 'mar').replace('mai', 'may')
    m =
      MONTHS.findIndex(
        (x) =>
          name.startsWith(x) ||
          (x === 'oct' && name.startsWith('okt')) ||
          (x === 'dec' && name.startsWith('dez')),
      ) + 1
    y = Number(hit[3])
  }
  if (![y, m, d].every(Number.isInteger) || m < 1 || m > 12 || d < 1) return null
  const at = new Date(Date.UTC(y, m - 1, d))
  if (at.getUTCMonth() !== m - 1 || at.getUTCDate() !== d) return null
  return `${String(y).padStart(4, '0')}-${String(m).padStart(2, '0')}-${String(d).padStart(2, '0')}`
}

/** The probability as 09 §6.0 writes a percent: `80%`, no space. */
export function percentLabel(p: number): string {
  return `${String(Math.round(p * 100))}%`
}

/** `Check by 30 Jun 2027 · Holds if ten outside users run it` (spec 24 §6). */
export function checkLine(p: Pick<Prediction, 'check_by' | 'criterion'>): string {
  return `Check by ${dateLabel(p.check_by)} · Holds if ${p.criterion}`
}

/**
 * The count with its base, `12 checked · 7 held · 3 failed · 2 void · 9 open`. A number without its
 * base is an error (spec 24 §6), so there is no shorter form.
 */
export function predictionsLine(c: PredictionCounts): string {
  return `${sentenceCount(c.checked)} checked · ${sentenceCount(c.held)} held · ${sentenceCount(c.failed)} failed · ${sentenceCount(c.void)} void · ${sentenceCount(c.open)} open`
}

function dayNumber(ymd: string): number {
  const [y, m, d] = ymd.split('-').map(Number)
  return Date.UTC(y ?? 1970, (m ?? 1) - 1, d ?? 1) / 86_400_000
}

function ymdOf(ms: number): string {
  const d = new Date(ms)
  return `${String(d.getFullYear())}-${String(d.getMonth() + 1).padStart(2, '0')}-${String(d.getDate()).padStart(2, '0')}`
}

/**
 * How far the time from the commitment to the check date has run, 0 to 1: the thin arc of the
 * lifeline closes with it (09 Leitsatz 2, data-bound only).
 */
export function arcShare(p: Pick<Prediction, 'check_by' | 'committed_at'>, today: string): number {
  if (p.committed_at === null) return 0
  const from = dayNumber(ymdOf(p.committed_at))
  const to = dayNumber(p.check_by)
  if (to <= from) return 1
  return Math.min(1, Math.max(0, (dayNumber(today) - from) / (to - from)))
}

/** `in 12 days`, `today`, `3 days overdue` for the arc's title. */
export function daysLeft(checkBy: string, today: string): string {
  const n = Math.round(dayNumber(checkBy) - dayNumber(today))
  if (n === 0) return 'due today'
  if (n > 0) return `in ${sentenceCount(n)} day${n === 1 ? '' : 's'}`
  return `${sentenceCount(-n)} day${n === -1 ? '' : 's'} overdue`
}

/** Whole days past the check date (0 when it has not passed). */
export function overdueDays(checkBy: string, today: string): number {
  return Math.max(0, Math.round(dayNumber(today) - dayNumber(checkBy)))
}

/** The values of the probability field: empty, or a whole percent 1–99. */
export function parsePercent(text: string): { value: number | null; bad: boolean } {
  const t = text.trim().replace(/\s*%$/, '')
  if (t === '') return { value: null, bad: false }
  if (!/^\d{1,2}$/.test(t)) return { value: null, bad: true }
  const n = Number(t)
  return n >= 1 && n <= 99 ? { value: n, bad: false } : { value: null, bad: true }
}

/** Today as `YYYY-MM-DD` in local time (the app's fallback when the service gave none). */
export function todayYmd(now: number = Date.now()): string {
  return ymdOf(now)
}
