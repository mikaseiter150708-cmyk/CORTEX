// 6.3 Chord – "Which areas are connected, and by what?" (09 §6.3): groups by speaker; M_ab counts
// the entries of b that directly follow an entry of a in the same conversation (time order). A
// circle of radius 1, arcs by row sum with 0.02 rad gaps, the group's particles on its arc band
// [0.96 R, 1.03 R], chords as quadratic ribbons through the centre (width ∝ M_ab + M_ba). In 3D the
// circle becomes a ring with thickness and the chords arch out of its plane. A ribbon's ends take
// RIBBON_SHARE of the span its pair holds on each arc, centred in it: with two big groups the ribbon
// then narrows towards the centre and reads as a chord between two arcs, never as a filled disc
// (critic 5A item 5).
import type { Columns, VizMeta } from '../data/columns'
import type { FormOut } from '../layouts/forms'
import { put4 } from '../layouts/put4'
import { argmaxBy, emptyOut, fillArc, line, parkOthers, r3z, records, type AnswerInput } from './common'
import { categoryColour } from './colour'

/** half the ring's thickness in 3D (16 §1.1: the circle becomes a ring with real depth) */
const DEPTH = 0.2

const R = 0.92
const PAD = 0.02
/** share of its arc span a ribbon's end covers */
export const RIBBON_SHARE = 0.5
export const SPEAKER_LABEL = ['You', 'AI', 'Tools', 'Others']
/** how a speaker is named inside a sentence */
export const SPEAKER_WORD = ['you', 'the AI', 'tools', 'others']

/** Transitions between speakers: m[a * 4 + b] = entries of b that directly follow one of a. */
export function transitions(c: Columns, recs: number[]): Float64Array {
  const m = new Float64Array(16)
  const last = new Map<number, number>()
  // the snapshot is in time order (created_at, num): the previous entry of a conversation is the last
  // one seen
  for (const i of recs) {
    const conv = c.conversation[i] ?? 0xffffffff
    if (conv === 0xffffffff) continue
    const sp = Math.min(3, c.speaker[i] ?? 3)
    const prev = last.get(conv)
    if (prev !== undefined) m[prev * 4 + sp] = (m[prev * 4 + sp] ?? 0) + 1
    last.set(conv, sp)
  }
  return m
}

export function chord(c: Columns, meta: VizMeta, inp: AnswerInput): FormOut {
  const out = emptyOut(c.n)
  const recs = records(c)
  const m = transitions(c, recs)
  const sym = (a: number, b: number): number => (m[a * 4 + b] ?? 0) + (m[b * 4 + a] ?? 0)
  const members: number[][] = [[], [], [], []]
  for (const i of recs) members[Math.min(3, c.speaker[i] ?? 3)]?.push(i)
  const groups = [0, 1, 2, 3].filter((g) => (members[g]?.length ?? 0) > 0)
  const rowSum = (a: number): number => groups.reduce((s, b) => s + (b === a ? 0 : sym(a, b)), 0)
  const total = groups.reduce((s, a) => s + rowSum(a), 0)
  // arcs ∝ row sum (a group without bridges keeps a small arc for its entries)
  const weight = groups.map((a) =>
    total > 0 ? Math.max(rowSum(a), total * 0.02) : (members[a]?.length ?? 0),
  )
  const wsum = weight.reduce((s, w) => s + w, 0) || 1
  const free = 2 * Math.PI - PAD * groups.length
  const threeD = inp.dims === 3
  const arcs = new Map<number, [number, number]>()
  const colourOf = (a: number): number => categoryColour(meta, 'speaker', a)
  // the answer's pair (the strongest bridge) is the picture's subject
  const sentence = chordAnswer(m, groups)
  const subject = new Set<number>()
  if (groups.length >= 2)
    for (const a of groups)
      if (SPEAKER_WORD[a] === sentence['a'] || SPEAKER_WORD[a] === sentence['b']) subject.add(a)
  let theta = Math.PI / 2
  groups.forEach((a, k) => {
    const d = (free * (weight[k] ?? 0)) / wsum
    // clockwise from 12 o'clock
    arcs.set(a, [theta - d, theta])
    const list = members[a] ?? []
    list.forEach((i, j) => {
      const [r, ang] = fillArc(0.96 * R, 1.03 * R, theta - d, theta, j)
      const z = threeD ? (r3z(i) - 0.5) * 2 * DEPTH : 0
      put4(out.target, i * 4, Math.cos(ang) * r, Math.sin(ang) * r, z, 1)
      out.color[i] = colourOf(a)
      out.group[i] = a
    })
    const mid = theta - d / 2
    out.anchors.push({
      key: `g${String(a)}`,
      g: a,
      label: SPEAKER_LABEL[a] ?? 'Others',
      x: Math.cos(mid) * (R * 1.12),
      y: Math.sin(mid) * (R * 1.12),
      z: 0,
      count: list.length,
      kind: 'group',
      c: colourOf(a),
      ...(subject.has(a) ? { hi: true } : {}),
    })
    // the arc band's outline, front and back face in 3D: the ring has thickness when turned
    for (const zz of threeD ? [DEPTH, -DEPTH] : [0]) {
      const path: number[] = []
      for (let s = 0; s <= 32; s++) {
        const t = theta - d + (d * s) / 32
        path.push(Math.cos(t) * R * 1.045, Math.sin(t) * R * 1.045, zz)
      }
      out.anchors.push(line(`arc${String(a)}:${String(zz)}`, path, { c: -2, w: 1.5, a: 0.8 }))
    }
    theta -= d + PAD
  })
  // chords: each group's arc is shared out among its partners in arc order
  if (total > 0) {
    const cursor = new Map<number, number>()
    for (const a of groups) cursor.set(a, arcs.get(a)?.[1] ?? 0)
    const take = (a: number, w: number): [number, number] => {
      const [a0, a1] = arcs.get(a) ?? [0, 0]
      const span = ((a1 - a0) * w) / Math.max(1e-9, weight[groups.indexOf(a)] ?? 1)
      const hi = cursor.get(a) ?? a1
      cursor.set(a, hi - span)
      const inset = (span * (1 - RIBBON_SHARE)) / 2
      return [hi - span + inset, hi - inset]
    }
    for (let x = 0; x < groups.length; x++)
      for (let y = x + 1; y < groups.length; y++) {
        const a = groups[x] ?? 0
        const b = groups[y] ?? 0
        const w = sym(a, b)
        if (w <= 0) continue
        const [p0, p1] = take(a, w)
        const [q0, q1] = take(b, w)
        // a ribbon in the colour of its first group, its width the arc span the pair holds on each
        // side; the answer's bridge stronger than the rest
        const hot = subject.has(a) && subject.has(b)
        // the person's own colour is white: a bridge to the person takes the other side's colour
        const col = a === 0 ? colourOf(b) : colourOf(a)
        out.anchors.push(
          line(`c${String(a)}-${String(b)}`, ribbonPath(p0, p1, q0, q1, threeD, 0), {
            c: col,
            w: hot ? 1.5 : 1,
            a: hot ? 0.9 : 0.5,
            fill: hot ? 0.18 : 0.1,
          }),
        )
        // in 3D the ribbon is a band with thickness: its second face
        if (threeD)
          out.anchors.push(
            line(`c${String(a)}-${String(b)}:back`, ribbonPath(p0, p1, q0, q1, threeD, -0.05), {
              c: col,
              w: 1,
              a: hot ? 0.5 : 0.3,
            }),
          )
      }
  }
  parkOthers(c, out)
  out.sentence = sentence
  return out
}

