// 6.6 Returns – "What do I keep coming back to?" (09 §6.6): one row per topic (the 24 with the most
// returns), x = time. A return is a mention after a pause of 14 days or more; each return is an arc
// from the last mention before the pause to the return, its height ∝ log(1 + gap). Particles stand
// at the mention days as small dots on the row's baseline (the arcs are the message, D-061); only
// topics that came back at least once get a row. Topics are entities with five mentions or more (from
// the service); without them the projects stand in (no clusters exist without embeddings yet).
import { NONE16, type Columns, type VizMeta } from '../data/columns'
import type { FormOut } from '../layouts/forms'
import { put4 } from '../layouts/put4'
import {
  cmpName,
  dayOf,
  dayRange,
  emptyOut,
  line,
  monthTickAnchors,
  parkOthers,
  records,
  room,
  weekOf,
  type AnswerInput,
} from './common'
import { slot } from './colour'

export const GAP_DAYS = 14
const MIN_MENTIONS = 5
const TOP = 24
const W = 3.0

export interface Topic {
  label: string
  members: number[]
  days: number[]
  returns: number
  longest: number
  /** [from, to] of every return */
  arcs: [number, number][]
}

/** Returns of a topic over its distinct, sorted mention days. */
export function countReturns(days: number[]): { k: number; longest: number; arcs: [number, number][] } {
  let k = 0
  let longest = 0
  const arcs: [number, number][] = []
  for (let j = 1; j < days.length; j++) {
    const gap = (days[j] ?? 0) - (days[j - 1] ?? 0)
    if (gap >= GAP_DAYS) {
      k++
      longest = Math.max(longest, gap)
      arcs.push([days[j - 1] ?? 0, days[j] ?? 0])
    }
  }
  return { k, longest, arcs }
}

/** The topics: the service's entities, else projects with at least five entries. */
export function topics(
  c: Columns,
  meta: VizMeta,
  inp: AnswerInput,
  recs: number[],
): { list: Topic[]; source: string } {
  let raw: { label: string; members: number[] }[]
  let source = 'entities'
  if (inp.returns !== null && inp.returns.topics.length > 0)
    raw = inp.returns.topics.map((t) => ({ label: t.name, members: t.members }))
  else {
    source = 'projects'
    const m = new Map<number, number[]>()
    for (const i of recs) {
      const p = c.project[i] ?? NONE16
      if (p === NONE16) continue
      const l = m.get(p)
      if (l === undefined) m.set(p, [i])
      else l.push(i)
    }
    raw = [...m.entries()]
      .filter(([, l]) => l.length >= MIN_MENTIONS)
      .map(([p, l]) => ({ label: meta.projects[p]?.name ?? 'Project', members: l }))
  }
  const list = raw.map((t) => {
    const days = [...new Set(t.members.map((i) => dayOf(c, meta, inp, i)))].sort((a, b) => a - b)
    const r = countReturns(days)
    return { label: t.label, members: t.members, days, returns: r.k, longest: r.longest, arcs: r.arcs }
  })
  list.sort(
    (a, b) => b.returns - a.returns || b.members.length - a.members.length || cmpName(a.label, b.label),
  )
  return { list: list.slice(0, TOP), source }
}

export function returns(c: Columns, meta: VizMeta, inp: AnswerInput): FormOut {
  const out = emptyOut(c.n)
  const recs = records(c)
  const found = topics(c, meta, inp, recs)
  const source = found.source
  // rows only for what came back; without any return, the most mentioned topics stand alone
  const back = found.list.filter((t) => t.returns > 0)
  const list = back.length > 0 ? back : found.list.slice(0, 6)
  const [lo, hi] = dayRange(c, meta, inp, recs)
  const xOf = (d: number): number => -W / 2 + ((d - lo) / Math.max(1, hi - lo)) * W
  const rows = Math.max(1, list.length)
  // the rows share the free canvas (D-061: about 1.9 high beside a 3.0 wide time axis)
  const rowH = Math.min(0.42, 1.9 / rows)
  const top = (rows * rowH) / 2
  const threeD = inp.dims === 3
  const placed = new Uint8Array(c.n)
  list.forEach((t, r) => {
    const y = top - (r + 0.5) * rowH
    const stack = new Map<number, number>()
    const col = slot(r)
    for (const i of t.members) {
      if (i < 0 || i >= c.n || placed[i] === 1) continue
      placed[i] = 1
      const d = dayOf(c, meta, inp, i)
      const w = weekOf(d)
      const s = stack.get(w) ?? 0
      stack.set(w, s + 1)
      // a mention is a small dot on the baseline at half strength; in 3D a week's mentions rise out of
      // the plane as a small tower under its arcs
      const x = xOf(d) + ((s * 0.37) % 1) * 0.004
      if (threeD) put4(out.target, i * 4, x, y - rowH * 0.3, 0.004 + (s % 12) * rowH * 0.07, 0.5)
      else put4(out.target, i * 4, x, y - rowH * 0.3 + ((s % 3) - 1) * rowH * 0.03, 0, 0.5)
      out.color[i] = col
      out.group[i] = r
      out.size[i] = 0.8
    }
    // the baseline of the row and an arc per return
    out.anchors.push(
      line(
        `b${String(r)}`,
        [xOf(t.days[0] ?? lo), y - rowH * 0.3, 0, xOf(t.days[t.days.length - 1] ?? lo), y - rowH * 0.3, 0],
        {
          c: -1,
          w: 1,
          a: 0.35,
        },
      ),
    )
    const path: number[] = []
    for (const [a, b] of t.arcs) {
      const h = Math.min(rowH * 1.8, rowH * 0.28 * Math.log(1 + (b - a)))
      for (let s = 0; s <= 16; s++) {
        const u = s / 16
        const lift = h * 4 * u * (1 - u)
        const x = xOf(a) + (xOf(b) - xOf(a)) * u
        path.push(x, y - rowH * 0.25 + lift, 0)
      }
      path.push(NaN, NaN, NaN)
    }
    if (path.length > 0) out.anchors.push(line(`a${String(r)}`, path, { c: col, w: r === 0 ? 2 : 1.5, a: 1 }))
    out.anchors.push({
      key: `t${String(r)}`,
      g: r,
      label: t.label,
      x: -W / 2 - 0.08,
      y: y - rowH * 0.15,
      z: 0,
      count: t.returns,
      kind: 'row',
      c: col,
      ...(r === 0 && t.returns > 0 ? { hi: true } : {}),
    })
  })
  if (back.length > 0 && back.length < found.list.length)
    out.anchors.push({
      key: 'nothingElse',
      label: 'Nothing else came back',
      x: -W / 2 - 0.08,
      y: top - rows * rowH - rowH * 0.2,
      z: 0,
      count: 0,
      kind: 'axis',
    })
  // entries that mention none of the rows' topics are parked
  for (const i of recs) if (placed[i] === 0) put4(out.target, i * 4, 0, 0, 0, 0)
  out.anchors.push(room('l', -W / 2 - 0.9, -W / 2))
  out.anchors.push(...monthTickAnchors(lo, hi, xOf, top - rows * rowH - 0.1))
  parkOthers(c, out)
  const best = list[0]
  const second = list[1]
  out.sentence =
    best === undefined || best.returns === 0
      ? { k: 0, source }
      : {
          topic: best.label,
          k: best.returns,
          gap: best.longest,
          source,
          // a tie for the most returns is named (the picture shows two equal rows)
          ...(second !== undefined && second.returns === best.returns ? { tie: second.label } : {}),
        }
  return out
}
