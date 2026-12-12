// 6.4 Clock – "What is my rhythm by hour, weekday and season?" (09 §6.4): polar, 00:00 at the top,
// clockwise; rings are groups from the inside out; particles fill their ring at the angle of their
// time (area-true), so their density is the rhythm; each ring carries a radial histogram contour.
// Around: hour of the day (local), weekday or month. In 3D the dial is one ring of real thickness that
// turns as a whole (D-061): rings, contours and the outer circle share one plane. The busiest slot the
// answer names is marked by a radial line and a boxed value; a dense ring is dimmed so it never blooms.
import type { Columns, VizMeta } from '../data/columns'
import type { FormOut } from '../layouts/forms'
import { put4 } from '../layouts/put4'
import {
  dayOf,
  emptyOut,
  groupRecords,
  line,
  MONTH_NAMES,
  monthOf,
  parkOthers,
  r2x,
  r3z,
  records,
  room,
  WEEKDAYS,
  type AnswerInput,
} from './common'
import { categoryColour, isNeutral } from './colour'

export type Around = 'hour' | 'weekday' | 'month'

const R0 = 0.32
const R1 = 1.0
/** half the dial's thickness in 3D */
const DEPTH = 0.22

/** The slot (hour 0–23, weekday 0–6 from Monday, month 0–11) and its fraction for an entry. */
function slotOf(c: Columns, meta: VizMeta, inp: AnswerInput, around: Around, i: number): [number, number] {
  if (around === 'hour') {
    // the local hour comes from the record; the minute from its time (whole-hour zones)
    const minute = (((meta.t0 / 60_000 + (c.t[i] ?? 0) * 1440) % 60) + 60) % 60
    return [c.hour[i] ?? 0, minute / 60]
  }
  if (around === 'weekday') return [Math.max(0, (c.weekday[i] ?? 1) - 1), r2x(i)]
  return [monthOf(dayOf(c, meta, inp, i)) % 12, r2x(i)]
}