/** Quadratic Bézier ribbon from arc [p0, p1] to arc [q0, q1] through the centre. */
function ribbonPath(p0: number, p1: number, q0: number, q1: number, threeD: boolean, dz: number): number[] {
  const r = 0.955 * R
  const pt = (a: number): [number, number] => [Math.cos(a) * r, Math.sin(a) * r]
  const path: number[] = []
  const quad = (from: [number, number], to: [number, number]): void => {
    for (let s = 0; s <= 20; s++) {
      const u = s / 20
      const x = (1 - u) * (1 - u) * from[0] + u * u * to[0]
      const y = (1 - u) * (1 - u) * from[1] + u * u * to[1]
      path.push(x, y, threeD ? 0.35 * 4 * u * (1 - u) + dz : 0)
    }
  }
  const arc = (a0: number, a1: number): void => {
    // smooth along the circle: a step every ~2°
    const steps = Math.max(2, Math.ceil(Math.abs(a1 - a0) / 0.035))
    for (let s = 1; s < steps; s++) {
      const p = pt(a0 + ((a1 - a0) * s) / steps)
      path.push(p[0], p[1], dz)
    }
  }
  quad(pt(p1), pt(q0))
  arc(q0, q1)
  quad(pt(q1), pt(p0))
  arc(p0, p1)
  const s = pt(p1)
  path.push(s[0], s[1], dz)
  return path
}

/** "The strongest bridge is between {a} and {b}, {n} entries." argmax of M_ab + M_ba over a ≠ b. */
export function chordAnswer(m: Float64Array, groups: number[]): Record<string, number | string> {
  if (groups.length < 2) return { one: SPEAKER_WORD[groups[0] ?? 0] ?? '', groups: groups.length }
  const pairs: [number, number, number][] = []
  for (let x = 0; x < groups.length; x++)
    for (let y = x + 1; y < groups.length; y++) {
      const a = groups[x] ?? 0
      const b = groups[y] ?? 0
      pairs.push([a, b, (m[a * 4 + b] ?? 0) + (m[b * 4 + a] ?? 0)])
    }
  const best = argmaxBy(
    pairs,
    (p) => p[2],
    (p) => `${SPEAKER_WORD[p[0]] ?? ''} ${SPEAKER_WORD[p[1]] ?? ''}`,
  )
  return {
    a: SPEAKER_WORD[best?.[0] ?? 0] ?? '',
    b: SPEAKER_WORD[best?.[1] ?? 0] ?? '',
    n: best?.[2] ?? 0,
    groups: groups.length,
  }
}
