// 6.7 Lifelines – "How long did projects live?" (09 §6.7): one row per project (ordered by start),
// a line from first to last activity, broken where nothing happened for more than 30 days, a band
// of particles as thick as the week's activity, and a vertical line for today. In 3D the band
// becomes a tube.
import { NONE16, type Columns, type VizMeta } from '../data/columns'
import { categoryColour } from './colour'
import type { FormOut } from '../layouts/forms'
import { put4 } from '../layouts/put4'
import { hash01 } from '../layouts/anatomy'
import {
  cmpName,
  DAY_MS,
  emptyOut,
  line,
  monthTickAnchors,
  msOf,
  parkOthers,
  r2y,
  r3z,
  records,
  room,
  type AnswerInput,
} from './common'

const W = 3.0
const GAP = 30
export const ACTIVE_DAYS = 14

interface Life {
  key: number
  label: string
  members: number[]
  first: number
  last: number
}

export function lives(c: Columns, meta: VizMeta, recs: number[]): Life[] {
  const m = new Map<number, number[]>()
  for (const i of recs) {
    const p = c.project[i] ?? NONE16
    if (p === NONE16) continue
    const l = m.get(p)
    if (l === undefined) m.set(p, [i])
    else l.push(i)
  }
  return [...m.entries()]
    .map(([key, members]) => {
      let first = Infinity
      let last = -Infinity
      for (const i of members) {
        const t = msOf(c, meta, i)
        first = Math.min(first, t)
        last = Math.max(last, t)
      }
      return { key, label: meta.projects[key]?.name ?? 'Project', members, first, last }
    })
    .sort((a, b) => a.first - b.first || cmpName(a.label, b.label))
}

