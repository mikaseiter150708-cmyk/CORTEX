// Shared parts of the ANSWERS views 6.1–6.9 (09 §6.0): fill functions, time bins, smoothing, the
// local day of an entry, groups, guide lines. Every view is a pure function of the columns (and of
// what the service adds: local days, Returns topics) so a test can run it against SQL references.
import { LAYER, NONE16, type Columns, type VizMeta } from '../data/columns'
import { grouping, type Anchor, type FormOut, type GroupBy } from '../layouts/forms'
import { put4 } from '../layouts/put4'

export const DAY_MS = 86_400_000

/** What a view gets besides the columns. */
export interface AnswerInput {
  dims: 2 | 3
  groupBy: GroupBy
  /** "now" in ms (the 30-day and 14-day windows); a test fixes it */
  now: number
  /** local day (days since 1970-01-01) of every object, aligned with the columns; null: UTC days */
  localDay: Int32Array | null
  /** Returns topics from the service (09 §6.6), null when not loaded */
  returns: ReturnsTopics | null
  /** MERGE AND FOLD → Largest (0 = the view's default) */
  largest: number
  /** Clock's "Around" (09 §6.4); hour when not given */
  around?: 'hour' | 'weekday' | 'month'
}

export interface ReturnsTopics {
  source: 'entities' | 'none'
  topics: { name: string; members: number[] }[]
}

/** Guide line of a view (axes, contours, ribbons): world points as x, y, z triples; NaN starts a new
 *  piece. Drawn by `AnswerLines.tsx`, never labelled. */
export interface LineStyle {
  /** palette index (0–11 data colours) or -1 for the neutral line colour, -2 for the strong one */
  c: number
  /** stroke width in CSS px */
  w?: number
  /** stroke opacity */
  a?: number
  /** fill opacity (closed shapes) */
  fill?: number
  dash?: boolean
}

export type LineAnchor = Anchor & { path: number[]; line: LineStyle }

export function line(key: string, path: number[], style: LineStyle): LineAnchor {
  return {
    key: `line:${key}`,
    label: '',
    x: path[0] ?? 0,
    y: path[1] ?? 0,
    z: path[2] ?? 0,
    count: 0,
    kind: 'line',
    path,
    line: style,
  }
}

/** Room in the frame for labels beside the picture (an invisible line the camera frames too). */
export function room(key: string, x0: number, x1: number, y = 0): LineAnchor {
  return line(`room-${key}`, [x0, y, 0, x1, y, 0], { c: -1, a: 0 })
}

export function emptyOut(n: number): FormOut {
  return {
    target: new Float32Array(n * 4),
    color: new Uint8Array(n),
    size: new Float32Array(n).fill(1),
    group: new Uint32Array(n),
    anchors: [],
    sentence: {},
  }
}

/** Indices of the records (other layers take no part, 09 §5.0). */
export function records(c: Columns): number[] {
  const out: number[] = []
  for (let i = 0; i < c.n; i++) if (c.layer[i] === LAYER.record) out.push(i)
  return out
}

/** Everything that is not a record is parked (alpha 0), like the forms of §5 do. */
export function parkOthers(c: Columns, out: FormOut): void {
  for (let i = 0; i < c.n; i++) {
    if (c.layer[i] === LAYER.record) continue
    put4(out.target, i * 4, 0, 0, 0, 0)
    out.size[i] = 0.4
  }
}

/** ms of an object's time. */
export const msOf = (c: Columns, meta: VizMeta, i: number): number => meta.t0 + (c.t[i] ?? 0) * DAY_MS

/** The person's calendar day of an object (days since 1970-01-01): the record's local day from the
 *  service, else the UTC day of its time. */
export function dayOf(c: Columns, meta: VizMeta, inp: AnswerInput, i: number): number {
  const d = inp.localDay?.[i]
  if (d !== undefined && d !== NO_DAY) return d
  return Math.floor(msOf(c, meta, i) / DAY_MS)
}
export const NO_DAY = -0x80000000

