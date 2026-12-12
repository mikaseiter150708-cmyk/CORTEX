// Layouts of the ANSWERS views 6.10–6.17 (spec 09 §6): Columns, Bars, Ranks, Quiet, Strata, Seals,
// Origins, Directions. Each is a pure function of the snapshot's columns (and, for Seals, Strata and
// Directions, the read routes of answers_b_api.rs): it first counts every mark from the full store,
// then fills the particles into the marks (09 §6.0: one particle = one record, area ∝ count), and
// returns targets for every particle (non-participants parked, alpha 0), group ids for the stagger,
// anchors for labels and axes, lines for the overlay, and the inputs of the plain-text answer.
// In 3D (spec 16) the flat views get depth: columns and bars become cuboids, layers a drill core.
import { LAYER, type Columns, type VizMeta } from '../data/columns'
import { hash01 } from '../layouts/anatomy'
import { grouping, type Anchor, type FormOut, type GroupBy } from '../layouts/forms'
import { put4 } from '../layouts/put4'
import { categoryColour, isNeutral, spaceColour } from './colour'
import type {
  AnswerBName,
  AnswerBParams,
  AnswerOverlay,
  DirectionsData,
  OverlayDot,
  OverlayPath,
  SealsData,
} from './names'

export interface AnswerOut extends FormOut {
  overlay: AnswerOverlay
  /** every mark's count, for the number tests (key → value) */
  marks: Record<string, number>
}

const DAY = 86_400_000
const MONTHS = ['Jan', 'Feb', 'Mar', 'Apr', 'May', 'Jun', 'Jul', 'Aug', 'Sep', 'Oct', 'Nov', 'Dec']
/** extra palette rows (engine/palette.ts EXTRA): status and seal colours of 08 */
export const EXTRA_COLOR = { pale: 40, periwinkle: 41, green: 42, pink: 43, danger: 44, quoted: 45 } as const
const HUMAN = 16
const MACHINE = 15
const TEXT = 12
const DIM = 17
const VIOLET_TINT = 18

// ---------- shared helpers ----------

const frac = (x: number): number => x - Math.floor(x)

/** Area-true fill of a rectangle (09 §6.0 `fillRect`): point j of n. Near-square marks take the R2
 *  sequence of the spec; long thin marks (bars, columns: aspect over 3) a jittered grid along their
 *  long side, as the R2 lattice turns into diagonal stripes there. `depth` > 0 makes it a cuboid
 *  (spec 16: columns become cuboids of particles when tilted). */
function fillRect(
  t: Float32Array,
  i: number,
  j: number,
  n: number,
  x0: number,
  y0: number,
  x1: number,
  y1: number,
  depth: number,
): void {
  const w = x1 - x0
  const h = y1 - y0
  let u = frac(0.5 + j * 0.7548776662)
  let v = frac(0.5 + j * 0.569840291)
  if (w > 3 * h || h > 3 * w) {
    const wide = w >= h
    const across = Math.max(1, Math.round(Math.sqrt((n * (wide ? h : w)) / Math.max(1e-9, wide ? w : h))))
    const along = Math.max(1, Math.ceil(n / across))
    const a = (Math.floor(j / across) + 0.5 + 0.5 * (hash01(i * 5 + 1) - 0.5)) / along
    const b = ((j % across) + 0.5 + 0.5 * (hash01(i * 5 + 2) - 0.5)) / across
    u = wide ? a : b
    v = wide ? b : a
  }
  const z = depth > 0 ? (frac(0.5 + j * 0.430159709) - 0.5) * depth : 0
  put4(t, i * 4, x0 + w * u, y0 + h * v, z, 1)
}

/** Area-true fill of a ring sector (09 §6.0 `fillArc`). */
function arcPoint(j: number, r0: number, r1: number, a0: number, a1: number): [number, number] {
  const u = frac(0.5 + j * 0.7548776662)
  const v = frac(0.5 + j * 0.569840291)
  const r = Math.sqrt(r0 * r0 + u * (r1 * r1 - r0 * r0))
  const a = a0 + v * (a1 - a0)
  return [Math.cos(a) * r, Math.sin(a) * r]
}

/** A Vogel disc: point j of n inside radius R. */
function vogel(j: number, n: number, R: number): [number, number] {
  const r = R * Math.sqrt((j + 0.5) / Math.max(1, n))
  const a = j * 2.39996323
  return [Math.cos(a) * r, Math.sin(a) * r]
}

function gauss(i: number): number {
  const u = Math.max(1e-6, hash01(i * 2 + 11))
  const v = hash01(i * 2 + 12)
  return Math.sqrt(-2 * Math.log(u)) * Math.cos(2 * Math.PI * v)
}

/** The local calendar day (days since 1970-01-01 in the record's own time zone) of object `i`.
 *  The snapshot carries UTC time (`t`) and the local hour; their difference is the zone's offset in
 *  whole hours (−9 … +14), and snapping to the local hour makes the date exact even for half-hour
 *  zones and for the few seconds the f32 time can be off. */
export function localDay(c: Columns, meta: VizMeta, i: number): number {
  const ms = meta.t0 + (c.t[i] ?? 0) * DAY
  const hour = c.hour[i] ?? 0
  const utcH = ((Math.floor(ms / 3_600_000) % 24) + 24) % 24
  const delta = (((hour - utcH) % 24) + 24) % 24
  const off = delta > 14 ? delta - 24 : delta
  let local = ms + off * 3_600_000
  const lh = ((Math.floor(local / 3_600_000) % 24) + 24) % 24
  if (lh === (hour + 1) % 24) local = Math.floor(local / 3_600_000) * 3_600_000 - 1
  else if (lh === (hour + 23) % 24) local = (Math.floor(local / 3_600_000) + 1) * 3_600_000
  return Math.floor(local / DAY)
}

/** Month number (year · 12 + month) of a local day. */
export function monthOfDay(d: number): number {
  const x = new Date(d * DAY)
  return x.getUTCFullYear() * 12 + x.getUTCMonth()
}

export const monthLabel = (m: number): string => `${MONTHS[m % 12] ?? ''} ${String(Math.floor(m / 12))}`
export const monthKey = (m: number): string =>
  `${String(Math.floor(m / 12))}-${String((m % 12) + 1).padStart(2, '0')}`
export const dayKey = (d: number): string => new Date(d * DAY).toISOString().slice(0, 10)
/** "4 Jun 2026" of a local day (09 §6.0). */
export const dayLabel = (d: number): string => {
  const x = new Date(d * DAY)
  return `${String(x.getUTCDate())} ${MONTHS[x.getUTCMonth()] ?? ''} ${String(x.getUTCFullYear())}`
}
const dayOfKey = (k: string): number => Math.round(Date.parse(`${k}T00:00:00Z`) / DAY)

const lt = (a: string, b: string): number => (a < b ? -1 : a > b ? 1 : 0)

function records(c: Columns): number[] {
  const out: number[] = []
  for (let i = 0; i < c.n; i++) if (c.layer[i] === LAYER.record) out.push(i)
  return out
}

function blank(n: number): AnswerOut {
  return {
    target: new Float32Array(n * 4),
    color: new Uint8Array(n),
    size: new Float32Array(n).fill(0.4),
    group: new Uint32Array(n),
    anchors: [],
    sentence: {},
    overlay: { paths: [], dots: [] },
    marks: {},
  }
}

/** One point size for a whole view from the mean area each particle has (world units²): a small record
 *  gets larger points, a large one the standard size, so marks read filled at every size while the
 *  density stays the same in every mark (09 §6.0). About 470 px per world unit in the start view. */
function pointScale(areaPerParticle: number): number {
  const spacingPx = Math.sqrt(Math.max(0, areaPerParticle)) * 470
  return Math.min(3.2, Math.max(1, (0.55 * spacingPx) / 2.2))
}

function place(out: AnswerOut, i: number, color: number, group: number, size = 1): void {
  out.color[i] = color
  out.group[i] = group
  out.size[i] = size
}

/** Month ticks along x for months m0…m1 (at most `max` labels, Jan always when it falls on a tick). */
function monthTicks(m0: number, m1: number, xOf: (m: number) => number, y: number, max = 12): Anchor[] {
  const span = m1 - m0 + 1
  const step = [1, 2, 3, 6, 12, 24].find((s) => span / s <= max) ?? 24
  const out: Anchor[] = []
  for (let m = m0; m <= m1; m++) {
    if ((m - m0) % step !== 0 && !(step >= 12 && m % 12 === 0)) continue
    out.push({ key: `t${String(m)}`, label: monthLabel(m), x: xOf(m), y, z: 0, count: 0, kind: 'tick' })
  }
  return out
}

/** Groups of records by the Down axis, sorted by count (desc) then name (09 §6.0 ties). */
function groupList(
  c: Columns,
  meta: VizMeta,
  by: GroupBy,
  recs: number[],
): { key: number; label: string; members: number[] }[] {
  const g = grouping(c, meta, by)
  const map = new Map<number, number[]>()
  for (const i of recs) {
    const k = g.key(i)
    const l = map.get(k)
    if (l === undefined) map.set(k, [i])
    else l.push(i)
  }
  return [...map.entries()]
    .map(([key, members]) => ({ key, label: g.label(key), members }))
    .sort((a, b) => b.members.length - a.members.length || lt(a.label, b.label))
}

