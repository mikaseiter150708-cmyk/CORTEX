// 6.8 Balance – "User vs. AI – who talks how much?" (09 §6.8): diverging bars around a middle axis,
// one row per group (largest first): left the person's words, right the assistant's and the tools'
// (tools a lighter tint of the AI colour, never the person's white); "others" stand left beside the
// person in grey. The bar lengths are WORDS (token counts), the unit the sentence speaks in (D-061);
// every entry is one particle inside its side's bar. In 3D the bars are boxes. A row's label counts
// its words, the unit of the bars; a key names the three colours. The rows fill the free canvas
// (D-061) with clear air between them, and a dense bar is dimmed so the person's white never blooms
// into one blob (critic 5A item 2).
import type { Columns, VizMeta } from '../data/columns'
import type { FormOut } from '../layouts/forms'
import { put4 } from '../layouts/put4'
import {
  argmaxBy,
  emptyOut,
  groupRecords,
  line,
  parkOthers,
  r2x,
  r3z,
  records,
  room,
  type AnswerInput,
} from './common'
import { hash01 } from '../layouts/anatomy'
import { HUMAN, isNeutral, MACHINE, tint, UNSORTED } from './colour'

const HALF = 1.45
/** height of all rows together: with the labels beside them the picture keeps the canvas's shape */
const ROWS_H = 1.9
/** a bar's thickness as a share of its row: the rest is air between the rows */
const BAR_SHARE = 0.5
/** particles per unit of bar area at full brightness; denser bars are dimmed towards it */
const DENSITY_REF = 3000

/** A bar's particle alpha: additive light makes many particles on a short bar add up to white, so a
 *  dense bar is dimmed to the reference density, but not below 22 %: at 6 % the bars of a
 *  50,000-entry record were nearly black (agent S). */
export function barAlpha(particles: number, width: number, thickness: number): number {
  return Math.max(0.22, Math.min(1, (DENSITY_REF * width * thickness) / Math.max(1, particles)))
}

export function balance(c: Columns, meta: VizMeta, inp: AnswerInput): FormOut {
  const out = emptyOut(c.n)
  const recs = records(c)
  const { list, all } = groupRecords(c, meta, inp.groupBy, recs, inp.largest > 0 ? inp.largest + 1 : 16)
  const sides = list.map((g) => {
    const left: number[] = []
    const right: number[] = []
    for (const i of g.members) {
      const sp = c.speaker[i] ?? 3
      if (sp === 1 || sp === 2) right.push(i)
      else left.push(i)
    }
    // the person first (next to the axis), then others; the assistant first, then tools
    left.sort((a, b) => (c.speaker[a] ?? 0) - (c.speaker[b] ?? 0))
    right.sort((a, b) => (c.speaker[a] ?? 0) - (c.speaker[b] ?? 0))
    return { left, right }
  })
  const words = (ids: number[]): number => ids.reduce((a, i) => a + (c.tokens[i] ?? 0), 0)
  const maxSide = Math.max(1, ...sides.map((s) => Math.max(words(s.left), words(s.right))))
  const sentence = balanceAnswer(c, meta, inp, all)
  const rows = Math.max(1, list.length)
  const STEP = Math.min(0.34, ROWS_H / rows)
  const BAR = STEP * BAR_SHARE
  const top = (rows * STEP) / 2
  const threeD = inp.dims === 3
  list.forEach((g, r) => {
    const y = top - (r + 0.5) * STEP
    const s = sides[r]
    if (s === undefined) return
    const place = (ids: number[], dir: number): void => {
      const w = Math.max(ids.length > 0 ? 0.01 : 0, (HALF * words(ids)) / maxSide)
      const alpha = barAlpha(ids.length, w, BAR)
      ids.forEach((i, j) => {
        // filled from the axis outwards in member order, R2-jittered inside the bar
        const u = (j + r2x(j)) / Math.max(1, ids.length)
        const x = dir * Math.min(w, u * w)
        const yy = y + (hash01(i * 3 + 7) - 0.5) * BAR
        const sp = c.speaker[i] ?? 3
        // the person's white is the brightest colour: it gets a little less light than the violets
        const a = sp === 0 ? alpha * 0.75 : alpha
        put4(out.target, i * 4, x, yy, threeD ? (r3z(i) - 0.5) * BAR * 1.6 : 0, a)
        out.color[i] = sp === 0 ? HUMAN : sp === 1 ? MACHINE : sp === 2 ? tint(0) : UNSORTED
        out.group[i] = r
      })
    }
    place(s.left, -1)
    place(s.right, 1)
    out.anchors.push({
      key: `g${String(g.key)}`,
      g: r,
      label: g.label,
      x: (-HALF * words(s.left)) / maxSide - 0.06,
      y,
      z: 0,
      // the bars are words, so the label counts words too (D-061: picture, label and sentence agree)
      count: words(s.left) + words(s.right),
      kind: 'row',
      ...(g.label === sentence['space'] ? { hi: true } : {}),
    })
  })
  out.anchors.push(room('l', -HALF - 0.8, 0))
  out.anchors.push(line('axis', [0, top + 0.06, 0, 0, -top - 0.06, 0], { c: -2, w: 1, a: 0.9 }))
  out.anchors.push(
    { key: 'side-you', label: 'Your words', x: -0.03, y: top + 0.1, z: 0, count: 0, kind: 'axis' },
    { key: 'side-ai', label: 'Words of AI and tools', x: 0.03, y: top + 0.1, z: 0, count: 0, kind: 'axisR' },
  )
  // what the colours are: a key under the picture, one swatch each
  const keys: [string, string, number][] = [
    ['you', 'You', HUMAN],
    ['ai', 'AI', MACHINE],
    ['tools', 'Tools', tint(0)],
    ['others', 'Others', UNSORTED],
  ]
  keys.forEach(([k, label, col], j) => {
    out.anchors.push({
      key: `key-${k}`,
      label,
      x: -HALF + j * 0.3,
      y: -top - 0.14,
      z: 0,
      count: 0,
      kind: 'key',
      c: col,
    })
  })
  parkOthers(c, out)
  out.sentence = sentence
  return out
}

/** "You write {pct}% of all words. The AI talks most in {space}, {ratio}:1." Words are the entries'
 *  token counts: the person's share of all; ratio = max over groups of (assistant + tools) / person,
 *  one decimal, groups where both sides wrote. */
export function balanceAnswer(
  c: Columns,
  meta: VizMeta,
  inp: AnswerInput,
  all: { key: number; label: string; members: number[] }[],
): Record<string, number | string> {
  let you = 0
  let total = 0
  const rows = all.map((g) => {
    let u = 0
    let ai = 0
    for (const i of g.members) {
      const t = c.tokens[i] ?? 0
      const sp = c.speaker[i] ?? 3
      total += t
      if (sp === 0) {
        you += t
        u += t
      } else if (sp === 1 || sp === 2) ai += t
    }
    return { label: g.label, u, ai, neutral: isNeutral(meta, inp.groupBy, g.key) }
  })
  if (total === 0) return { empty: 1 }
  // "Not in a space" is never the answer's hero (D-061)
  const cand = rows.filter((r) => r.u > 0 && r.ai > 0 && !r.neutral)
  const best = argmaxBy(
    cand,
    (r) => r.ai / r.u,
    (r) => r.label,
  )
  const s: Record<string, number | string> = { pct: (100 * you) / total, you, total }
  if (best !== undefined) {
    s['space'] = best.label
    s['ratio'] = Math.round((10 * best.ai) / best.u) / 10
  }
  return s
}