const MONTHS = ['Jan', 'Feb', 'Mar', 'Apr', 'May', 'Jun', 'Jul', 'Aug', 'Sep', 'Oct', 'Nov', 'Dec']
export const MONTH_NAMES = [
  'January',
  'February',
  'March',
  'April',
  'May',
  'June',
  'July',
  'August',
  'September',
  'October',
  'November',
  'December',
]
export const WEEKDAYS = ['Monday', 'Tuesday', 'Wednesday', 'Thursday', 'Friday', 'Saturday', 'Sunday']

/** "4 Jun 2026" of a day number (09 §6.0 date format), independent of the machine's time zone. */
export function dayLabel(d: number): string {
  const x = new Date(d * DAY_MS)
  return `${String(x.getUTCDate())} ${MONTHS[x.getUTCMonth()] ?? ''} ${String(x.getUTCFullYear())}`
}
/** Year × 12 + month (0–11) of a day number. */
export function monthOf(d: number): number {
  const x = new Date(d * DAY_MS)
  return x.getUTCFullYear() * 12 + x.getUTCMonth()
}
export function monthLabel(m: number, withYear = true): string {
  const y = Math.floor(m / 12)
  return withYear ? `${MONTHS[m % 12] ?? ''} ${String(y)}` : (MONTHS[m % 12] ?? '')
}
/** Day of the month (1–31) of a day number. */
export const dateOf = (d: number): number => new Date(d * DAY_MS).getUTCDate()
/** ISO week index (Monday based) of a day number. */
export const weekOf = (d: number): number => Math.floor((d + 3) / 7)

// ---------- fill functions (09 §6.0), deterministic ----------
export const frac = (x: number): number => x - Math.floor(x)
/** R2 sequence. */
export const r2x = (j: number): number => frac(0.5 + j * 0.7548776662)
export const r2y = (j: number): number => frac(0.5 + j * 0.569840291)
/** A third low-discrepancy coordinate (depth of boxes in 3D). */
export const r3z = (j: number): number => frac(0.5 + j * 0.6180339887)

/** Area-true point in a ring sector (09 §6.0 fillArc): radius and angle. */
export function fillArc(r0: number, r1: number, a0: number, a1: number, j: number): [number, number] {
  const r = Math.sqrt(r0 * r0 + r2x(j) * (r1 * r1 - r0 * r0))
  return [r, a0 + r2y(j) * (a1 - a0)]
}

/** Gaussian smoothing of a series (σ in bins). */
export function smooth(v: Float64Array, sigma: number): Float64Array {
  const out = new Float64Array(v.length)
  const r = Math.ceil(sigma * 3)
  const w: number[] = []
  for (let k = -r; k <= r; k++) w.push(Math.exp(-(k * k) / (2 * sigma * sigma)))
  for (let i = 0; i < v.length; i++) {
    let s = 0
    let ws = 0
    for (let k = -r; k <= r; k++) {
      const j = i + k
      if (j < 0 || j >= v.length) continue
      const wk = w[k + r] ?? 0
      s += (v[j] ?? 0) * wk
      ws += wk
    }
    out[i] = ws > 0 ? s / ws : 0
  }
  return out
}

/** Automatic time bins (09 §6.0): span ≤ 120 days → days; ≤ 2 years → ISO weeks; else months. */
export interface Bins {
  unit: 'day' | 'week' | 'month'
  count: number
  /** bin of a day number */
  of: (d: number) => number
  /** first day of a bin */
  start: (b: number) => number
}
export function bins(lo: number, hi: number): Bins {
  const span = hi - lo
  if (span <= 120) return { unit: 'day', count: span + 1, of: (d) => d - lo, start: (b) => lo + b }
  if (span <= 731) {
    const w0 = weekOf(lo)
    return {
      unit: 'week',
      count: weekOf(hi) - w0 + 1,
      of: (d) => weekOf(d) - w0,
      start: (b) => (w0 + b) * 7 - 3,
    }
  }
  const m0 = monthOf(lo)
  return {
    unit: 'month',
    count: monthOf(hi) - m0 + 1,
    of: (d) => monthOf(d) - m0,
    start: (b) => {
      const m = m0 + b
      return Math.round(Date.UTC(Math.floor(m / 12), m % 12, 1) / DAY_MS)
    },
  }
}