/** Map from database reference (`records.num`) to object id, for the references a route names. */
function oidsOf(c: Columns, refs: Iterable<number>): Map<number, number> {
  const want = new Set(refs)
  const out = new Map<number, number>()
  if (want.size === 0) return out
  for (let i = 0; i < c.n; i++)
    if (c.layer[i] === LAYER.record && want.has(c.ref[i] ?? -1)) out.set(c.ref[i] ?? -1, i)
  return out
}

/** A frame point (kind 'bound'): the camera frames it, no label is drawn — the room the labels of a
 *  view need beside its particles. */
function bound(out: AnswerOut, x: number, y: number): void {
  out.anchors.push({
    key: `bound${String(out.anchors.length)}`,
    label: '',
    x,
    y,
    z: 0,
    count: 0,
    kind: 'bound',
    ring: [x, y, 0, 0, -1],
  })
}

/** No morph to black (D-061): every record a view leaves without a mark (alpha 0) becomes a sample
 *  of the view's own lines — glyph rims, lifelines, chain links — dim and small, so the picture is
 *  built by the particles that fly in instead of fading out and drawing itself afterwards. `lines`
 *  are x, y, z triples; NaN starts a new piece. */
function parkOnLines(
  out: AnswerOut,
  c: Columns,
  lines: number[],
  alpha: number,
  size: number,
  color = DIM,
  limit = Infinity,
): void {
  const seg: number[] = [] // x0 y0 z0 x1 y1 z1 cumulative-length
  let total = 0
  for (let k = 0; k + 5 < lines.length; k += 3) {
    const x0 = lines[k] ?? NaN
    const x1 = lines[k + 3] ?? NaN
    if (Number.isNaN(x0) || Number.isNaN(x1)) continue
    const y0 = lines[k + 1] ?? 0
    const z0 = lines[k + 2] ?? 0
    const y1 = lines[k + 4] ?? 0
    const z1 = lines[k + 5] ?? 0
    const l = Math.hypot(x1 - x0, y1 - y0, z1 - z0)
    if (l <= 0) continue
    total += l
    seg.push(x0, y0, z0, x1, y1, z1, total)
  }
  if (total <= 0) return
  let j = 0
  for (let i = 0; i < c.n && j < limit; i++) {
    if (c.layer[i] !== LAYER.record || (out.target[i * 4 + 3] ?? 0) > 0) continue
    const at = frac(0.5 + j++ * 0.7548776662) * total
    let lo = 0
    let hi = seg.length / 7 - 1
    while (lo < hi) {
      const m = (lo + hi) >> 1
      if ((seg[m * 7 + 6] ?? 0) < at) lo = m + 1
      else hi = m
    }
    const b = lo * 7
    const end = seg[b + 6] ?? 0
    const len = Math.hypot(
      (seg[b + 3] ?? 0) - (seg[b] ?? 0),
      (seg[b + 4] ?? 0) - (seg[b + 1] ?? 0),
      (seg[b + 5] ?? 0) - (seg[b + 2] ?? 0),
    )
    const u = len > 0 ? 1 - (end - at) / len : 0
    const jx = (hash01(i * 13 + 3) - 0.5) * 0.006
    const jy = (hash01(i * 13 + 4) - 0.5) * 0.006
    put4(
      out.target,
      i * 4,
      (seg[b] ?? 0) + ((seg[b + 3] ?? 0) - (seg[b] ?? 0)) * u + jx,
      (seg[b + 1] ?? 0) + ((seg[b + 4] ?? 0) - (seg[b + 1] ?? 0)) * u + jy,
      (seg[b + 2] ?? 0) + ((seg[b + 5] ?? 0) - (seg[b + 2] ?? 0)) * u,
      alpha,
    )
    out.size[i] = size
    out.color[i] = color
  }
}

const path = (cls: string, pts: number[], color?: number): OverlayPath =>
  color === undefined ? { pts, cls } : { pts, cls, color }
const dot = (x: number, y: number, z: number, r: number, cls: string, color?: number): OverlayDot =>
  color === undefined ? { x, y, z, r, cls } : { x, y, z, r, cls, color }

// ---------- 6.10 Columns ----------

/** Columns (09 §6.10): stacked monthly columns by kind, the largest kind at the bottom, a common
 *  scale; the cumulative line on a second scale (right). */
export function columns(c: Columns, meta: VizMeta, depth: boolean): AnswerOut {
  const out = blank(c.n)
  const recs = records(c)
  if (recs.length === 0) {
    out.sentence = { total: 0 }
    return out
  }
  const month = new Map<number, number>()
  let m0 = Infinity
  let m1 = -Infinity
  for (const i of recs) {
    const m = monthOfDay(localDay(c, meta, i))
    month.set(i, m)
    m0 = Math.min(m0, m)
    m1 = Math.max(m1, m)
  }
  const M = m1 - m0 + 1
  // kinds ordered by their total (largest at the bottom, 09 §6.10), ties by name
  const kindTotal = new Map<number, number>()
  for (const i of recs) kindTotal.set(c.kind[i] ?? 0, (kindTotal.get(c.kind[i] ?? 0) ?? 0) + 1)
  const kindName = (k: number): string => (k === 0 ? 'unsorted' : (meta.kinds[k] ?? 'other'))
  const kinds = [...kindTotal.keys()].sort(
    (a, b) => (kindTotal.get(b) ?? 0) - (kindTotal.get(a) ?? 0) || lt(kindName(a), kindName(b)),
  )
  const rankOf = new Map(kinds.map((k, r) => [k, r]))
  const perMonth = new Array<number>(M).fill(0)
  const cell = new Map<number, number[]>() // month·64 + kind rank → members
  for (const i of recs) {
    const mi = (month.get(i) ?? m0) - m0
    perMonth[mi] = (perMonth[mi] ?? 0) + 1
    const key = mi * 64 + (rankOf.get(c.kind[i] ?? 0) ?? 0)
    const l = cell.get(key)
    if (l === undefined) cell.set(key, [i])
    else l.push(i)
  }
  const nMax = Math.max(1, ...perMonth)
  // the chart from −1.55 to 1.15, the legend right of it
  const W = 2.7
  const H = 1.5
  const colW = W / M
  const bw = 0.72 * colW
  const x0 = -1.55
  const xEnd = x0 + W
  const yBase = -H / 2
  const u = H / nMax
  const ps = pointScale(bw * u)
  const xc = (mi: number): number => x0 + (mi + 0.5) * colW
  for (let mi = 0; mi < M; mi++) {
    let y = yBase
    for (let r = 0; r < kinds.length; r++) {
      const members = cell.get(mi * 64 + r)
      if (members === undefined) continue
      members.sort((a, b) => (c.t[a] ?? 0) - (c.t[b] ?? 0) || a - b)
      const h = members.length * u
      members.forEach((i, j) => {
        fillRect(out.target, i, j, members.length, xc(mi) - bw / 2, y, xc(mi) + bw / 2, y + h, depth ? bw : 0)
        place(out, i, categoryColour(meta, 'kind', kinds[r] ?? 0), mi, ps)
      })
      out.marks[`${monthKey(mi + m0)}|${kindName(kinds[r] ?? 0)}`] = members.length
      y += h
    }
    out.marks[monthKey(mi + m0)] = perMonth[mi] ?? 0
  }
  // cumulative line (second scale, right): one point per column top centre
  const total = recs.length
  if (M > 1) {
    const pts: number[] = []
    let cum = 0
    for (let mi = 0; mi < M; mi++) {
      cum += perMonth[mi] ?? 0
      const y = yBase + (H * cum) / total
      pts.push(xc(mi), y, 0)
      out.overlay.dots.push(dot(xc(mi), y, 0, 1.6, 'node'))
    }
    out.overlay.paths.push(path('cum', pts))
    out.anchors.push({
      key: 'cumTop',
      label: `${total.toLocaleString('en')} in all`,
      x: xEnd + 0.03,
      y: yBase + H,
      z: 0,
      count: 0,
      kind: 'axisR',
    })
  }
  out.overlay.paths.push(path('axis', [x0 - 0.02, yBase, 0, xEnd + 0.02, yBase, 0]))
  // left scale (entries per month) and right scale (entries in all, the cumulative line): three ticks
  for (const f of [0, 0.5, 1]) {
    out.anchors.push({
      key: `y${String(f)}`,
      label: Math.round(nMax * f).toLocaleString('en'),
      x: x0 - 0.05,
      y: yBase + H * f,
      z: 0,
      count: 0,
      kind: 'axis',
    })
    if (M > 1 && f > 0 && f < 1)
      out.anchors.push({
        key: `yr${String(f)}`,
        label: Math.round(total * f).toLocaleString('en'),
        x: xEnd + 0.03,
        y: yBase + H * f,
        z: 0,
        count: 0,
        kind: 'axisR',
      })
  }
  out.overlay.paths.push(path('axis', [x0 - 0.02, yBase, 0, x0 - 0.02, yBase + H, 0]))
  if (M > 1) out.overlay.paths.push(path('axis', [xEnd + 0.02, yBase, 0, xEnd + 0.02, yBase + H, 0]))
  out.anchors.push(...monthTicks(m0, m1, (m) => xc(m - m0), yBase - 0.05))
  // legend right: one entry per kind, top = the largest
  kinds.forEach((k, r) => {
    const y = yBase + H - 0.12 - r * 0.11
    out.anchors.push({
      key: `k${String(k)}`,
      g: -1,
      label: kindName(k),
      x: xEnd + 0.3,
      y,
      z: 0,
      count: kindTotal.get(k) ?? 0,
      kind: 'legend',
      c: categoryColour(meta, 'kind', k),
    })
  })
  bound(out, x0 - 0.22, yBase - 0.16)
  bound(out, xEnd + 0.6, yBase + H)
  let maxI = 0
  perMonth.forEach((n, k) => {
    if (n > (perMonth[maxI] ?? 0)) maxI = k
  })
  out.sentence = { total, months: M, max: nMax, maxMonth: monthKey(maxI + m0) }
  return out
}

