// 6.9 Waves – "Are there phases?" (09 §6.9): a ridgeline per kind over time (rows 34 px apart,
// Gaussian σ = 2 bins), particles under the crest. One scale for all rows (square-root compressed, so a
// small kind still shows its shape but can never look more dramatic than a big one — D-061); kinds with
// under 1 % of the entries are faded; the row the answer judges is highlighted. The answer looks
// for phases: the autocorrelation of each kind's daily count (mean removed) over lags of 5–120 days;
// a phase when its highest value is at least 0.3. In 3D the rows step back in depth.
import type { Columns, VizMeta } from '../data/columns'
import type { FormOut } from '../layouts/forms'
import { put4 } from '../layouts/put4'
import {
  bins,
  cmpName,
  dayOf,
  dayRange,
  emptyOut,
  line,
  monthOf,
  monthTickAnchors,
  parkOthers,
  r2x,
  r2y,
  records,
  room,
  smooth,
  type AnswerInput,
} from './common'
import { categoryColour } from './colour'

const W = 3.2
const ROW = 0.19
const AMP = ROW * 2.2

const kindName = (meta: VizMeta, k: number): string => {
  const n = meta.kinds[k] ?? 'none'
  return n === 'none' ? 'Unsorted' : n.charAt(0).toUpperCase() + n.slice(1)
}

export function waves(c: Columns, meta: VizMeta, inp: AnswerInput): FormOut {
  const out = emptyOut(c.n)
  const recs = records(c)
  const byKind = new Map<number, number[]>()
  for (const i of recs) {
    const k = c.kind[i] ?? 0
    const l = byKind.get(k)
    if (l === undefined) byKind.set(k, [i])
    else l.push(i)
  }
  const kinds = [...byKind.entries()].sort((a, b) => b[1].length - a[1].length || a[0] - b[0])
  const [lo, hi] = dayRange(c, meta, inp, recs)
  const b = bins(lo, hi)
  const B = b.count
  const xOf = (x: number): number => -W / 2 + (B <= 1 ? 0.5 : x / (B - 1)) * W
  const rows = Math.max(1, kinds.length)
  const top = ((rows - 1) * ROW) / 2 + AMP / 2
  const threeD = inp.dims === 3
  const sentence = wavesAnswer(
    kinds.map(([k, members]) => ({
      name: meta.kinds[k] ?? 'none',
      days: members.map((i) => dayOf(c, meta, inp, i)),
    })),
    lo,
    hi,
  )
  // one scale for every row: the highest smoothed bin of any kind, square-root compressed
  const series = kinds.map(([, members]) => {
    const raw = new Float64Array(B)
    const binOf = new Int32Array(members.length)
    members.forEach((i, j) => {
      const x = b.of(dayOf(c, meta, inp, i))
      binOf[j] = x
      raw[x] = (raw[x] ?? 0) + 1
    })
    return { sm: smooth(raw, 2), binOf }
  })
  const top0 = Math.max(1e-9, ...series.map((x) => Math.max(...x.sm)))
  kinds.forEach(([k, members], r) => {
    const { sm, binOf } = series[r] ?? { sm: new Float64Array(B), binOf: new Int32Array(0) }
    const mx = Math.sqrt(top0)
    const small = members.length < recs.length * 0.01
    const col = categoryColour(meta, 'kind', k)
    const judged = (meta.kinds[k] ?? 'none') === sentence['kind']
    const base = top - AMP - r * ROW
    // in 3D the upper rows stand further back, like a ridgeline seen from the front
    const z = threeD ? -(rows - 1 - r) * 0.22 : 0
    const crest = (px: number): number => {
      const x0 = Math.max(0, Math.min(B - 1, Math.floor(px)))
      const f = px - x0
      const v = (sm[x0] ?? 0) * (1 - f) + (sm[Math.min(B - 1, x0 + 1)] ?? 0) * f
      return (Math.sqrt(Math.max(0, v)) / mx) * AMP
    }
    members.forEach((i, j) => {
      const px = Math.max(0, Math.min(B - 1, (binOf[j] ?? 0) + r2x(j) - 0.5))
      // denser towards the crest: y = base + crest · √u
      const h = crest(px)
      put4(out.target, i * 4, xOf(px), base + h * Math.sqrt(r2y(j)), z, small ? 0.35 : 1)
      out.color[i] = col
      out.group[i] = r
    })
    // the ridge: its crest as a line, its fill bounded by the crest and the row's own baseline
    const ridge: number[] = []
    for (let x = 0; x < B; x++) ridge.push(xOf(x), base + crest(x), z)
    // the fill (no outline: no boxes around a row), then the crest alone as the line
    out.anchors.push(
      line(`wf${String(r)}`, [xOf(0), base, z, ...ridge, xOf(B - 1), base, z], {
        c: col,
        a: 0,
        fill: small ? 0.02 : 0.06,
      }),
    )
    out.anchors.push(line(`w${String(r)}`, ridge, { c: col, w: judged ? 1.5 : 1, a: small ? 0.35 : 0.9 }))
    out.anchors.push({
      key: `k${String(k)}`,
      g: r,
      label: kindName(meta, k),
      x: -W / 2 - 0.04,
      y: base,
      z,
      count: members.length,
      kind: 'row',
      c: col,
      ...(judged ? { hi: true } : {}),
    })
  })
  out.anchors.push(room('l', -W / 2 - 0.75, -W / 2))
  out.anchors.push(...monthTickAnchors(lo, hi, (d) => xOf(b.of(d)), top - AMP - (rows - 1) * ROW - 0.1))
  parkOthers(c, out)
  out.sentence = sentence
  return out
}

