// 6.5 Calendar – "When was I active?" (09 §6.5): months as columns, days 1–31 as rows; every day a
// small cell packed with particles (at most 64 on a square lattice that fills the cell, the rest are
// represented by them; fewer particles are drawn larger, so every active day reads as a solid square),
// brightness 0.25 → 1 linear in count / p95, colour = the day's majority space (fixed colours, D-061);
// empty days as a 1-px outline.
// More than 18 months wrap into blocks. In 3D every cell rises into a column as high as its count.
import { NONE16, type Columns, type VizMeta } from '../data/columns'
import type { FormOut } from '../layouts/forms'
import { put4 } from '../layouts/put4'
import {
  dateOf,
  dayOf,
  DAY_MS,
  emptyOut,
  groupRecords,
  line,
  monthLabel,
  monthOf,
  parkOthers,
  r3z,
  records,
  room,
  type AnswerInput,
} from './common'
import { spaceColour } from './colour'

const CELL = 0.1
const PITCH = 0.12
/** months stand a little further apart than days, so their names fit under them */
const PX = 0.2
const BLOCK = 18

export function calendar(c: Columns, meta: VizMeta, inp: AnswerInput): FormOut {
  const out = emptyOut(c.n)
  const recs = records(c)
  const byDay = new Map<number, number[]>()
  for (const i of recs) {
    const d = dayOf(c, meta, inp, i)
    const l = byDay.get(d)
    if (l === undefined) byDay.set(d, [i])
    else l.push(i)
  }
  const days = [...byDay.keys()].sort((a, b) => a - b)
  const lo = days[0] ?? 0
  const hi = days[days.length - 1] ?? 0
  const m0 = monthOf(lo)
  const months = monthOf(hi) - m0 + 1
  const blocks = Math.ceil(months / BLOCK)
  const perRow = Math.min(months, BLOCK)
  const blockH = 31 * PITCH + 0.35
  const x0 = (-(perRow - 1) * PX) / 2
  const y0 = (blocks * blockH) / 2 - 0.1
  const cellAt = (m: number, date: number): [number, number] => {
    const k = m - m0
    const b = Math.floor(k / BLOCK)
    return [x0 + (k % BLOCK) * PX, y0 - b * blockH - (date - 1) * PITCH]
  }
  // colour: every space's fixed colour (the same in every view)
  const { list } = groupRecords(c, meta, 'space', recs, 12)
  const colourOf = new Map<number, number>()
  for (const g of list) colourOf.set(g.key, spaceColour(g.key))
  const sorted = days.map((d) => byDay.get(d)?.length ?? 0).sort((a, b) => a - b)
  const p95 = Math.max(1, sorted[Math.min(sorted.length - 1, Math.floor(sorted.length * 0.95))] ?? 1)
  const nMax = Math.max(1, sorted[sorted.length - 1] ?? 1)
  const threeD = inp.dims === 3
  // the spaces the cells are coloured by, with how many days each one leads (for the key)
  const leads = new Map<number, number>()
  for (const [d, members] of byDay) {
    const [cx, cy] = cellAt(monthOf(d), dateOf(d))
    const count = members.length
    const bright = Math.min(1, 0.35 + 0.65 * (count / p95))
    // majority space of the day (ties: the lower key)
    const sp = new Map<number, number>()
    for (const i of members) sp.set(c.space[i] ?? NONE16, (sp.get(c.space[i] ?? NONE16) ?? 0) + 1)
    let maj = NONE16
    let mn = -1
    for (const [k, v] of sp) if (v > mn || (v === mn && k < maj)) [maj, mn] = [k, v]
    const col = maj === NONE16 ? 13 : (colourOf.get(maj) ?? colourOf.get(-1) ?? 13)
    leads.set(maj, (leads.get(maj) ?? 0) + 1)
    // in 3D the cell's column reaches back, as deep as its count
    const h = threeD ? 0.35 * (count / nMax) : 0
    // a side × side lattice that fills the cell; past 64 the entries stand behind the first ones
    const shown = Math.min(64, count)
    const side = Math.max(1, Math.ceil(Math.sqrt(shown)))
    const size = Math.min(3.2, 8 / side)
    members.forEach((i, j) => {
      const slot = j % shown
      const gx = ((slot % side) + 0.5) / side
      const gy = (Math.floor(slot / side) + 0.5) / side
      const z = threeD ? -h * r3z(j) : 0
      put4(
        out.target,
        i * 4,
        cx + (gx - 0.5) * CELL * 0.9,
        cy - (gy - 0.5) * CELL * 0.9,
        z,
        j < 64 || threeD ? bright : 0,
      )
      out.color[i] = col
      out.group[i] = d - lo
      out.size[i] = size
    })
  }
  // empty days of the shown months: a thin outline
  const empty: number[] = []
  for (let k = 0; k < months; k++) {
    const m = m0 + k
    const first = Math.round(Date.UTC(Math.floor(m / 12), m % 12, 1) / DAY_MS)
    for (let d = first; monthOf(d) === m; d++) {
      if (byDay.has(d)) continue
      const [cx, cy] = cellAt(m, dateOf(d))
      const h = CELL / 2
      empty.push(
        cx - h,
        cy - h,
        0,
        cx + h,
        cy - h,
        0,
        cx + h,
        cy + h,
        0,
        cx - h,
        cy + h,
        0,
        cx - h,
        cy - h,
        0,
        NaN,
        NaN,
        NaN,
      )
    }
  }
  if (empty.length > 0) out.anchors.push(line('empty', empty, { c: -1, w: 1, a: 0.5 }))
  // short month names below each block's columns (fixed axis ticks, never culled); the year stands
  // once above the first column and above every January
  for (let k = 0; k < months; k++) {
    const m = m0 + k
    const [cx, ty] = cellAt(m, 1)
    const [, by] = cellAt(m, 31)
    out.anchors.push({
      key: `m${String(m)}`,
      label: monthLabel(m, false),
      x: cx,
      y: by - 0.12,
      z: 0,
      count: 0,
      kind: 'tick',
    })
    if (k === 0 || m % 12 === 0)
      out.anchors.push({
        key: `y${String(m)}`,
        label: String(Math.floor(m / 12)),
        x: cx,
        y: ty + 0.1,
        z: 0,
        count: 0,
        kind: 'axisTop',
      })
  }
  for (const date of [1, 10, 20, 31]) {
    const [cx, cy] = cellAt(m0, date)
    out.anchors.push({
      key: `d${String(date)}`,
      label: String(date),
      x: cx - 0.08,
      y: cy,
      z: 0,
      count: 0,
      kind: 'axis',
    })
  }
  // the key (critic 5A: no colour legend): a cell takes the colour of the space most of its day's
  // entries are in, and the brighter it is the more it holds
  const [kx, ky] = cellAt(m0 + perRow - 1, 1)
  const keyX = kx + 0.22
  const keys = [...leads.entries()].sort((a, b) => b[1] - a[1] || a[0] - b[0]).slice(0, 9)
  keys.forEach(([k], j) => {
    out.anchors.push({
      key: `key${String(k)}`,
      label: k === NONE16 ? 'Not in a space' : (meta.spaces[k]?.name ?? 'Space'),
      x: keyX,
      y: ky - j * 0.16,
      z: 0,
      count: 0,
      kind: 'key',
      c: k === NONE16 ? 13 : (colourOf.get(k) ?? spaceColour(k)),
    })
  })
  out.anchors.push({
    key: 'key-bright',
    label: 'Colour: the space most of the day is in. Brighter: more entries.',
    x: keyX,
    y: ky - keys.length * 0.16 - 0.04,
    z: 0,
    count: 0,
    kind: 'axisR',
  })
  out.anchors.push(room('key', keyX, keyX + 1.3, ky))
  parkOthers(c, out)
  out.sentence = calendarAnswer(c, meta, inp, recs)
  return out
}

/** "Written on {d} days, the longest run {k} days in a row, to {date}." Days with at least one entry
 *  the person wrote (author human); the longest run of consecutive days, ties: the most recent. */
export function calendarAnswer(
  c: Columns,
  meta: VizMeta,
  inp: AnswerInput,
  recs: number[],
): Record<string, number | string> {
  const set = new Set<number>()
  for (const i of recs) if ((c.author[i] ?? 0) === 0) set.add(dayOf(c, meta, inp, i))
  const days = [...set].sort((a, b) => a - b)
  if (days.length === 0) return { d: 0 }
  let best = 1
  let end = days[0] ?? 0
  let run = 1
  for (let j = 1; j < days.length; j++) {
    run = (days[j] ?? 0) - (days[j - 1] ?? 0) === 1 ? run + 1 : 1
    if (run >= best) {
      best = run
      end = days[j] ?? 0
    }
  }
  return { d: days.length, k: best, end, first: days[0] ?? 0 }
}