// ---------- 6.11 Bars ----------

/** Bars (09 §6.11): horizontal bars by the Down axis, descending, top 20 + "Other"; "Not in a space"
 *  (the absence of a group) stands last in neutral grey and is never the answer's hero (D-061). A light
 *  value axis below; the largest real group is highlighted with its boxed value. */
/** entries per unit of bar area at full light (Bars) */
const BAR_DENSITY = 60000

export function bars(c: Columns, meta: VizMeta, by: GroupBy, depth: boolean): AnswerOut {
  const out = blank(c.n)
  const recs = records(c)
  if (recs.length === 0) {
    out.sentence = { total: 0 }
    return out
  }
  const all = groupList(c, meta, by, recs)
  for (const g of all) out.marks[g.label] = g.members.length
  const neutral = all.filter((g) => isNeutral(meta, by, g.key))
  let list = all.filter((g) => !isNeutral(meta, by, g.key))
  if (list.length > 20) {
    const rest = list.slice(19).flatMap((g) => g.members)
    list = [...list.slice(0, 19), { key: -1, label: 'Other', members: rest }]
  }
  list = [...list, ...neutral]
  const K = list.length
  // 14 px bar, 6 px gap (09 §6.11) at the densest; with fewer rows they grow so the picture fills the
  // free canvas (D-061, critic 5A item 6)
  const pitch = Math.max(0.1, Math.min(0.17, 1.9 / Math.max(1, K)))
  const bh = pitch * 0.7
  const top = (K * pitch) / 2
  const nMax = Math.max(1, ...list.map((g) => g.members.length))
  const x0 = -0.9
  const L = 2.3
  const ps = pointScale((bh * L * recs.length) / nMax / recs.length)
  const hero = list.find((g) => !isNeutral(meta, by, g.key) && g.key !== -1)
  list.forEach((g, k) => {
    const yc = top - (k + 0.5) * pitch
    const len = (L * g.members.length) / nMax
    const col = categoryColour(meta, by, g.key)
    g.members.sort((a, b) => (c.t[a] ?? 0) - (c.t[b] ?? 0) || a - b)
    // additive light: a bar far denser than the rest (a record mostly "Not in a space") is dimmed so
    // it never burns to a white block
    const alpha = Math.max(0.12, Math.min(1, (BAR_DENSITY * bh * len) / Math.max(1, g.members.length)))
    g.members.forEach((i, j) => {
      fillRect(out.target, i, j, g.members.length, x0, yc - bh / 2, x0 + len, yc + bh / 2, depth ? bh : 0)
      out.target[i * 4 + 3] = alpha
      place(out, i, col, k, ps)
    })
    out.anchors.push({
      key: `b${String(g.key)}`,
      g: k,
      label: g.label,
      x: x0 - 0.03,
      y: yc,
      z: 0,
      count: g.members.length,
      kind: 'row',
      c: col,
      ...(g === hero ? { hi: true } : {}),
    })
    if (g === hero)
      out.anchors.push({
        key: 'heroValue',
        label: pctOf(g.members.length, recs.length),
        x: x0 + len + 0.03,
        y: yc,
        z: 0,
        count: 0,
        kind: 'axisR',
      })
  })
  // the value axis: a baseline under the bars with three ticks
  const yA = top - K * pitch - 0.03
  out.overlay.paths.push(path('axis', [x0, top + 0.02, 0, x0, yA, 0]))
  out.overlay.paths.push(path('axis', [x0, yA, 0, x0 + L, yA, 0]))
  for (const f of [0, 0.5, 1]) {
    const v = Math.round(nMax * f)
    out.anchors.push({
      key: `bx${String(f)}`,
      label: v.toLocaleString('en'),
      x: x0 + (L * v) / nMax,
      y: yA - 0.02,
      z: 0,
      count: 0,
      kind: 'tick',
    })
  }
  bound(out, x0 - 0.75, top)
  bound(out, x0 + L + 0.2, yA - 0.1)
  const none = neutral.reduce((a, g) => a + (g.key === -1 ? 0 : g.members.length), 0)
  out.sentence = {
    group: hero?.label ?? '',
    n: hero?.members.length ?? 0,
    total: recs.length,
    k: Object.keys(out.marks).length,
    ...(none > 0 ? { none } : {}),
  }
  return out
}

/** "39%" of a share (09 §6.0), for a boxed value beside a bar. */
function pctOf(part: number, whole: number): string {
  if (whole <= 0) return '0%'
  const p = (100 * part) / whole
  return p > 0 && p < 0.5 ? '<1%' : `${String(Math.round(p))}%`
}

// ---------- 6.12 Ranks ----------

/** Ranks (09 §6.12): a bump chart of the top-10 groups per month; nodes are clusters of the month's
 *  entries, groups that leave the top 10 run out below. */
