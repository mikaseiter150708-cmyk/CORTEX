// 6.1 Stream – "What is flowing in right now?" (09 §6.1): entries per time bin × group as a
// streamgraph with a wiggle baseline (Byron & Wattenberg), layers inside-out by onset, smoothed with
// a Gaussian of 1.5 bins. Fewer than three bins: columns instead. In 3D the layers lie one behind
// the other like sheets.
import type { Columns, VizMeta } from '../data/columns'
import type { FormOut } from '../layouts/forms'
import { put4 } from '../layouts/put4'
import {
  argmaxBy,
  bins,
  DAY_MS,
  dayOf,
  dayRange,
  emptyOut,
  groupRecords,
  line,
  monthTickAnchors,
  msOf,
  parkOthers,
  r2x,
  r2y,
  r3z,
  records,
  smooth,
  type AnswerInput,
} from './common'
import { hash01 } from '../layouts/anatomy'
import { categoryColour, isNeutral } from './colour'

const W = 3.2
const H = 1.5

export function stream(c: Columns, meta: VizMeta, inp: AnswerInput): FormOut {
  const out = emptyOut(c.n)
  const recs = records(c)
  const { list, all } = groupRecords(c, meta, inp.groupBy, recs, inp.largest > 0 ? inp.largest + 1 : 12)
  const [lo, hi] = dayRange(c, meta, inp, recs)
  const b = bins(lo, hi)
  const B = b.count
  const raw = list.map(() => new Float64Array(B))
  const binOf = new Int32Array(c.n)
  list.forEach((g, k) => {
    const row = raw[k]
    if (row === undefined) return
    for (const i of g.members) {
      const bi = b.of(dayOf(c, meta, inp, i))
      binOf[i] = bi
      row[bi] = (row[bi] ?? 0) + 1
    }
  })
  const columns = B < 3
  const sm = raw.map((r) => (columns ? r : smooth(r, 1.5)))
  // inside-out by onset: the earliest layer in the middle, later ones alternately outside
  const onset = sm.map((r) => {
    const i = r.findIndex((v) => v > 0.05)
    return i < 0 ? B : i
  })
  const byOnset = list.map((_, k) => k).sort((a, z) => (onset[a] ?? 0) - (onset[z] ?? 0) || a - z)
  const order: number[] = []
  byOnset.forEach((k, j) => {
    if (j % 2 === 0) order.push(k)
    else order.unshift(k)
  })
  // baseline: wiggle g0 = −1/(n+1) Σ (n − i + 1) f_i; columns sit on zero
  const n = order.length
  const base = new Float64Array(B)
  let maxSum = 1e-9
  for (let x = 0; x < B; x++) {
    let s = 0
    let g = 0
    order.forEach((k, i) => {
      const f = sm[k]?.[x] ?? 0
      s += f
      g += (n - i) * f
    })
    base[x] = columns ? -s / 2 : -g / (n + 1)
    maxSum = Math.max(maxSum, s)
  }
  // centre the stream vertically on its extent
  let yMin = Infinity
  let yMax = -Infinity
  for (let x = 0; x < B; x++) {
    let s = 0
    for (const k of order) s += sm[k]?.[x] ?? 0
    yMin = Math.min(yMin, base[x] ?? 0)
    yMax = Math.max(yMax, (base[x] ?? 0) + s)
  }
  const scale = H / Math.max(1e-9, yMax - yMin)
  const mid = (yMin + yMax) / 2
  const xOfBin = (x: number): number => -W / 2 + (B <= 1 ? 0.5 : x / (B - 1)) * W
  const binW = B <= 1 ? W * 0.4 : W / (B - 1)
  // lower edge of each layer per bin
  const lower = list.map(() => new Float64Array(B))
  for (let x = 0; x < B; x++) {
    let acc = base[x] ?? 0
    for (const k of order) {
      const l = lower[k]
      if (l !== undefined) l[x] = (acc - mid) * scale
      acc += sm[k]?.[x] ?? 0
    }
  }
  const threeD = inp.dims === 3
  const depth = (k: number): number => (threeD ? (order.indexOf(k) - (n - 1) / 2) * 0.16 : 0)
  const sentence = streamAnswer(c, meta, inp, all)
  list.forEach((g, k) => {
    const lw = lower[k]
    const th = sm[k]
    if (lw === undefined || th === undefined) return
    const z0 = depth(k)
    const col = categoryColour(meta, inp.groupBy, g.key)
    const seen = new Int32Array(B)
    for (const i of g.members) {
      const x = binOf[i] ?? 0
      const j = seen[x] ?? 0
      seen[x] = j + 1
      // spread over the bin: x between the neighbouring bin centres (a per-entry offset, so the bins
      // do not repeat one pattern side by side as stripes), y between the layer's edges there
      const u = columns ? (r2x(j) - 0.5) * 0.6 : hash01(i * 7 + 3) - 0.5
      const px = Math.min(B - 1, Math.max(0, x + u))
      const x0 = Math.floor(px)
      const f = px - x0
      const lo0 = (lw[x0] ?? 0) * (1 - f) + (lw[Math.min(B - 1, x0 + 1)] ?? 0) * f
      const t0 = (th[x0] ?? 0) * (1 - f) + (th[Math.min(B - 1, x0 + 1)] ?? 0) * f
      const y = lo0 + (0.06 + 0.88 * r2y(j)) * t0 * scale
      const z = threeD ? z0 + (r3z(i) - 0.5) * 0.13 : 0
      put4(out.target, i * 4, columns ? xOfBin(x) + u * binW : xOfBin(px), y, z, 1)
      out.color[i] = col
      out.group[i] = k
    }
    // upper contour of the layer, 1 px in the group colour
    const path: number[] = []
    for (let x = 0; x < B; x++) path.push(xOfBin(x), (lw[x] ?? 0) + (th[x] ?? 0) * scale, z0)
    if (!columns) out.anchors.push(line(`s${String(k)}`, path, { c: col, w: 1, a: 0.7 }))
  })
  // the legend: each name at the right end of its own band (a 3D point on the band, so it turns with
  // it), with the band's swatch and a leader; the answer's group highlighted
  list.forEach((g, k) => {
    const lw = lower[k]
    const th = sm[k]
    const end = B - 1
    out.anchors.push({
      key: `g${String(g.key)}`,
      g: k,
      label: g.label,
      x: xOfBin(end) + 0.02,
      y: (lw?.[end] ?? 0) + ((th?.[end] ?? 0) * scale) / 2,
      z: depth(k),
      count: g.members.length,
      kind: 'legend',
      c: categoryColour(meta, inp.groupBy, g.key),
      ...(g.label === sentence['space'] || g.label === sentence['space2'] ? { hi: true } : {}),
    })
  })
  // room for the legend in the frame (an invisible line)
  out.anchors.push(line('legend-room', [W / 2, H / 2, 0, W / 2 + 0.95, -H / 2, 0], { c: -1, a: 0 }))
  out.anchors.push(...monthTickAnchors(lo, hi, (d) => xOfBin(b.of(d)), -H / 2 - 0.12))
  parkOthers(c, out)
  out.sentence = sentence
  out.sentence['bins'] = B
  return out
}