export function clock(c: Columns, meta: VizMeta, inp: AnswerInput, around: Around = 'hour'): FormOut {
  const out = emptyOut(c.n)
  const recs = records(c)
  const { list, all } = groupRecords(c, meta, inp.groupBy, recs, inp.largest > 0 ? inp.largest + 1 : 8)
  const S = around === 'hour' ? 24 : around === 'weekday' ? 7 : 12
  const K = Math.max(1, list.length)
  const dr = (R1 - R0) / K
  const threeD = inp.dims === 3
  const ang = (slot: number): number => Math.PI / 2 - (2 * Math.PI * slot) / S
  const counts = list.map(() => new Float64Array(S))
  const sentence = clockAnswer(c, meta, inp, around, all)
  // particles per area of each ring: the densest rings are dimmed towards the median density
  const dens = list.map((g, k) => {
    const r0 = R0 + k * dr
    const r1 = r0 + dr * 0.82
    return g.members.length / (Math.PI * (r1 * r1 - r0 * r0))
  })
  const mid = [...dens].sort((a, b) => a - b)[Math.floor(dens.length / 2)] ?? 1
  // the ring names stand in a key beside the dial, on the side away from the busiest slot (its line
  // and value stay free), inner ring first; never on the rings themselves (critic 5A item 5: eight
  // names in a diagonal stack over the rings)
  const busy = sentence['empty'] === undefined ? Number(sentence['slot']) : 0
  const keyLeft = Math.cos(ang(busy + 0.5)) >= 0
  const keyX = keyLeft ? -(R1 + 0.95) : R1 + 0.32
  const keyStep = Math.min(0.2, 1.7 / K)
  const keyTop = ((K - 1) * keyStep) / 2
  list.forEach((g, k) => {
    const r0 = R0 + k * dr
    const r1 = r0 + dr * 0.82
    const cnt = counts[k]
    const col = categoryColour(meta, inp.groupBy, g.key)
    const alpha = Math.max(0.35, Math.min(1, (1.6 * mid) / Math.max(1e-9, dens[k] ?? 1)))
    g.members.forEach((i, j) => {
      const [s, f] = slotOf(c, meta, inp, around, i)
      if (cnt !== undefined) cnt[s] = (cnt[s] ?? 0) + 1
      const a = ang(s + f)
      const r = Math.sqrt(r0 * r0 + r2x(j * 3 + 1) * (r1 * r1 - r0 * r0))
      put4(
        out.target,
        i * 4,
        Math.cos(a) * r,
        Math.sin(a) * r,
        threeD ? (r3z(i) - 0.5) * 2 * DEPTH : 0,
        alpha,
      )
      out.color[i] = col
      out.group[i] = k
    })
    // radial histogram contour inside the ring's own band: r_k + Δr · count / count_max, closed
    const mx = Math.max(1, ...(cnt ?? []))
    const path: number[] = []
    const steps = S * 6
    for (let q = 0; q <= steps; q++) {
      const pos = q / 6
      const s0 = Math.floor(pos) % S
      const v = (cnt?.[s0] ?? 0) / mx
      const r = r0 + (r1 - r0) * v
      const a = ang(pos)
      path.push(Math.cos(a) * r, Math.sin(a) * r, threeD ? DEPTH : 0)
    }
    out.anchors.push(line(`h${String(k)}`, path, { c: col, w: 1, a: 0.9 }))
    out.anchors.push({
      key: `g${String(g.key)}`,
      g: k,
      label: g.label,
      x: keyX,
      y: keyTop - k * keyStep,
      z: 0,
      count: g.members.length,
      kind: 'legend',
      c: col,
      ...(g.label === sentence['space'] ? { hi: true } : {}),
    })
  })
  out.anchors.push(room('key', keyLeft ? keyX : R1 + 0.32, keyLeft ? -R1 : R1 + 0.95))
  // the dial: an outer circle (front and back face in 3D) and every slot labelled
  for (const zz of threeD ? [DEPTH, -DEPTH] : [0]) {
    const ring: number[] = []
    for (let q = 0; q <= 96; q++) {
      const a = (2 * Math.PI * q) / 96
      ring.push(Math.cos(a) * (R1 + 0.02), Math.sin(a) * (R1 + 0.02), zz)
    }
    out.anchors.push(line(`dial${String(zz)}`, ring, { c: -1, w: 1, a: 0.6 }))
  }
  // the busiest slot the answer names: a radial line through every ring and its boxed value
  if (sentence['empty'] === undefined) {
    const top = Number(sentence['slot'])
    const a = ang(top + 0.5)
    out.anchors.push(
      line(
        'busiest',
        [
          Math.cos(a) * R0 * 0.85,
          Math.sin(a) * R0 * 0.85,
          0,
          Math.cos(a) * (R1 + 0.05),
          Math.sin(a) * (R1 + 0.05),
          0,
        ],
        {
          c: 12,
          w: 1.5,
          a: 0.95,
        },
      ),
    )
    out.anchors.push({
      key: 'busiest',
      label: `${slotName(around, top)} · ${Number(sentence['n']).toLocaleString('en')}`,
      x: Math.cos(a) * (R1 + 0.24),
      y: Math.sin(a) * (R1 + 0.24),
      z: 0,
      count: Number(sentence['n']),
      kind: 'value',
      hi: true,
    })
  }
  const every = 1
  for (let s = 0; s < S; s += every) {
    const a = ang(s)
    const label =
      around === 'hour'
        ? String(s).padStart(2, '0')
        : around === 'weekday'
          ? (WEEKDAYS[s] ?? '').slice(0, 3)
          : (MONTH_NAMES[s] ?? '').slice(0, 3)
    out.anchors.push({
      key: `tick${String(s)}`,
      label,
      x: Math.cos(a) * (R1 + 0.09),
      y: Math.sin(a) * (R1 + 0.09),
      z: 0,
      count: 0,
      kind: 'dial',
    })
  }
  parkOthers(c, out)
  out.sentence = sentence
  return out
}

/** How a slot is written in the boxed value: "21:00", "Tue", "Mar". */
function slotName(around: Around, s: number): string {
  if (around === 'hour') return `${String(s).padStart(2, '0')}:00`
  if (around === 'weekday') return (WEEKDAYS[s] ?? '').slice(0, 3)
  return (MONTH_NAMES[s] ?? '').slice(0, 3)
}

/** "Busiest at {hh}:00, most of all {space} at {hh2}:00." argmax over slots, then over (group, slot);
 *  ties: the earlier slot, then the name. */
export function clockAnswer(
  c: Columns,
  meta: VizMeta,
  inp: AnswerInput,
  around: Around,
  all: { key: number; label: string; members: number[] }[],
): Record<string, number | string> {
  const S = around === 'hour' ? 24 : around === 'weekday' ? 7 : 12
  const tot = new Float64Array(S)
  let best: { g: string; s: number; n: number } | null = null
  for (const g of all) {
    const neutral = isNeutral(meta, inp.groupBy, g.key)
    const cnt = new Float64Array(S)
    for (const i of g.members) {
      const s = slotOf(c, meta, inp, around, i)[0]
      cnt[s] = (cnt[s] ?? 0) + 1
    }
    for (let s = 0; s < S; s++) {
      tot[s] = (tot[s] ?? 0) + (cnt[s] ?? 0)
      const n = cnt[s] ?? 0
      if (neutral) continue
      if (best === null || n > best.n || (n === best.n && (s < best.s || (s === best.s && g.label < best.g))))
        best = { g: g.label, s, n }
    }
  }
  let top = 0
  for (let s = 1; s < S; s++) if ((tot[s] ?? 0) > (tot[top] ?? 0)) top = s
  if (best === null || (tot[top] ?? 0) === 0) return { empty: 1, around }
  return { around, slot: top, n: tot[top] ?? 0, space: best.g, slot2: best.s, n2: best.n }
}