export function ranks(c: Columns, meta: VizMeta, by: GroupBy, depth: boolean): AnswerOut {
  const out = blank(c.n)
  const recs = records(c)
  const groups = groupList(c, meta, by, recs)
  const monthOf = new Map<number, number>()
  const periodSet = new Set<number>()
  for (const i of recs) {
    const m = monthOfDay(localDay(c, meta, i))
    monthOf.set(i, m)
    periodSet.add(m)
  }
  const periods = [...periodSet].sort((a, b) => a - b)
  const P = periods.length
  out.sentence = { periods: P }
  if (P === 0) return out
  const pIndex = new Map(periods.map((m, k) => [m, k]))
  // counts[g][p] and ranks per period: count desc, name asc, every group ranked (zero last)
  const counts = groups.map(() => new Array<number>(P).fill(0))
  const cells = groups.map(() => periods.map(() => [] as number[]))
  groups.forEach((g, gi) => {
    for (const i of g.members) {
      const p = pIndex.get(monthOf.get(i) ?? 0) ?? 0
      const row = counts[gi]
      if (row !== undefined) row[p] = (row[p] ?? 0) + 1
      cells[gi]?.[p]?.push(i)
    }
  })
  const rank = groups.map(() => new Array<number>(P).fill(0))
  for (let p = 0; p < P; p++) {
    const order = groups
      .map((g, gi) => ({ gi, n: counts[gi]?.[p] ?? 0, label: g.label }))
      .sort((a, b) => b.n - a.n || lt(a.label, b.label))
    order.forEach((o, r) => {
      const row = rank[o.gi]
      if (row !== undefined) row[p] = r + 1
    })
  }
  const shown = groups
    .map((_, gi) => gi)
    .filter((gi) => periods.some((_, p) => (counts[gi]?.[p] ?? 0) > 0 && (rank[gi]?.[p] ?? 99) <= 10))
  // movement (09 §6.12): mean rank of the last k periods against the k before (k = 3, fewer when
  // short); the drawn lines are the same 3-period means, so a line ends where the sentence says
  const k = Math.min(3, Math.floor(P / 2))
  const mean = (gi: number, a: number, b: number): number => {
    let sum = 0
    for (let q = a; q < b; q++) sum += rank[gi]?.[q] ?? 0
    return sum / (b - a)
  }
  let rise: { gi: number; d: number; a: number; b: number } | null = null
  let fall: { gi: number; d: number; a: number; b: number } | null = null
  if (P >= 2)
    // candidates in name order, so a tie keeps the alphabetically first
    for (const gi of [...shown].sort((a, b) => lt(groups[a]?.label ?? '', groups[b]?.label ?? ''))) {
      const a = mean(gi, P - 2 * k, P - k)
      const b = mean(gi, P - k, P)
      const d = a - b
      if (d > 0 && (rise === null || d > rise.d)) rise = { gi, d, a, b }
      if (d < 0 && (fall === null || -d > fall.d)) fall = { gi, d: -d, a, b }
    }
  const smoothed = (gi: number, p: number): number => {
    const w = Math.max(1, Math.min(k, p + 1))
    return mean(gi, p - w + 1, p + 1)
  }
  // x by the month itself (regular ticks even where a month has no entries)
  const mFirst = periods[0] ?? 0
  const mLast = periods[P - 1] ?? 0
  const xOfM = (m: number): number =>
    P === 1 ? 0 : -1.4 + (2.8 * (m - mFirst)) / Math.max(1, mLast - mFirst)
  const xOf = (p: number): number => xOfM(periods[p] ?? 0)
  const rows = Math.max(1, Math.min(10, groups.length))
  const step = Math.min(0.16, 1.44 / Math.max(1, rows - 1))
  const yOf = (r: number): number => (r <= 10.5 ? 0.72 - (r - 1) * step : 0.72 - rows * step - 0.12)
  let cellMax = 1
  for (const gi of shown) for (let p = 0; p < P; p++) cellMax = Math.max(cellMax, counts[gi]?.[p] ?? 0)
  const focus = new Set<number>()
  if (rise !== null) focus.add(rise.gi)
  if (fall !== null) focus.add(fall.gi)
  shown.forEach((gi, si) => {
    const pts: number[] = []
    const lit = focus.size === 0 || focus.has(gi)
    const col = categoryColour(meta, by, groups[gi]?.key ?? 0)
    for (let p = 0; p < P; p++) {
      const r = rank[gi]?.[p] ?? 99
      const n = counts[gi]?.[p] ?? 0
      const x = xOf(p)
      const y = yOf(Math.min(10.5, smoothed(gi, p)))
      pts.push(x, y, 0)
      out.marks[`${groups[gi]?.label ?? ''}@${monthKey(periods[p] ?? 0)}`] = r
      const R = 0.012 + 0.05 * Math.sqrt(n / cellMax)
      const members = cells[gi]?.[p] ?? []
      members.forEach((i, j) => {
        const [dx, dy] = vogel(j, members.length, R)
        const z = depth ? (hash01(i * 7 + 1) - 0.5) * R * 1.4 : 0
        put4(out.target, i * 4, x + dx, y + dy, z, (r <= 10 ? 1 : 0.35) * (lit ? 1 : 0.3))
        place(out, i, col, si, 1.4)
      })
    }
    out.overlay.paths.push(path(lit ? 'bumpHi' : 'bump', pts, col))
    const last = P - 1
    out.anchors.push({
      key: `r${String(groups[gi]?.key ?? gi)}`,
      g: si,
      label: groups[gi]?.label ?? '',
      x: xOf(last) + 0.07,
      y: yOf(Math.min(10.5, smoothed(gi, last))),
      z: 0,
      count: groups[gi]?.members.length ?? 0,
      kind: 'legend',
      c: col,
      ...(focus.has(gi) ? { hi: true } : {}),
    })
  })
  for (let r = 1; r <= rows; r++)
    out.anchors.push({
      key: `rk${String(r)}`,
      label: `#${String(r)}`,
      x: xOf(0) - 0.08,
      y: yOf(r),
      z: 0,
      count: 0,
      kind: 'axis',
    })
  const yAxis = yOf(rows) - 0.14
  out.overlay.paths.push(path('axis', [xOf(0), yAxis + 0.05, 0, xOf(P - 1), yAxis + 0.05, 0]))
  out.anchors.push(...monthTicks(mFirst, mLast, xOfM, yAxis, 8))
  bound(out, xOf(0) - 0.25, yAxis - 0.1)
  bound(out, xOf(P - 1) + 0.5, 0.8)
  if (P < 2) return out
  out.sentence = {
    periods: P,
    ...(rise !== null
      ? { g: groups[rise.gi]?.label ?? '', a: Math.round(rise.a), b: Math.round(rise.b) }
      : {}),
    ...(fall !== null
      ? { g2: groups[fall.gi]?.label ?? '', c: Math.round(fall.a), d: Math.round(fall.b) }
      : {}),
  }
  return out
}

// ---------- 6.13 Quiet ----------

/** Quiet (09 §6.13): a constellation of groups, x = days since last activity (log 1 → 1,000),
 *  y = size (log); groups quiet for at least X days bright, the rest dimmed to 8 %. */
export function quiet(c: Columns, meta: VizMeta, by: GroupBy, p: AnswerBParams, depth: boolean): AnswerOut {
  const out = blank(c.n)
  const recs = records(c)
  const X = Math.max(1, p.quietDays)
  out.sentence = { n: 0, X }
  if (recs.length === 0) return out
  const groups = groupList(c, meta, by, recs)
  const nMax = Math.max(1, ...groups.map((g) => g.members.length))
  // when each group was last active, first: the time axis spans only the decades the groups and the
  // threshold need (critic 5A item 6: two thirds of a 1,000-day axis stood empty)
  const lastOf = groups.map((g) => {
    let lastT = -Infinity
    let lastI = g.members[0] ?? 0
    for (const i of g.members)
      if ((c.t[i] ?? 0) > lastT) {
        lastT = c.t[i] ?? 0
        lastI = i
      }
    return { lastI, since: (p.now - (meta.t0 + lastT * DAY)) / DAY }
  })
  const far = Math.max(X * 2, ...lastOf.map((l) => l.since * 1.3))
  const decadesX = Math.max(1, Math.min(3, Math.ceil(Math.log10(Math.max(10, far)))))
  const xMax = 10 ** decadesX
  const lx = (d: number): number => -1.4 + (2.8 * Math.log10(Math.min(xMax, Math.max(1, d)))) / decadesX
  const ly = (n: number): number =>
    -0.8 + (1.6 * Math.log10(Math.max(1, n))) / Math.max(1, Math.log10(Math.max(10, nMax)))
  const discArea = groups.reduce(
    (a, g) => a + Math.PI * (0.025 + 0.16 * Math.sqrt(g.members.length / nMax)) ** 2,
    0,
  )
  const ps = pointScale(discArea / recs.length)
  let quietN = 0
  let biggest: { label: string; last: number; n: number } | null = null
  // the discs: where they stand by their numbers, then nudged apart up and down (never along the time
  // axis, which carries the meaning) so two groups never cover each other
  const discs = groups.map((g, k) => {
    const since = lastOf[k]?.since ?? 0
    return { x: lx(since), y: ly(g.members.length), r: 0.025 + 0.16 * Math.sqrt(g.members.length / nMax) }
  })
  for (let it = 0; it < 40; it++)
    for (let a = 0; a < discs.length; a++)
      for (let b = a + 1; b < discs.length; b++) {
        const A = discs[a]
        const B = discs[b]
        if (A === undefined || B === undefined) continue
        const dx = B.x - A.x
        const dy = B.y - A.y
        const need = A.r + B.r + 0.02
        const d = Math.hypot(dx, dy)
        if (d >= need || Math.abs(dx) >= need) continue
        // vertical room that clears the pair at this horizontal distance
        const want = Math.sqrt(Math.max(0, need * need - dx * dx))
        const push = (want - Math.abs(dy)) / 2 + 1e-4
        const sgn = dy > 0 || (dy === 0 && b > a) ? 1 : -1
        A.y -= sgn * push
        B.y += sgn * push
      }
  groups.forEach((g, k) => {
    const lastI = lastOf[k]?.lastI ?? g.members[0] ?? 0
    const since = lastOf[k]?.since ?? 0
    // "Not in a space" is no area that can go quiet: it stays grey and out of the answer (D-061)
    const neutral = isNeutral(meta, by, g.key)
    const isQuiet = since >= X && !neutral
    out.marks[g.label] = since
    const lastDay = localDay(c, meta, lastI)
    if (isQuiet) {
      quietN++
      if (biggest === null) biggest = { label: g.label, last: lastDay, n: g.members.length }
    }
    const cx = discs[k]?.x ?? lx(since)
    const cy = discs[k]?.y ?? ly(g.members.length)
    const R = discs[k]?.r ?? 0.05
    const col = neutral ? 13 : isQuiet ? categoryColour(meta, by, g.key) : DIM
    g.members.forEach((i, j) => {
      const [dx, dy] = vogel(j, g.members.length, R)
      const z = depth ? (hash01(i * 3 + 5) - 0.5) * R * 1.2 : 0
      // the active groups stay readable behind the quiet ones (critic 5A: dimmed until invisible)
      put4(out.target, i * 4, cx + dx, cy + dy, z, isQuiet ? 1 : 0.3)
      place(out, i, col, k, ps)
    })
    out.anchors.push({
      key: `q${String(g.key)}`,
      g: k,
      label: g.label,
      x: cx + R * 0.7,
      y: cy + R * 0.7,
      z: 0,
      count: g.members.length,
      kind: isQuiet ? 'group' : 'faint',
      disc: [cx, cy, 0, R],
      c: col,
    })
  })
  // the size axis (log): a line on the left with three ticks, on the same plane as the balls
  out.overlay.paths.push(path('axis', [-1.45, -0.95, 0, -1.45, 0.85, 0]))
  const decades = Math.max(1, Math.ceil(Math.log10(Math.max(10, nMax))))
  for (let e = 0; e <= decades; e++) {
    const v = 10 ** e
    if (v > nMax * 1.5 && e > 0) break
    out.anchors.push({
      key: `qy${String(e)}`,
      label: v.toLocaleString('en'),
      x: -1.48,
      y: ly(v),
      z: 0,
      count: 0,
      kind: 'axis',
    })
  }
  out.anchors.push({ key: 'qyName', label: 'Entries', x: -1.45, y: 0.92, z: 0, count: 0, kind: 'axisTop' })
  const xX = lx(X)
  out.overlay.paths.push(path('vline', [xX, -0.95, 0, xX, 0.95, 0]))
  out.overlay.paths.push(path('axis', [-1.45, -0.95, 0, 1.45, -0.95, 0]))
  out.anchors.push({ key: 'xX', label: `${String(X)} days`, x: xX, y: 0.97, z: 0, count: 0, kind: 'axisTop' })
  for (const d of [1, 10, 100, 1000].filter((v) => v <= xMax))
    out.anchors.push({
      key: `xd${String(d)}`,
      label: d === 1 ? '1 day' : `${d.toLocaleString('en')} days`,
      x: lx(d),
      y: -1.0,
      z: 0,
      count: 0,
      kind: 'tick',
    })
  bound(out, -1.55, -1.1)
  bound(out, 1.7, 1.05)
  const b = biggest as { label: string; last: number; n: number } | null
  if (b !== null) {
    const a = out.anchors.find((x) => x.label === b.label && x.kind === 'group')
    if (a !== undefined) a.hi = true
  }
  out.sentence =
    b === null ? { n: 0, X } : { n: quietN, X, g: b.label, date: dayLabel(b.last), day: dayKey(b.last) }
  return out
}