/** "Most of the last 30 days went to {space}, {pct}%. {space2} is rising fastest, +{rise}%." */
export function streamAnswer(
  c: Columns,
  meta: VizMeta,
  inp: AnswerInput,
  all: { key: number; label: string; members: number[] }[],
): Record<string, number | string> {
  const now = inp.now
  const a = now - 30 * DAY_MS
  const p = now - 60 * DAY_MS
  let last = -Infinity
  const rows = all.map((g) => {
    let cur = 0
    let prev = 0
    for (const i of g.members) {
      const t = msOf(c, meta, i)
      last = Math.max(last, dayOf(c, meta, inp, i))
      if (t >= a && t <= now) cur++
      else if (t >= p && t < a) prev++
    }
    return { label: g.label, cur, prev, neutral: isNeutral(meta, inp.groupBy, g.key) }
  })
  const total = rows.reduce((s, r) => s + r.cur, 0)
  if (total === 0) return { empty: 1, last: Number.isFinite(last) ? last : 0 }
  // "Not in a space" (or "Other") is never the answer's hero (D-061)
  const named = rows.filter((r) => !r.neutral)
  const top = argmaxBy(
    named.length > 0 ? named : rows,
    (r) => r.cur,
    (r) => r.label,
  )
  // rising: growth of the last 30 days over the 30 before, for groups with ≥ 20 entries in both
  const cand = named.filter((r) => r.cur + r.prev >= 20 && r.prev > 0)
  const rise = argmaxBy(
    cand,
    (r) => r.cur / r.prev,
    (r) => r.label,
  )
  const s: Record<string, number | string> = {
    space: top?.label ?? '',
    n: top?.cur ?? 0,
    total,
    pct: Math.round((100 * (top?.cur ?? 0)) / total),
  }
  if (rise !== undefined && rise.cur > rise.prev) {
    s['space2'] = rise.label
    s['rise'] = Math.round(100 * (rise.cur / rise.prev - 1))
  }
  return s
}