/** Autocorrelation peak of a daily series over lags 5–120 (mean removed): [value, lag]. */
export function acfPeak(series: Float64Array): [number, number] {
  const n = series.length
  let mean = 0
  for (const v of series) mean += v
  mean /= Math.max(1, n)
  let den = 0
  for (const v of series) den += (v - mean) * (v - mean)
  if (den <= 0) return [0, 0]
  let best = -Infinity
  let lag = 0
  for (let L = 5; L <= Math.min(120, n - 1); L++) {
    let s = 0
    for (let t = 0; t + L < n; t++) s += ((series[t] ?? 0) - mean) * ((series[t + L] ?? 0) - mean)
    const v = s / den
    if (v > best) {
      best = v
      lag = L
    }
  }
  return Number.isFinite(best) ? [best, lag] : [0, 0]
}

/** "Yes: {kind} comes in phases about every {period} days, strongest in {month}." / "No clear phases;
 *  {kind} is steady." / under 30 days "Not enough time yet …". The kind with the highest peak is
 *  reported; month = the month of the highest point of its smoothed (σ = 2 days) daily count. */
export function wavesAnswer(
  kinds: { name: string; days: number[] }[],
  lo: number,
  hi: number,
): Record<string, number | string> {
  const span = hi - lo + 1
  if (kinds.length === 0 || span < 30) return { short: 1, span }
  let best: { name: string; peak: number; lag: number; month: number; n: number } | null = null
  let largest: { name: string; n: number } | null = null
  for (const k of kinds) {
    const s = new Float64Array(span)
    for (const d of k.days) s[d - lo] = (s[d - lo] ?? 0) + 1
    const [peak, lag] = acfPeak(s)
    const sm = smooth(s, 2)
    let at = 0
    for (let t = 1; t < span; t++) if ((sm[t] ?? 0) > (sm[at] ?? 0)) at = t
    const cand = { name: k.name, peak, lag, month: monthOf(lo + at) % 12, n: k.days.length }
    if (
      best === null ||
      peak > best.peak + 1e-12 ||
      (Math.abs(peak - best.peak) <= 1e-12 && cmpName(k.name, best.name) < 0)
    )
      best = cand
    if (
      largest === null ||
      k.days.length > largest.n ||
      (k.days.length === largest.n && cmpName(k.name, largest.name) < 0)
    )
      largest = { name: k.name, n: k.days.length }
  }
  if (best === null) return { short: 1, span }
  if (best.peak >= 0.3)
    return { phases: 1, kind: best.name, period: best.lag, month: best.month, peak: best.peak }
  return { phases: 0, kind: largest?.name ?? best.name, peak: best.peak }
}