// ---------- 6.14 Strata ----------

/** Strata (09 §6.14): a layer per year (per month below two years), newest on top; within a layer
 *  the spaces by share, each in time order; directions bright and dead ends dark inside. */
export function strata(c: Columns, meta: VizMeta, p: AnswerBParams, depth: boolean): AnswerOut {
  const out = blank(c.n)
  const recs = records(c)
  if (recs.length === 0) {
    out.sentence = { total: 0 }
    return out
  }
  const dayOf = new Map<number, number>()
  let d0 = Infinity
  let d1 = -Infinity
  for (const i of recs) {
    const d = localDay(c, meta, i)
    dayOf.set(i, d)
    d0 = Math.min(d0, d)
    d1 = Math.max(d1, d)
  }
  const byYear = d1 - d0 >= 730
  const periodOf = (d: number): number => (byYear ? new Date(d * DAY).getUTCFullYear() : monthOfDay(d))
  const label = (q: number): string => (byYear ? String(q) : monthLabel(q))
  const layers = new Map<number, number[]>()
  for (const i of recs) {
    const q = periodOf(dayOf.get(i) ?? 0)
    const l = layers.get(q)
    if (l === undefined) layers.set(q, [i])
    else l.push(i)
  }
  const keys = [...layers.keys()].sort((a, b) => a - b) // oldest first = bottom
  const K = keys.length
  const H = 1.7
  const gap = 0.012
  const minTh = 0.03
  const N = recs.length
  const free = Math.max(0.1, H - K * minTh - (K - 1) * gap)
  const space = grouping(c, meta, 'space')
  const ps = pointScale((3.0 * free) / N)
  // inclusions from the directions route: the record that first carried each direction / dead end
  const dirs = p.extra?.directions ?? null
  const incl =
    dirs === null
      ? new Map<number, number>()
      : oidsOf(
          c,
          dirs.directions.flatMap((d) => (d.first_ref === null ? [] : [d.first_ref])),
        )
  const deadMap =
    dirs === null
      ? new Map<number, number>()
      : oidsOf(
          c,
          dirs.dead_ends.flatMap((d) => (d.ref === null ? [] : [d.ref])),
        )
  const inclSet = new Set(incl.values())
  const deadSet = new Set(deadMap.values())
  // the seams wobble like rock (09 §6.14: 0.6 · noise of the layer's thickness, at most 0.014)
  const wave = (k: number, x: number): number =>
    0.012 * (Math.sin(x * 3.1 + k * 1.7) + 0.6 * Math.sin(x * 7.3 + k * 4.1) + 0.3 * Math.sin(x * 13.7 + k))
  let y = -H / 2
  keys.forEach((q, k) => {
    const members = layers.get(q) ?? []
    const th = minTh + (free * members.length) / N
    const yLo = y
    const yHi = y + th
    // spaces by share inside the layer (largest first), each in time order
    const secs = new Map<number, number[]>()
    for (const i of members) {
      const s = space.key(i)
      const l = secs.get(s)
      if (l === undefined) secs.set(s, [i])
      else l.push(i)
    }
    const order = [...secs.entries()].sort((a, b) => b[1].length - a[1].length || a[0] - b[0])
    let x = -1.5
    const W = 3.0
    for (const [s, list] of order) {
      const w = (W * list.length) / members.length
      list.sort((a, b) => (c.t[a] ?? 0) - (c.t[b] ?? 0) || a - b)
      list.forEach((i, j) => {
        // blue-noise-like jitter around the time-ordered slot: grains, not an LED panel
        const px = x + (w * (j + 0.5 + 1.4 * (hash01(i * 11 + 5) - 0.5))) / list.length
        const lo = yLo + (k === 0 ? 0 : wave(k, px))
        const hi = yHi + (k === K - 1 ? 0 : wave(k + 1, px))
        const v = Math.min(1, Math.max(0, frac(0.5 + j * 0.569840291) + 0.18 * (hash01(i * 11 + 6) - 0.5)))
        const pz = depth ? (((c.project[i] ?? 0) % 7) / 6 - 0.5) * 0.5 + (hash01(i) - 0.5) * 0.06 : 0
        put4(out.target, i * 4, px, lo + (hi - lo) * (0.08 + 0.84 * v), pz, 1)
        const dir = inclSet.has(i)
        place(out, i, dir ? VIOLET_TINT : spaceColour(s), k, dir ? 2.2 * ps : ps)
        // a direction is ringed: it stands out of the rock even where the layer is dense
        if (dir) out.overlay.dots.push(dot(px, lo + (hi - lo) * (0.08 + 0.84 * v), pz, 5, 'inclRing'))
        if (deadSet.has(i))
          out.overlay.dots.push(dot(px, lo + (hi - lo) * (0.08 + 0.84 * v), pz, 3.5, 'deadEnd'))
      })
      x += w
    }
    out.marks[label(q)] = members.length
    out.anchors.push({
      key: `s${String(q)}`,
      g: k,
      label: label(q),
      x: -1.55,
      y: (yLo + yHi) / 2,
      z: 0,
      count: members.length,
      kind: 'row',
    })
    if (k > 0) {
      const pts: number[] = []
      for (let s = 0; s <= 48; s++) {
        const px = -1.5 + (3 * s) / 48
        pts.push(px, yLo - gap / 2 + wave(k, px), 0)
      }
      out.overlay.paths.push(path('stratum', pts))
    }
    y = yHi + gap
  })
  // what the bright and dark inclusions are
  if (dirs !== null) {
    out.anchors.push(
      {
        key: 'incl-dir',
        label: 'Direction',
        x: 1.56,
        y: H / 2 - 0.05,
        z: 0,
        count: incl.size,
        kind: 'legend',
        c: VIOLET_TINT,
      },
      {
        key: 'incl-dead',
        label: 'Dead end',
        x: 1.56,
        y: H / 2 - 0.16,
        z: 0,
        count: deadMap.size,
        kind: 'legend',
        c: DIM,
      },
    )
    bound(out, 2.2, H / 2)
  }
  bound(out, -1.95, -H / 2)
  const first = keys[0] ?? 0
  const last = keys[K - 1] ?? 0
  out.sentence = {
    total: N,
    periods: K,
    a: layers.get(first)?.length ?? 0,
    first: label(first),
    b: layers.get(last)?.length ?? 0,
    last: label(last),
    d:
      dirs === null ? 0 : dirs.directions.filter((x) => x.first_ref !== null && incl.has(x.first_ref)).length,
    e: dirs === null ? 0 : dirs.dead_ends.filter((x) => x.ref !== null && deadMap.has(x.ref)).length,
    // all of them, as Directions counts them: the sentence says how many have an entry of their own
    dAll: dirs === null ? 0 : dirs.directions.length,
    eAll: dirs === null ? 0 : dirs.dead_ends.length,
    routes: dirs === null ? 0 : 1,
  }
  return out
}

// ---------- 6.15 Seals ----------

/** Seals (09 §6.15): one glyph per day block in a calendar (months as columns, days as rows) —
 *  hollow sealed, hollow with a dot pending, full stamped, red broken, dashed open — with satellites
 *  for what it holds, and the chain of the last 14 blocks on the right with their fingerprints. */