/** First and last calendar day of the records. */
export function dayRange(c: Columns, meta: VizMeta, inp: AnswerInput, recs: number[]): [number, number] {
  let lo = Infinity
  let hi = -Infinity
  for (const i of recs) {
    const d = dayOf(c, meta, inp, i)
    if (d < lo) lo = d
    if (d > hi) hi = d
  }
  return Number.isFinite(lo) ? [lo, hi] : [0, 0]
}

/** Month ticks below an axis of days, at most `max`. */
export function monthTickAnchors(
  lo: number,
  hi: number,
  xOf: (d: number) => number,
  y: number,
  z = 0,
  max = 8,
): Anchor[] {
  const m0 = monthOf(lo)
  const m1 = monthOf(hi)
  const step = [1, 2, 3, 6, 12, 24].find((s) => (m1 - m0 + 1) / s <= max) ?? 24
  const out: Anchor[] = []
  for (let m = Math.ceil(m0 / step) * step; m <= m1; m += step) {
    const d = Math.round(Date.UTC(Math.floor(m / 12), m % 12, 1) / DAY_MS)
    if (d < lo) continue
    out.push({ key: `tick${String(m)}`, label: monthLabel(m), x: xOf(d), y, z, count: 0, kind: 'tick' })
  }
  return out
}

/** A group of records with its key (for colour and answers) and label. */
export interface Group {
  key: number
  label: string
  members: number[]
}

/** Records grouped by the axis (spaces fall back to projects, like the forms), biggest first, ties by
 *  name; past `max` the rest is folded into "Other" when `fold`. */
export function groupRecords(
  c: Columns,
  meta: VizMeta,
  by: GroupBy,
  recs: number[],
  max = 0,
): { list: Group[]; all: Group[] } {
  const g = grouping(c, meta, by)
  const map = new Map<number, number[]>()
  for (const i of recs) {
    const k = g.key(i)
    const l = map.get(k)
    if (l === undefined) map.set(k, [i])
    else l.push(i)
  }
  const all = [...map.entries()]
    .map(([key, members]) => ({ key, label: g.label(key), members }))
    .sort((a, b) => b.members.length - a.members.length || cmpName(a.label, b.label))
  // two groups with one name: number the smaller ones (as the forms do)
  const seen = new Map<string, number>()
  for (const x of all) {
    const k = seen.get(x.label) ?? 0
    seen.set(x.label, k + 1)
    if (k > 0) x.label = `${x.label} ${String(k + 1)}`
  }
  if (max <= 0 || all.length <= max) return { list: all, all }
  const rest = all.slice(max - 1).flatMap((x) => x.members)
  return { list: [...all.slice(0, max - 1), { key: -1, label: 'Other', members: rest }], all }
}

/** Is this object in no space? (the space axis without spaces groups by project) */
export const unspaced = (c: Columns, i: number): boolean => c.space[i] === NONE16

/** Names in code-unit order (the same order as the service's and the SQL references'). */
export const cmpName = (a: string, b: string): number => (a < b ? -1 : a > b ? 1 : 0)

/** Largest by count, ties alphabetical (09 §6.0 "Gleichstand: frühere Zeit bzw. alphabetisch"). */
export function argmaxBy<T>(xs: T[], value: (x: T) => number, name: (x: T) => string): T | undefined {
  let best: T | undefined
  for (const x of xs) {
    if (best === undefined) {
      best = x
      continue
    }
    const d = value(x) - value(best)
    if (d > 0 || (d === 0 && cmpName(name(x), name(best)) < 0)) best = x
  }
  return best
}

/** Percent as the answers write it (09 §6.0): whole numbers, "<1" under 0.5. */
export const pctOf = (part: number, whole: number): number => (whole > 0 ? (100 * part) / whole : 0)