export function lifelines(c: Columns, meta: VizMeta, inp: AnswerInput): FormOut {
  const out = emptyOut(c.n)
  const recs = records(c)
  const list = lives(c, meta, recs)
  let lo = Infinity
  let hi = -Infinity
  for (const l of list) {
    lo = Math.min(lo, l.first)
    hi = Math.max(hi, l.last)
  }
  if (!Number.isFinite(lo)) [lo, hi] = [inp.now - DAY_MS, inp.now]
  hi = Math.max(hi, Math.min(inp.now, hi + 60 * DAY_MS))
  const xOf = (t: number): number => -W / 2 + ((t - lo) / Math.max(DAY_MS, hi - lo)) * W
  const rows = Math.max(1, list.length)
  const rowH = Math.min(0.13, 2.2 / rows)
  const top = (rows * rowH) / 2
  const threeD = inp.dims === 3
  const sentence = lifelinesAnswer(list, inp.now)
  // the labels stand in one gutter left of the chart (a straight edge to scan), tied to their line's
  // start by a leader (D-061)
  const gutter = -W / 2 - 0.05
  list.forEach((l, r) => {
    const y = top - (r + 0.5) * rowH
    const col = categoryColour(meta, 'project', l.key)
    const active = l.last >= inp.now - ACTIVE_DAYS * DAY_MS
    // weekly activity of the project → band thickness
    const week = new Map<number, number>()
    let wMax = 1
    for (const i of l.members) {
      const w = Math.floor(msOf(c, meta, i) / (7 * DAY_MS))
      const n = (week.get(w) ?? 0) + 1
      week.set(w, n)
      wMax = Math.max(wMax, n)
    }
    const times = l.members.map((i) => msOf(c, meta, i)).sort((a, b) => a - b)
    l.members.forEach((i, j) => {
      const t = msOf(c, meta, i)
      const th = (rowH * 0.42 * (week.get(Math.floor(t / (7 * DAY_MS))) ?? 1)) / wMax
      const v = r2y(j) * 2 - 1
      const yy = y + v * Math.max(0.006, th)
      const zz = threeD ? (r3z(i) * 2 - 1) * Math.max(0.006, th) : 0
      // spread within the day (dates of one day would be one streak)
      put4(out.target, i * 4, xOf(t + (hash01(i * 13 + 5) - 0.5) * DAY_MS), yy, zz, 1)
      out.color[i] = col
      out.group[i] = r
    })
    // the line, solid where active, dashed over pauses longer than 30 days
    const solid: number[] = []
    const dashed: number[] = []
    let a = times[0] ?? l.first
    for (let j = 1; j < times.length; j++) {
      const p = times[j - 1] ?? 0
      const q = times[j] ?? 0
      if (q - p > GAP * DAY_MS) {
        solid.push(xOf(a), y, 0, xOf(p), y, 0, NaN, NaN, NaN)
        dashed.push(xOf(p), y, 0, xOf(q), y, 0, NaN, NaN, NaN)
        a = q
      }
    }
    const xe = xOf(times[times.length - 1] ?? l.last)
    solid.push(xOf(a), y, 0, xe, y, 0)
    out.anchors.push(line(`l${String(r)}`, solid, { c: -2, w: 1, a: 0.8 }))
    if (dashed.length > 0)
      out.anchors.push(line(`d${String(r)}`, dashed, { c: -2, w: 1, a: 0.6, dash: true }))
    // the end: an active project runs on to today and ends in a bright cap, an ended one in a bar
    if (active) {
      const xt = xOf(inp.now)
      if (xt > xe)
        out.anchors.push(line(`on${String(r)}`, [xe, y, 0, xt, y, 0], { c: col, w: 1, a: 0.9, dash: true }))
      const cx = Math.max(xe, xt)
      out.anchors.push(
        line(`cap${String(r)}`, [cx - 0.025, y + rowH * 0.22, 0, cx, y, 0, cx - 0.025, y - rowH * 0.22, 0], {
          c: 12,
          w: 1.5,
          a: 1,
        }),
      )
    } else
      out.anchors.push(
        line(`end${String(r)}`, [xe, y + rowH * 0.2, 0, xe, y - rowH * 0.2, 0], { c: -2, w: 1, a: 0.8 }),
      )
    out.anchors.push({
      key: `p${String(l.key)}`,
      g: r,
      label: l.label,
      x: Math.min(gutter, xOf(l.first) - 0.04),
      y,
      z: 0,
      count: l.members.length,
      kind: 'row',
      c: col,
      ...(l.label === sentence['p'] ? { hi: true } : {}),
    })
    if (xOf(l.first) - 0.04 > gutter + 0.02)
      out.anchors.push(
        line(`lead${String(r)}`, [gutter + 0.01, y, 0, xOf(l.first) - 0.01, y, 0], {
          c: -1,
          w: 1,
          a: 0.35,
          dash: true,
        }),
      )
  })
  out.anchors.push(room('l', -W / 2 - 0.7, -W / 2))
  // today
  const xt = xOf(inp.now)
  if (xt <= W / 2 + 0.3) {
    out.anchors.push(
      line('today', [xt, top + 0.05, 0, xt, -top - 0.05, 0], { c: -2, w: 1, a: 0.7, dash: true }),
    )
    out.anchors.push({
      key: 'todayLabel',
      label: 'Today',
      x: xt,
      y: top + 0.07,
      z: 0,
      count: 0,
      kind: 'axisTop',
    })
  }
  const d0 = Math.floor(lo / DAY_MS)
  const d1 = Math.floor(hi / DAY_MS)
  out.anchors.push(...monthTickAnchors(d0, d1, (d) => xOf(d * DAY_MS), -top - 0.1))
  parkOthers(c, out)
  out.sentence = sentence
  return out
}

/** "{n} projects. The longest-lived is {p}, {months} months. {m} are still active." Active = an
 *  entry in the last 14 days; months = span / 30.4375 days, rounded; ties: the earlier start. */
export function lifelinesAnswer(list: Life[], now: number): Record<string, number | string> {
  if (list.length === 0) return { n: 0 }
  let best = list[0]
  for (const l of list) if (best === undefined || l.last - l.first > best.last - best.first) best = l
  const active = list.filter((l) => l.last >= now - ACTIVE_DAYS * DAY_MS).length
  const span = best === undefined ? 0 : (best.last - best.first) / DAY_MS
  return {
    n: list.length,
    p: best?.label ?? '',
    months: Math.round(span / 30.4375),
    days: Math.round(span),
    m: active,
  }
}