export function seals(c: Columns, data: SealsData | null | undefined, depth: boolean): AnswerOut {
  const out = blank(c.n)
  if (data === null || data === undefined) {
    out.sentence = { missing: 1 }
    return out
  }
  const blocks = data.blocks
  if (blocks.length === 0) {
    out.sentence = { d: 0 }
    return out
  }
  const days = blocks.map((b) => dayOfKey(b.day))
  const m0 = monthOfDay(Math.min(...days))
  const m1 = monthOfDay(Math.max(...days))
  const q = 0.1 // one calendar cell (24 px of the spec's 9-px glyph and 8-px orbit)
  const px = q / 24
  const R = 4.5 * px * 2.2
  const cols = m1 - m0 + 1
  // months a little more than a label's width apart, so every month's name stands under it
  const xOf = (m: number): number => -((cols - 1) * q * 2.6) / 2 + (m - m0) * q * 2.6
  const yOf = (dom: number): number => 1.5 - dom * q
  // a short span (up to 20 weeks) is laid out as weeks × weekdays instead of months × days: 31 rows
  // of two or three months left the picture a narrow strip in a wide canvas (critic 5A item 6)
  const firstDay = Math.round(Date.UTC(Math.floor(m0 / 12), m0 % 12, 1) / DAY)
  const lastDay = Math.round(Date.UTC(Math.floor((m1 + 1) / 12), (m1 + 1) % 12, 1) / DAY) - 1
  const wk = (d: number): number => Math.floor((d + 3) / 7)
  const dow = (d: number): number => (((d + 3) % 7) + 7) % 7 // Monday 0
  const W0 = wk(firstDay)
  const weeks = wk(lastDay) - W0 + 1
  const byWeek = weeks <= 20
  const g = q * 1.3
  const pos = (d: number): [number, number] =>
    byWeek
      ? [(-(weeks - 1) / 2 + (wk(d) - W0)) * g, (3 - dow(d)) * g]
      : [xOf(monthOfDay(d)), yOf(new Date(d * DAY).getUTCDate())]
  // records into blocks by their reference range (records.num rises with the ledger)
  const ranges = blocks
    .map((b, k) => ({ k, lo: b.lo ?? Infinity, hi: b.hi ?? -Infinity }))
    .filter((r) => r.lo <= r.hi)
    .sort((a, b) => a.lo - b.lo)
  const members = blocks.map(() => [] as number[])
  for (let i = 0; i < c.n; i++) {
    if (c.layer[i] !== LAYER.record) continue
    const ref = c.ref[i] ?? 0
    let lo = 0
    let hi = ranges.length - 1
    while (lo <= hi) {
      const m = (lo + hi) >> 1
      const r = ranges[m]
      if (r === undefined) break
      if (ref < r.lo) hi = m - 1
      else if (ref > r.hi) lo = m + 1
      else {
        members[r.k]?.push(i)
        break
      }
    }
  }
  const color: Record<string, number> = {
    open: TEXT,
    sealed: TEXT,
    pending: TEXT,
    stamped: EXTRA_COLOR.green,
    broken: EXTRA_COLOR.danger,
  }
  const rims: number[] = [] // every glyph's rim: where the particles fly
  const blockDays = new Set<number>()
  blocks.forEach((b, k) => {
    const d = days[k] ?? 0
    blockDays.add(d)
    const [x, y] = pos(d)
    const list = members[k] ?? []
    out.marks[b.day] = list.length
    // at most 64 particles draw the glyph brightly; the rest sit on its rim, dim (09 §6.5
    // representatives) — none is left out of the picture, so the morph never goes dark
    const reps = Math.min(64, list.length)
    list.forEach((i, j) => {
      const s = j % Math.max(1, reps)
      let p: [number, number]
      if (b.state === 'stamped' || b.state === 'broken') p = arcPoint(s, 0, R, 0, 2 * Math.PI)
      else if (b.state === 'open') {
        // dashed contour: eight dashes
        const [ax, ay] = arcPoint(s, R * 0.78, R, 0, Math.PI / 8)
        const a = Math.atan2(ay, ax) + Math.floor(frac(s * 0.618034) * 8) * (Math.PI / 4)
        const rr = Math.hypot(ax, ay)
        p = [Math.cos(a) * rr, Math.sin(a) * rr]
      } else p = arcPoint(s, R * 0.72, R, 0, 2 * Math.PI)
      const z = depth ? (frac(0.5 + s * 0.430159709) - 0.5) * R * 0.8 : 0
      if (j < reps) put4(out.target, i * 4, x + p[0], y + p[1], z, 1)
      else {
        const a = 2 * Math.PI * frac(0.5 + j * 0.618034)
        put4(out.target, i * 4, x + Math.cos(a) * R, y + Math.sin(a) * R, z, 0.5)
      }
      place(out, i, color[b.state] ?? TEXT, k, j < reps ? 0.8 : 0.6)
    })
    // the glyph itself (09 §6.15: 9 px), whatever the block holds: hollow, full, red, dashed
    const ring: number[] = []
    for (let s = 0; s <= 28; s++) {
      const a = (2 * Math.PI * s) / 28
      ring.push(x + Math.cos(a) * R, y + Math.sin(a) * R, 0)
    }
    rims.push(...ring, NaN, NaN, NaN)
    out.overlay.paths.push(path(`g-${b.state}`, ring))
    if (b.state === 'pending') out.overlay.dots.push(dot(x, y, 0, 1.6, 'pending'))
    // satellites: how much the block holds
    const sats = Math.ceil(Math.log2(1 + Math.max(0, b.entries)))
    for (let s = 0; s < sats; s++) {
      const a = (2 * Math.PI * s) / Math.max(1, sats) + Math.PI / 2
      out.overlay.dots.push(
        dot(x + Math.cos(a) * 8 * px * 2.2, y + Math.sin(a) * 8 * px * 2.2, 0, 0.9, 'sat'),
      )
    }
  })
  // every day of the shown months has its place: a day without a block is a 1-px outline (the gap
  // between two blocks is explained, not just empty)
  for (let m = m0; m <= m1; m++) {
    const first = Math.round(Date.UTC(Math.floor(m / 12), m % 12, 1) / DAY)
    for (let d = first; monthOfDay(d) === m; d++) {
      if (blockDays.has(d)) continue
      const [x, y] = pos(d)
      const h = R * 0.7
      out.overlay.paths.push(
        path('g-none', [x - h, y - h, 0, x + h, y - h, 0, x + h, y + h, 0, x - h, y + h, 0, x - h, y - h, 0]),
      )
    }
  }
  for (let m = m0; m <= m1; m++) {
    const first = Math.round(Date.UTC(Math.floor(m / 12), m % 12, 1) / DAY)
    out.anchors.push({
      key: `m${String(m)}`,
      label: MONTHS[m % 12] ?? '',
      x: byWeek ? pos(Math.max(first, firstDay))[0] : xOf(m),
      y: byWeek ? -3 * g - q * 0.9 : yOf(31) - q * 0.7,
      z: 0,
      count: 0,
      kind: 'tick',
    })
    if (m === m0 || m % 12 === 0)
      out.anchors.push({
        key: `y${String(m)}`,
        label: String(Math.floor(m / 12)),
        x: byWeek ? pos(Math.max(first, firstDay))[0] : xOf(m),
        y: byWeek ? 3 * g + q * 0.9 : yOf(1) + q * 0.9,
        z: 0,
        count: 0,
        kind: 'axisTop',
      })
  }
  if (byWeek)
    for (const [k, name] of [
      [0, 'Mon'],
      [2, 'Wed'],
      [4, 'Fri'],
      [6, 'Sun'],
    ] as const)
      out.anchors.push({
        key: `wd${String(k)}`,
        label: name,
        x: (-(weeks - 1) / 2) * g - q * 0.8,
        y: (3 - k) * g,
        z: 0,
        count: 0,
        kind: 'axis',
      })
  else
    for (const dom of [1, 8, 15, 22, 29])
      out.anchors.push({
        key: `d${String(dom)}`,
        label: String(dom),
        x: xOf(m0) - q * 0.8,
        y: yOf(dom),
        z: 0,
        count: 0,
        kind: 'axis',
      })
  // the chain: the last 14 blocks as interlocking links, each on its own day's row, its fingerprint
  // in mono on the same baseline; every other link seen edge-on, so they read as a chain
  const chain = blocks.slice(-14)
  const cx = byWeek ? ((weeks - 1) / 2) * g + q * 2.2 : xOf(m1) + q * 2.4
  const links: number[] = []
  chain.forEach((b, k) => {
    // on its day's row; in the week layout the links stand one under the other beside the grid
    const cy = byWeek
      ? 3 * g - (k * 6 * g) / Math.max(1, chain.length - 1)
      : yOf(new Date(dayOfKey(b.day) * DAY).getUTCDate())
    const edge = k % 2 === 1
    const hw = edge ? q * 0.07 : q * 0.22
    const hh = q * 0.68 // a link reaches into its neighbours: they interlock
    const pts: number[] = []
    for (let s = 0; s <= 32; s++) {
      const a = (2 * Math.PI * s) / 32
      // a stadium: straight sides, round ends
      const sx = Math.cos(a)
      const sy = Math.sin(a)
      pts.push(cx + sx * hw, cy + Math.sign(sy) * Math.min(hh, Math.abs(sy) * hh * 1.6) * 1, 0)
    }
    links.push(...pts, NaN, NaN, NaN)
    out.overlay.paths.push(path(b.state === 'broken' ? 'linkBroken' : 'link', pts))
    out.anchors.push({
      key: `fp${b.day}`,
      label: b.fp === null ? `${b.day.slice(5)} open` : b.fp.slice(0, 8),
      x: cx + q * 0.45,
      y: cy,
      z: 0,
      count: 0,
      kind: 'mono',
    })
  })
  // records outside every block fly to the chain's links
  parkOnLines(out, c, [...links, ...rims], 0.55, 0.7)
  if (byWeek) {
    bound(out, (-(weeks - 1) / 2) * g - q * 1.6, -3 * g - q * 1.4)
    bound(out, cx + q * 2.8, 3 * g + q * 1.2)
  } else {
    bound(out, xOf(m0) - q * 1.6, yOf(31) - q * 1.2)
    bound(out, cx + q * 2.8, yOf(1) + q * 0.8)
  }
  const sealed = blocks.filter((b) => b.state !== 'open').length
  const stamped = blocks.filter((b) => b.state === 'stamped').length
  const v = data.verify
  out.sentence = {
    d: blocks.length,
    s: sealed,
    t: stamped,
    checked: v === null ? 0 : 1,
    broken: v?.result === 'broken' ? 1 : 0,
    date: v?.broken_day === null || v?.broken_day === undefined ? '' : dayLabel(dayOfKey(v.broken_day)),
  }
  return out
}

// ---------- 6.16 Origins ----------

/** Origins (09 §6.16): three lanes over time (human, machine, quoted); lines from machine answers
 *  the person kept, revised or followed to the person's next words in that conversation; a short grey
 *  stroke down for a rejected one. */
export function origins(c: Columns, meta: VizMeta, depth: boolean): AnswerOut {
  const out = blank(c.n)
  const recs = records(c)
  if (recs.length === 0) {
    out.sentence = { all: 0 }
    return out
  }
  // time axis: local days, robust ends (1st and 99.5th percentile) like the other time forms
  const days = recs.map((i) => localDay(c, meta, i) + (c.hour[i] ?? 0) / 24)
  const sorted = [...days].sort((a, b) => a - b)
  const lo = sorted[Math.floor(sorted.length * 0.01)] ?? 0
  const hi = Math.max(lo + 1, sorted[Math.min(sorted.length - 1, Math.floor(sorted.length * 0.995))] ?? 1)
  const xOf = (d: number): number => -1.5 + 3 * Math.min(1, Math.max(0, (d - lo) / (hi - lo)))
  const lane = [0.55, 0, -0.55] // human, machine, quoted
  const laneColor = [HUMAN, MACHINE, EXTRA_COLOR.quoted]
  // "AI" as in Balance and Chord (critic 5A item 13: "Machine" here, "the AI" there)
  const names = ['Your words', 'AI words', 'Quoted']
  const counts = [0, 0, 0]
  let known = 0
  let kept = 0
  let rejected = 0
  const pos = new Map<number, [number, number, number]>()
  const ps = pointScale((3 * 3 * 0.28) / recs.length)
  recs.forEach((i, k) => {
    const a = Math.min(2, c.author[i] ?? 0)
    counts[a] = (counts[a] ?? 0) + 1
    // within its hour (no vertical stalks of one hour), spread inside its own lane only
    const x = xOf((days[k] ?? 0) + (hash01(i * 5 + 9) - 0.5) / 24)
    const y = (lane[a] ?? 0) + Math.max(-0.2, Math.min(0.2, gauss(i) * 0.08))
    const z = depth ? (hash01((c.conversation[i] ?? i) + 3) - 0.5) * 0.5 : 0
    put4(out.target, i * 4, x, y, z, 1)
    place(out, i, laneColor[a] ?? TEXT, a, ps)
    pos.set(i, [x, y, z])
    if (a === 1) {
      const r = meta.reactions[c.reaction[i] ?? 0] ?? 'none'
      if (r !== 'none') {
        known++
        if (r === 'rejected') rejected++
        else kept++
      }
    }
  })
  // reaction lines: a machine record with a reaction → the next own words in its conversation
  const pending = new Map<number, number[]>()
  const lines: Record<string, number[]> = { kept: [], revised: [], followed: [], rejected: [] }
  const LIMIT = 3000
  let drawn = 0
  const step = Math.max(1, Math.ceil(known / LIMIT))
  let seen = 0
  for (const i of recs) {
    const conv = c.conversation[i] ?? 0xffffffff
    const a = c.author[i] ?? 0
    if (a === 1) {
      const r = meta.reactions[c.reaction[i] ?? 0] ?? 'none'
      if (r === 'none') continue
      seen++
      if (seen % step !== 0 || drawn >= LIMIT) continue
      const p = pos.get(i)
      if (p === undefined) continue
      if (r === 'rejected') {
        lines['rejected']?.push(p[0], p[1], p[2], p[0], p[1] - 0.08, p[2])
        drawn++
      } else if (conv !== 0xffffffff) {
        const l = pending.get(conv)
        if (l === undefined) pending.set(conv, [i])
        else l.push(i)
      }
    } else if (a === 0 && conv !== 0xffffffff) {
      const l = pending.get(conv)
      if (l === undefined) continue
      const q = pos.get(i)
      for (const m of l) {
        const p = pos.get(m)
        const r = meta.reactions[c.reaction[m] ?? 0] ?? 'kept'
        if (p !== undefined && q !== undefined) {
          lines[r]?.push(p[0], p[1], p[2], q[0], q[1], q[2])
          drawn++
        }
      }
      pending.delete(conv)
    }
  }
  for (const [cls, pts] of Object.entries(lines))
    if (pts.length > 0) out.overlay.paths.push(path(`seg-${cls}`, pts))
  names.forEach((n, k) =>
    out.anchors.push({
      key: `o${String(k)}`,
      g: k,
      label: n,
      x: -1.55,
      y: lane[k] ?? 0,
      z: 0,
      count: counts[k] ?? 0,
      kind: 'row',
    }),
  )
  // what the reaction lines mean (rejected: a short grey stroke down)
  const REACT: [string, string, number][] = [
    ['kept', 'Kept', TEXT],
    ['revised', 'Revised', 3],
    ['followed', 'Followed', EXTRA_COLOR.green],
    ['rejected', 'Rejected', DIM],
  ]
  REACT.forEach(([k, name, col], j) =>
    out.anchors.push({
      key: `re-${k}`,
      label: name,
      x: -1.5 + j * 0.42,
      y: -1.02,
      z: 0,
      count: 0,
      kind: 'key',
      c: col,
    }),
  )
  const m0 = monthOfDay(Math.floor(lo))
  const m1 = monthOfDay(Math.floor(hi))
  out.anchors.push(...monthTicks(m0, m1, (m) => xOf(Date.UTC(Math.floor(m / 12), m % 12, 1) / DAY), -0.85, 8))
  bound(out, -2.0, 0)
  bound(out, 1.55, -1.1)
  out.marks = {
    human: counts[0] ?? 0,
    machine: counts[1] ?? 0,
    quoted: counts[2] ?? 0,
    known,
    kept,
    rejected,
    lines: drawn,
  }
  out.sentence = {
    all: recs.length,
    human: counts[0] ?? 0,
    machine: counts[1] ?? 0,
    known,
    kept,
    rejected,
  }
  return out
}

// ---------- 6.17 Directions ----------

const STATUS_COLOR: Record<string, number> = {
  open: EXTRA_COLOR.pale,
  tested: EXTRA_COLOR.periwinkle,
  held: EXTRA_COLOR.green,
  failed: EXTRA_COLOR.pink,
  dropped: DIM,
}
const STATUS_ORDER = ['open', 'tested', 'held', 'failed', 'dropped'] as const
const STATUS_NAME: Record<string, string> = {
  open: 'Open',
  tested: 'Tested',
  held: 'Came true',
  failed: 'Failed',
  dropped: 'Dropped',
}

/** Directions (09 §6.17): a lifeline per idea in order of first appearance, on a time axis with month
 *  ticks and today's line; open ideas run on to today, the others end at their outcome glyph; the
 *  attempts sit on the line, coloured by status (legend top right); dead ends as short dark branches.
 *  Every other record flies to the lifelines as their dust (no morph to black, D-061). */
export function directions(
  c: Columns,
  meta: VizMeta,
  data: DirectionsData | null | undefined,
  depth: boolean,
  now = NaN,
): AnswerOut {
  const out = blank(c.n)
  if (data === null || data === undefined) {
    out.sentence = { missing: 1 }
    return out
  }
  const list = data.directions
  if (list.length === 0) {
    out.sentence = { all: 0 }
    return out
  }
  const refs: number[] = []
  for (const d of list) {
    if (d.first_ref !== null) refs.push(d.first_ref)
    refs.push(...d.attempts)
  }
  const oid = oidsOf(c, refs)
  let t0 = Infinity
  let t1 = -Infinity
  for (const d of list) {
    t0 = Math.min(t0, d.first_at, ...d.attempt_at)
    t1 = Math.max(t1, d.first_at, d.outcome_at ?? -Infinity, ...d.attempt_at)
  }
  const today = Number.isFinite(now) && now > t0 ? now : NaN
  if (Number.isFinite(today)) t1 = Math.max(t1, today)
  if (t1 - t0 < DAY) t1 = t0 + DAY
  const X0 = -1.2
  const X1 = 1.5
  const xOf = (ms: number): number => X0 + ((X1 - X0) * (ms - t0)) / (t1 - t0)
  const N = list.length
  const pitch = Math.min(0.16, 1.9 / N)
  const yOf = (k: number): number => ((N - 1) * pitch) / 2 - k * pitch
  const yAxis = yOf(N - 1) - pitch * 0.9
  const used = new Set<number>()
  const row = new Map<string, number>()
  const life: number[][] = []
  list.forEach((d, k) => {
    row.set(d.id, k)
    const y = yOf(k)
    const col = STATUS_COLOR[d.status] ?? TEXT
    const end =
      d.status === 'open' && Number.isFinite(today)
        ? today
        : Math.max(d.first_at, d.outcome_at ?? -Infinity, ...d.attempt_at)
    const xs = xOf(d.first_at)
    const xe = Math.max(xOf(end), xs + 0.03)
    const z = depth ? (hash01(k * 31 + 7) - 0.5) * 0.3 : 0
    const pts = [xs, y, z, xe, y, z]
    life.push(pts)
    out.overlay.paths.push(path(`life-${d.status}`, pts))
    const start = d.first_ref === null ? undefined : oid.get(d.first_ref)
    if (start !== undefined && !used.has(start)) {
      used.add(start)
      put4(out.target, start * 4, xs, y, z, 1)
      place(out, start, col, k, 3.2)
    } else out.overlay.dots.push(dot(xs, y, z, 3, 'start', 0))
    d.attempts.forEach((r, j) => {
      const i = oid.get(r)
      if (i === undefined || used.has(i)) return
      used.add(i)
      put4(out.target, i * 4, xOf(d.attempt_at[j] ?? d.first_at), y, z, 1)
      place(out, i, col, k, 2)
    })
    if (d.status !== 'open') out.overlay.dots.push(dot(xe, y, z, 4, `outcome-${d.status}`))
    out.marks[d.id] = d.attempts.length
    const title = d.label.length > 40 ? `${d.label.slice(0, 39).trimEnd()}…` : d.label
    const n = d.attempts.length
    out.anchors.push({
      key: `dir${d.id}`,
      g: k,
      label: n > 0 ? `${title} · ${String(n)} ${n === 1 ? 'try' : 'tries'}` : title,
      x: xs - 0.015,
      y,
      z,
      count: n,
      kind: 'idea',
      c: col,
    })
  })
  for (const e of data.dead_ends) {
    const k = e.direction === null ? undefined : row.get(e.direction)
    const d = k === undefined ? undefined : list[k]
    if (k === undefined || d === undefined) continue
    // a branch off its idea's line, at its first appearance (inside the line's span)
    const end = Math.max(d.first_at, d.outcome_at ?? -Infinity, ...d.attempt_at)
    const x = xOf(Math.min(end, Math.max(d.first_at, e.first_at)))
    const y = yOf(k)
    const z = life[k]?.[2] ?? 0
    out.overlay.paths.push(path('deadBranch', [x, y, z, x + 0.06, y - pitch * 0.45, z]))
    out.overlay.dots.push(dot(x + 0.06, y - pitch * 0.45, z, 3.5, 'deadEnd'))
  }
  // the time axis: a baseline with month ticks, and today's line
  out.overlay.paths.push(path('axis', [X0 - 0.02, yAxis, 0, X1 + 0.02, yAxis, 0]))
  const d0 = Math.floor(t0 / DAY)
  const d1 = Math.floor(t1 / DAY)
  out.anchors.push(
    ...monthTicks(
      monthOfDay(d0),
      monthOfDay(d1),
      (m) => xOf(Date.UTC(Math.floor(m / 12), m % 12, 1)),
      yAxis - 0.03,
      8,
    ).filter((a) => a.x >= X0 - 0.01),
  )
  if (Number.isFinite(today)) {
    const xt = xOf(today)
    out.overlay.paths.push(path('vline', [xt, yAxis, 0, xt, yOf(0) + pitch * 0.7, 0]))
    out.anchors.push({
      key: 'today',
      label: 'Today',
      x: xt,
      y: yOf(0) + pitch * 0.75,
      z: 0,
      count: 0,
      kind: 'axisTop',
    })
  }
  // the status legend, top right: what each colour means and how many ideas have it
  let ly = yOf(0) + pitch * 0.2
  for (const st of STATUS_ORDER) {
    const n = list.filter((d) => d.status === st).length
    if (n === 0) continue
    out.anchors.push({
      key: `st-${st}`,
      label: STATUS_NAME[st] ?? st,
      x: X1 + 0.1,
      y: ly,
      z: 0,
      count: n,
      kind: 'legend',
      c: STATUS_COLOR[st] ?? TEXT,
    })
    ly -= 0.11
  }
  // the other records fly to the lifelines (their dust), in proportion to each line's length
  let lenSum = 0
  for (const l of life) lenSum += Math.abs((l[3] ?? 0) - (l[0] ?? 0))
  let rest = 0
  for (let i = 0; i < c.n; i++) if (c.layer[i] === LAYER.record && (out.target[i * 4 + 3] ?? 0) <= 0) rest++
  life.forEach((l, k) => {
    const share = lenSum > 0 ? Math.abs((l[3] ?? 0) - (l[0] ?? 0)) / lenSum : 1 / life.length
    const status = list[k]?.status ?? 'open'
    parkOnLines(out, c, l, 0.6, 0.9, STATUS_COLOR[status] ?? DIM, Math.ceil(share * rest))
  })
  parkOnLines(out, c, life.flat(), 0.6, 0.9)
  bound(out, X0 - 1.0, yOf(0) + pitch)
  bound(out, X1 + 0.85, yAxis - 0.12)
  const open = list.filter((d) => d.status === 'open').length
  const held = list.filter((d) => d.status === 'held')
  const oldest = held.reduce<(typeof list)[number] | null>(
    (a, d) => (a === null || d.first_at < a.first_at ? d : a),
    null,
  )
  let date = ''
  if (oldest !== null) {
    const i = oldest.first_ref === null ? undefined : oid.get(oldest.first_ref)
    const d = i === undefined ? Math.floor(oldest.first_at / DAY) : localDay(c, meta, i)
    date = dayLabel(d)
    out.marks['oldestHeldDay'] = d
    // the answer's subject: the oldest idea that came true
    const a = out.anchors.find((x) => x.key === `dir${oldest.id}`)
    if (a !== undefined) a.hi = true
  }
  out.sentence = { all: N, o: open, h: held.length, date }
  // spec 24 §6: committed hypotheses still waiting for the person's answer, and how many of them are
  // due by the end of this month (a date already past counts as due)
  const waiting = list.filter(
    (d) =>
      typeof d.check_by === 'string' &&
      d.status !== 'held' &&
      d.status !== 'failed' &&
      d.status !== 'dropped',
  )
  if (waiting.length > 0) {
    const t = new Date(Number.isFinite(now) ? now : Date.now())
    const end = new Date(t.getFullYear(), t.getMonth() + 1, 0)
    const last = `${String(end.getFullYear())}-${String(end.getMonth() + 1).padStart(2, '0')}-${String(end.getDate()).padStart(2, '0')}`
    out.sentence['p'] = waiting.length
    out.sentence['d'] = waiting.filter((d) => (d.check_by ?? '') <= last).length
  }
  return out
}

// ---------- dispatch ----------

export function answerB(
  form: AnswerBName,
  c: Columns,
  meta: VizMeta,
  by: GroupBy,
  dims: 2 | 3,
  p: AnswerBParams,
): AnswerOut {
  const depth = dims === 3
  switch (form) {
    case 'columns':
      return columns(c, meta, depth)
    case 'bars':
      return bars(c, meta, by, depth)
    case 'ranks':
      return ranks(c, meta, by, depth)
    case 'quiet':
      return quiet(c, meta, by, p, depth)
    case 'strata':
      return strata(c, meta, p, depth)
    case 'seals':
      return seals(c, p.extra?.seals, depth)
    case 'origins':
      return origins(c, meta, depth)
    default:
      return directions(c, meta, p.extra?.directions, depth, p.now)
  }
}
