// Layouts of the phase-8 views in the worker (D-065): pure functions of the columns and what the
// service read for the view. Every record particle gets a place or is parked (alpha 0); the threads,
// branches, rays, lines and marks go back as an overlay in world space, so they turn with the view
// (spec 16). Candidates and Hypothesis tree are one real Lab run (labviews/run.rs), the Spectrum's
// points are exactly a session's events (14 test 12), the Scoreboard's lines its snapshots (13 test 16).
import { LAYER, type Columns, type VizMeta } from '../data/columns'
import { hash01 } from '../layouts/anatomy'
import type { FormOut } from '../layouts/forms'
import { put4 } from '../layouts/put4'
import { pct as pctText } from './draw'
import {
  CLS,
  EVENT_TYPES,
  type LabMark,
  type LabName,
  type LabOverlay,
  type LabParams,
  type LabRun,
  type RunThread,
  type Scoreboard,
  type SpectrumSession,
} from './names'

const DAY = 86_400_000
const NONE = 255

export interface LabOut extends FormOut {
  overlay: LabOverlay
}

/** Growing curve and dot lists, frozen into typed arrays at the end. */
class Ink {
  curves: number[] = []
  cls: number[] = []
  at: number[] = []
  color: number[] = []
  dots: number[] = []
  marks: LabMark[] = []
  /** a quadratic Bézier from a over c to b */
  curve(a: Vec, c: Vec, b: Vec, cls: number, at = 0, color = NONE): void {
    this.curves.push(a[0], a[1], a[2], c[0], c[1], c[2], b[0], b[1], b[2])
    this.cls.push(cls)
    this.at.push(at)
    this.color.push(color)
  }
  /** a straight line */
  line(a: Vec, b: Vec, cls: number, at = 0, color = NONE): void {
    this.curve(a, [(a[0] + b[0]) / 2, (a[1] + b[1]) / 2, (a[2] + b[2]) / 2], b, cls, at, color)
  }
  dot(x: number, y: number, z: number, r: number, filled: boolean): void {
    this.dots.push(x, y, z, r, filled ? 1 : 0)
  }
  done(seconds: number, extra: Partial<LabOverlay> = {}): LabOverlay {
    return {
      curves: Float32Array.from(this.curves),
      cls: Uint8Array.from(this.cls),
      at: Float32Array.from(this.at),
      color: Uint8Array.from(this.color),
      dots: Float32Array.from(this.dots),
      marks: this.marks,
      seconds,
      ...extra,
    }
  }
}

type Vec = [number, number, number]

function empty(n: number): LabOut {
  const target = new Float32Array(n * 4)
  const size = new Float32Array(n)
  for (let i = 0; i < n; i++) {
    put4(target, i * 4, 0, 0, 0, 0)
    size[i] = 0.4
  }
  return {
    target,
    color: new Uint8Array(n),
    size,
    group: new Uint32Array(n),
    anchors: [],
    sentence: {},
    overlay: new Ink().done(0),
  }
}

/** Particle index of each wanted record number (`cols.ref` = num for records). */
export function particlesOf(c: Columns, nums: Iterable<number>): Map<number, number> {
  const want = new Set(nums)
  const out = new Map<number, number>()
  if (want.size === 0) return out
  for (let i = 0; i < c.n; i++) {
    if (c.layer[i] !== LAYER.record) continue
    const r = c.ref[i] ?? -1
    if (want.has(r)) out.set(r, i)
  }
  return out
}

/** Frame points: a few non-record particles hold the corners of what the view draws besides its
 *  particles (dials, labels), so the camera frames them too. Nearly transparent, tiny. */
function frame(c: Columns, out: LabOut, pts: [number, number][]): void {
  let k = 0
  for (let i = 0; i < c.n && k < pts.length; i++) {
    if (c.layer[i] === LAYER.record) continue
    const p = pts[k++]
    if (p === undefined) break
    put4(out.target, i * 4, p[0], p[1], 0, 0.002)
    out.size[i] = 0.01
  }
}

const spaceIndex = (meta: VizMeta): Map<string, number> => new Map(meta.spaces.map((s, k) => [s.id, k]))

const shortText = (s: string, n: number): string => (s.length <= n ? s : `${s.slice(0, n - 1).trimEnd()}…`)

// ------------------------------------------------------------------------------------- Candidates

const RX = 1.7
const RY = 1.05

/** Where each thought sits on the ellipse: in the order they were said, each one a golden angle on from
 *  the one before, so the threads between them cross the ellipse in every direction (string art, 13
 *  §2.3) instead of running side by side between neighbours. */
function rim(run: LabRun): Vec[] {
  const order = run.items.map((_, k) => k).sort((a, b) => (run.items[a]?.at ?? 0) - (run.items[b]?.at ?? 0))
  const pos: Vec[] = run.items.map(() => [0, 0, 0])
  order.forEach((k, j) => {
    const th = Math.PI / 2 - 2 * Math.PI * ((j * 0.6180339887) % 1)
    pos[k] = [RX * Math.cos(th), RY * Math.sin(th), (hash01(k * 7 + 3) - 0.5) * 0.4]
  })
  return pos
}

/** When a cut thread leaves (s): after a look at all of them, in random order over 2.2 s (13 §3:
 *  thinning 1.5–3 s). */
export const leaveAt = (k: number): number => 0.8 + hash01(k * 2654435761 + 9) * 2.2

export function candidatesLayout(c: Columns, meta: VizMeta, run: LabRun | null): LabOut {
  const out = empty(c.n)
  const ink = new Ink()
  if (run === null || run.examined === 0) {
    out.sentence = { examined: 0, kept: 0, cut: 0, anchors: run?.anchors.length ?? 0 }
    ink.marks.push({ x: 0, y: 0, z: 0, kind: 'title', text: 'No thoughts to connect yet', align: 'center' })
    frame(c, out, [
      [-RX, -RY],
      [RX, RY],
    ])
    out.overlay = ink.done(0, { counter: { examined: 0, kept: 0, cutPct: 0 } })
    return out
  }
  const pos = rim(run)
  const spaces = spaceIndex(meta)
  const p = particlesOf(
    c,
    run.items.flatMap((it) => (it.num === null ? [] : [it.num])),
  )
  const anchorSet = new Set(run.anchors)
  run.items.forEach((it, k) => {
    if (it.num === null) return
    const i = p.get(it.num)
    const q = pos[k]
    if (i === undefined || q === undefined) return
    put4(out.target, i * 4, q[0], q[1], q[2], 1)
    out.size[i] = anchorSet.has(k) ? 2.4 : 1.8
    const s = it.space === null ? undefined : spaces.get(it.space)
    out.color[i] = s === undefined ? 12 : s % 12
    out.group[i] = anchorSet.has(k) ? 1 : 2
  })
  const hot = new Set(run.shots)
  run.threads.forEach((t, k) => {
    const a = pos[t.a]
    const b = pos[t.c]
    if (a === undefined || b === undefined) return
    // string art: every thread bends towards the middle, lifted a little in depth
    const ctrl: Vec = [(a[0] + b[0]) * 0.18, (a[1] + b[1]) * 0.18, (a[2] + b[2]) * 0.5 + 0.12]
    if (t.stage === 'kept') ink.curve(a, ctrl, b, hot.has(k) ? CLS.hot : CLS.kept, 0)
    else ink.curve(a, ctrl, b, CLS.cut, leaveAt(k))
  })
  // the ellipse itself, a hairline
  for (let j = 0; j < 48; j++) {
    const t0 = (j / 48) * Math.PI * 2
    const t1 = ((j + 1) / 48) * Math.PI * 2
    const tm = (t0 + t1) / 2
    const k = 1 / Math.cos((t1 - t0) / 2)
    ink.curve(
      [RX * Math.cos(t0), RY * Math.sin(t0), 0],
      [RX * k * Math.cos(tm), RY * k * Math.sin(tm), 0],
      [RX * Math.cos(t1), RY * Math.sin(t1), 0],
      CLS.ring,
    )
  }
  // the dials on both sides, and threads from them into the ellipse
  const left: Vec = [-RX - 1.05, 0, 0]
  const right: Vec = [RX + 1.05, 0, 0]
  for (const a of run.anchors.slice(0, 200)) {
    const q = pos[a]
    if (q === undefined) continue
    ink.curve([left[0] + 0.38, left[1], 0], [left[0] + 0.7, q[1] * 0.4, 0.1], q, CLS.feed)
  }
  const ends = new Set<number>()
  for (const t of run.threads) if (t.stage === 'kept') ends.add(t.c)
  for (const e of Array.from(ends).slice(0, 200)) {
    const q = pos[e]
    if (q === undefined) continue
    ink.curve([right[0] - 0.38, right[1], 0], [right[0] - 0.7, q[1] * 0.4, 0.1], q, CLS.feed)
  }
  ink.marks.push({
    x: left[0],
    y: left[1],
    z: 0,
    kind: 'dial',
    text: run.method === 'vectors' ? 'SEARCH · VECTORS' : 'SEARCH · WORDS',
    sub: `items ${String(run.items.length)} · anchors ${String(run.anchors.length)}`,
    value: Math.min(1, run.anchors.length / 200),
    align: 'center',
  })
  ink.marks.push({
    x: right[0],
    y: right[1],
    z: 0,
    kind: 'dial',
    text: 'FILTER · NO AI',
    sub: `kept ${String(run.kept)} · cut ${pctText(run.cut_pct)} %`,
    value: run.examined === 0 ? 0 : run.kept / run.examined,
    align: 'center',
  })
  const best = run.best === null ? undefined : run.threads[run.best]
  if (best?.idea !== null && best !== undefined) {
    const a = pos[best.a]
    const b = pos[best.c]
    if (a !== undefined && b !== undefined)
      ink.marks.push({
        x: (a[0] + b[0]) * 0.18,
        y: (a[1] + b[1]) * 0.18,
        z: 0.12,
        kind: 'box',
        text: shortText(best.idea, 60),
        hot: true,
        align: 'above',
      })
  }
  frame(c, out, [
    [left[0] - 0.5, -RY - 0.2],
    [right[0] + 0.5, RY + 0.2],
  ])
  out.sentence = {
    examined: run.examined,
    kept: run.kept,
    cut: run.cut_pct,
    anchors: run.anchors.length,
    method: run.method,
    idea: best?.idea ?? '',
  }
  out.overlay = ink.done(3.2, { counter: { examined: run.examined, kept: run.kept, cutPct: run.cut_pct } })
  return out
}

// ------------------------------------------------------------------------------------------- Tree

/** How far a path got through the search's filters (the height of its branch). */
const LEVEL: Record<RunThread['stage'], number> = {
  band: 0,
  near: 1,
  graph: 2,
  blocked: 3,
  duplicate: 3,
  kept: 4,
}

/** The thread the tree highlights: the candidate with the highest score (13 test 15). */
export function bestThread(run: LabRun): number | null {
  let best: number | null = null
  let s = -Infinity
  run.threads.forEach((t, k) => {
    if (t.score !== null && t.score > s) {
      s = t.score
      best = k
    }
  })
  return best
}

export function treeLayout(c: Columns, _meta: VizMeta, run: LabRun | null): LabOut {
  const out = empty(c.n)
  const ink = new Ink()
  const root: Vec = [0, -1.5, 0]
  if (run === null || run.examined === 0) {
    out.sentence = { examined: 0, kept: 0 }
    ink.marks.push({
      x: 0,
      y: 0,
      z: 0,
      kind: 'title',
      text: 'No search has anything to try yet',
      align: 'center',
    })
    frame(c, out, [
      [-2, -1.6],
      [2, 1.2],
    ])
    out.overlay = ink.done(0)
    return out
  }
  // the starts: the anchors the search began from (by time), plus one for paths through a shared link
  const byNode = new Map<number | 'via', number[]>()
  run.threads.forEach((t, k) => {
    const key = t.anchor ?? 'via'
    const l = byNode.get(key)
    if (l === undefined) byNode.set(key, [k])
    else l.push(k)
  })
  const starts: (number | 'via')[] = run.anchors
    .map((_, k) => k)
    .filter((k) => byNode.has(k))
    .sort((x, y) => (run.items[run.anchors[x] ?? 0]?.at ?? 0) - (run.items[run.anchors[y] ?? 0]?.at ?? 0))
  if (byNode.has('via')) starts.push('via')
  // limbs: the starts in a few groups by time, between the root and the starts
  const G = Math.max(1, Math.min(9, Math.round(Math.sqrt(starts.length))))
  const W = 4.4
  const limb: Vec[] = Array.from({ length: G }, (_, g) => [
    -W * 0.36 + (W * 0.72 * (g + 0.5)) / G,
    -0.95 + Math.abs(g + 0.5 - G / 2) * 0.05,
    (hash01(g * 19 + 4) - 0.5) * 0.5,
  ])
  const limbOf = new Map<number | 'via', number>()
  const nodePos = new Map<number | 'via', Vec>()
  starts.forEach((n, j) => {
    const g = Math.min(G - 1, Math.floor((j * G) / starts.length))
    limbOf.set(n, g)
    nodePos.set(n, [
      -W / 2 + (W * (j + 0.5)) / starts.length,
      -0.5 + hash01(j * 23 + 9) * 0.12,
      (hash01(j * 13 + 1) - 0.5) * 0.8,
    ])
  })
  // leaves: how far a path came through the filters is its height; the crown widens as it grows
  const leafPos: Vec[] = run.threads.map(() => [0, 0, 0])
  for (const n of starts) {
    const list = (byNode.get(n) ?? [])
      .slice()
      .sort((x, y) => (run.threads[x]?.cos ?? 0) - (run.threads[y]?.cos ?? 0))
    const np = nodePos.get(n) ?? root
    list.forEach((k, j) => {
      const t = run.threads[k]
      if (t === undefined) return
      const lvl = LEVEL[t.stage]
      const u = list.length === 1 ? 0 : j / (list.length - 1) - 0.5
      // a crown: higher in the middle of the tree and in the middle of each start's twigs
      const dome = 0.35 * (1 - Math.min(1, (np[0] / (W / 2)) ** 2)) + 0.3 * (0.25 - u * u)
      const h = -0.25 + lvl * 0.27 + Math.max(0, t.cos) * 0.22 + hash01(k * 31 + 7) * 0.1 + dome
      const spread = (0.35 + lvl * 0.22) * (0.8 + hash01(k * 5 + 2) * 0.4)
      leafPos[k] = [np[0] + u * spread, h, np[2] + (hash01(k * 17 + 5) - 0.5) * (0.3 + lvl * 0.2)]
    })
  }
  const best = bestThread(run)
  const bestNode = best === null ? undefined : (run.threads[best]?.anchor ?? 'via')
  const bestLimb = bestNode === undefined ? -1 : (limbOf.get(bestNode) ?? -1)
  // branches grow from the root up over 800 ms; the best path draws itself after (600 ms, 13 §3)
  limb.forEach((lp, g) => {
    const hot = g === bestLimb
    ink.curve(
      root,
      [lp[0] * 0.2, (root[1] + lp[1]) / 2, lp[2] * 0.3],
      lp,
      hot ? CLS.hot : CLS.branch,
      hot ? 0.85 : 0.02,
    )
  })
  for (const n of starts) {
    const np = nodePos.get(n) ?? root
    const lp = limb[limbOf.get(n) ?? 0] ?? root
    const hot = n === bestNode
    ink.curve(
      lp,
      [lp[0], (lp[1] + np[1]) / 2 + 0.1, (lp[2] + np[2]) / 2],
      np,
      hot ? CLS.hot : CLS.branch,
      hot ? 1.05 : 0.2,
    )
  }
  run.threads.forEach((t, k) => {
    const np = nodePos.get(t.anchor ?? 'via') ?? root
    const lp = leafPos[k] ?? root
    const grow = 0.35 + ((lp[1] + 0.2) / 1.6) * 0.45
    const cls = k === best ? CLS.hot : t.stage === 'kept' ? CLS.kept : CLS.branch
    // up first, then out: a crown, not a fan
    const ctrl: Vec = [np[0] + (lp[0] - np[0]) * 0.15, np[1] + (lp[1] - np[1]) * 0.75, (np[2] + lp[2]) / 2]
    ink.curve(np, ctrl, lp, cls, k === best ? 1.25 : grow)
  })
  // particles: the starts' records at their node, every other end at its highest leaf
  const nums = run.items.flatMap((it) => (it.num === null ? [] : [it.num]))
  const p = particlesOf(c, nums)
  const placed = new Map<number, number>()
  run.threads.forEach((t, k) => {
    const lp = leafPos[k]
    if (lp === undefined || run.items[t.c]?.num == null) return
    const prev = placed.get(t.c)
    if (prev !== undefined && prev === best) return
    if (prev !== undefined && (leafPos[prev]?.[1] ?? 0) >= lp[1] && k !== best) return
    placed.set(t.c, k)
  })
  for (const [item, k] of placed) {
    const num = run.items[item]?.num
    const i = num == null ? undefined : p.get(num)
    const lp = leafPos[k]
    if (i === undefined || lp === undefined) continue
    const t = run.threads[k]
    put4(out.target, i * 4, lp[0], lp[1], lp[2], 1)
    out.size[i] = k === best ? 3 : 1.4
    out.color[i] = k === best || t?.stage === 'kept' ? 12 : 17
    out.group[i] = 2
  }
  run.anchors.forEach((item, j) => {
    const num = run.items[item]?.num
    const i = num == null ? undefined : p.get(num)
    const np = nodePos.get(j)
    if (i === undefined || np === undefined) return
    put4(out.target, i * 4, np[0], np[1], np[2], 1)
    out.size[i] = j === bestNode ? 2.6 : 1.6
    out.color[i] = 12
    out.group[i] = 1
  })
  // boxed labels along the best path (the condition or part-conclusion of each node, shortened); the
  // label stands on the side away from the edge
  const side = (x: number): 'left' | 'right' => (x > 0.6 ? 'left' : 'right')
  ink.marks.push({
    x: root[0],
    y: root[1],
    z: root[2],
    kind: 'box',
    text: 'Which of my thoughts connect?',
    sub: `${String(run.examined)} paths tried`,
    align: 'left',
  })
  if (best !== null) {
    const t = run.threads[best]
    const np = nodePos.get(bestNode ?? 'via')
    const lp = leafPos[best]
    if (t !== undefined && np !== undefined && lp !== undefined) {
      const a = run.items[t.a]
      const cc = run.items[t.c]
      ink.marks.push({
        x: np[0],
        y: np[1],
        z: np[2],
        kind: 'box',
        text: bestNode === 'via' ? 'Through a shared link' : shortText(a?.label ?? '', 44),
        hot: true,
        align: side(np[0]),
      })
      const days = a !== undefined && cc !== undefined ? Math.round(Math.abs(a.at - cc.at) / DAY) : 0
      const mid: Vec = [(np[0] + lp[0]) / 2, (np[1] + lp[1]) / 2, (np[2] + lp[2]) / 2]
      ink.marks.push({
        x: mid[0],
        y: mid[1],
        z: mid[2],
        kind: 'box',
        text: `similar ${t.cos.toFixed(2)} · ${String(days)} days apart`,
        hot: true,
        align: side(mid[0]),
      })
      ink.marks.push({
        x: lp[0],
        y: lp[1],
        z: lp[2],
        kind: 'box',
        text: shortText(t.idea ?? cc?.label ?? '', 52),
        sub: `score ${(t.score ?? 0).toFixed(3)}`,
        hot: true,
        align: Math.abs(lp[0]) > 0.6 ? side(lp[0]) : 'above',
      })
    }
  }
  // one small half dial per shot (the best candidates), the chosen one bright
  const top = best === null ? 0 : (run.threads[best]?.score ?? 0)
  run.shots.forEach((k, j) => {
    const t = run.threads[k]
    if (t === undefined) return
    ink.marks.push({
      x: -((run.shots.length - 1) * 0.42) / 2 + j * 0.42,
      y: -2.0,
      z: 0,
      kind: 'shot',
      text: `#${String((t.rank ?? j) + 1)}`,
      sub: (t.score ?? 0).toFixed(2),
      value: top > 0 ? (t.score ?? 0) / top : 0,
      hot: k === best,
      align: 'center',
    })
  })
  frame(c, out, [
    [-W / 2 - 0.4, -2.2],
    [W / 2 + 0.4, 1.45],
  ])
  out.sentence = {
    examined: run.examined,
    kept: run.kept,
    nodes: starts.length,
    idea: best === null ? '' : (run.threads[best]?.idea ?? ''),
  }
  out.overlay = ink.done(1.6)
  return out
}

// ---------------------------------------------------------------------------------------- Spectrum

/** One event of `events.bin`. */
export interface SpectrumEvent {
  num: number
  session: number
  type: number
  dt: number
}

/** Parse `events.bin` (12 bytes per event). */
export function parseEvents(bin: ArrayBuffer | null): SpectrumEvent[] {
  if (bin === null) return []
  const dv = new DataView(bin)
  const n = Math.floor(bin.byteLength / 12)
  const out: SpectrumEvent[] = new Array<SpectrumEvent>(n)
  for (let k = 0; k < n; k++) {
    const o = k * 12
    out[k] = {
      num: dv.getUint32(o, true),
      session: dv.getUint16(o + 4, true),
      type: dv.getUint8(o + 6),
      dt: dv.getUint32(o + 8, true),
    }
  }
  return out
}

/** Angle of an event kind's wedge centre (radians): the fan opens from 8° to 82°. */
export const wedge = (type: number): number =>
  ((8 + ((type + 0.5) * 74) / EVENT_TYPES.length) * Math.PI) / 180
const WEDGE = ((74 / EVENT_TYPES.length) * Math.PI) / 180

/** A duration in plain words: "40 s", "12 min", "3 h", "2 days". */
export function span(ms: number): string {
  if (ms < 90_000) return `${String(Math.round(ms / 1000))} s`
  if (ms < 90 * 60_000) return `${String(Math.round(ms / 60_000))} min`
  if (ms < 36 * 3_600_000) return `${String(Math.round(ms / 3_600_000))} h`
  return `${String(Math.round(ms / DAY))} days`
}

/** Where an event sits in a fan with origin `o` and radius `R`. */
export function fanPoint(o: Vec, R: number, e: SpectrumEvent, duration: number, k: number): Vec {
  const u = Math.min(1, e.dt / Math.max(1, duration))
  const r = R * (0.06 + 0.94 * u)
  const th = wedge(e.type) + (hash01(k * 2246822519 + 11) - 0.5) * WEDGE * 0.78
  return [
    o[0] + r * Math.cos(th),
    o[1] + r * Math.sin(th),
    o[2] + (hash01(k * 3266489917 + 5) - 0.5) * 0.22 * R,
  ]
}

function fan(ink: Ink, o: Vec, R: number, s: SpectrumSession, big: boolean): void {
  // rays per event kind, time rings with their labels
  EVENT_TYPES.forEach((t, k) => {
    const th = wedge(k)
    const end: Vec = [o[0] + R * 1.02 * Math.cos(th), o[1] + R * 1.02 * Math.sin(th), o[2]]
    ink.line(o, end, CLS.axis)
    if (big && (s.types[k] ?? 0) > 0)
      ink.marks.push({
        x: end[0],
        y: end[1],
        z: end[2],
        kind: 'tick',
        text: `${(t === 'tool' ? 'output' : t).toUpperCase()} · ${String(s.types[k] ?? 0)}`,
        align: 'right',
      })
  })
  const a0 = (8 * Math.PI) / 180
  const a1 = (82 * Math.PI) / 180
  for (const f of big ? [0.25, 0.5, 0.75, 1] : [1]) {
    const r = R * (0.06 + 0.94 * f)
    const segs = 6
    for (let j = 0; j < segs; j++) {
      const t0 = a0 + ((a1 - a0) * j) / segs
      const t1 = a0 + ((a1 - a0) * (j + 1)) / segs
      const tm = (t0 + t1) / 2
      const rc = r / Math.cos((t1 - t0) / 2)
      ink.curve(
        [o[0] + r * Math.cos(t0), o[1] + r * Math.sin(t0), o[2]],
        [o[0] + rc * Math.cos(tm), o[1] + rc * Math.sin(tm), o[2]],
        [o[0] + r * Math.cos(t1), o[1] + r * Math.sin(t1), o[2]],
        CLS.ring,
      )
    }
    if (big)
      ink.marks.push({
        x: o[0] + r * Math.cos(a0),
        y: o[1] + r * Math.sin(a0) - 0.05,
        z: o[2],
        kind: 'tick',
        text: `+${span(s.duration_ms * f)}`,
        align: 'center',
      })
  }
}

export function spectrumLayout(c: Columns, p: LabParams): LabOut {
  const out = empty(c.n)
  const ink = new Ink()
  const sessions = p.sessions ?? []
  const shown = p.multiples ? sessions : sessions.slice(0, 1)
  if (shown.length === 0) {
    out.sentence = { sessions: 0, events: 0 }
    ink.marks.push({ x: 0, y: 0, z: 0, kind: 'title', text: 'No session with events yet', align: 'center' })
    frame(c, out, [
      [-2, -1.2],
      [2, 1.2],
    ])
    out.overlay = ink.done(0)
    return out
  }
  const events = parseEvents(p.events).filter((e) => e.session < shown.length)
  const parts = particlesOf(
    c,
    events.map((e) => e.num),
  )
  // cells: one big fan, or a grid of small ones (small multiples)
  const cols = p.multiples ? Math.min(4, Math.ceil(Math.sqrt(shown.length))) : 1
  const rows = Math.ceil(shown.length / cols)
  const cell = p.multiples ? 4.4 / cols : 3.2
  const origin = (k: number): Vec =>
    p.multiples
      ? [
          -2.2 + (k % cols) * cell + cell * 0.1,
          1.1 - (Math.floor(k / cols) + 1) * cell * 0.85 + cell * 0.12,
          0,
        ]
      : [-1.75, -1.05, 0]
  const radius = p.multiples ? cell * 0.78 : 3.1
  shown.forEach((s, k) => {
    const o = origin(k)
    fan(ink, o, radius, s, !p.multiples)
    ink.marks.push({
      x: o[0],
      // under the time marks of the fan, never over them or its first points (critic 8A V4)
      y: o[1] - (p.multiples ? 0.1 : 0.3),
      z: o[2],
      kind: 'title',
      text: shortText(s.title ?? s.source, p.multiples ? 26 : 48),
      sub: `${String(s.events)} events · ${span(s.duration_ms)}`,
      align: 'right',
    })
  })
  let placed = 0
  for (const e of events) {
    const i = parts.get(e.num)
    const s = shown[e.session]
    if (i === undefined || s === undefined) continue
    const q = fanPoint(origin(e.session), radius, e, s.duration_ms, e.num)
    const u = Math.min(1, e.dt / Math.max(1, s.duration_ms))
    put4(out.target, i * 4, q[0], q[1], q[2], 1)
    out.size[i] = p.multiples ? 2.2 : 4
    // colour runs over the session: early → late along the palette (14 §3)
    out.color[i] = Math.min(5, Math.floor(u * 6))
    out.group[i] = 1 + Math.min(5, Math.floor(u * 6))
    placed++
  }
  const first = shown[0]
  const busiest = first === undefined ? -1 : first.types.indexOf(Math.max(...first.types))
  frame(
    c,
    out,
    p.multiples
      ? [
          [-2.3, 1.2 - rows * cell * 0.85],
          // room on the right for the legend
          [3.1, 1.25],
        ]
      : [
          // room below the fan for the event log
          [-2.35, -2.25],
          [1.9, 2.15],
        ],
  )
  out.sentence = {
    sessions: shown.length,
    events: placed,
    first: first?.events ?? 0,
    duration: first?.duration_ms ?? 0,
    busiest: busiest >= 0 ? (EVENT_TYPES[busiest] ?? '') : '',
    multiples: p.multiples ? 1 : 0,
  }
  out.overlay = ink.done(0.8, { logSession: first?.id ?? '' })
  return out
}

// -------------------------------------------------------------------------------------- Scoreboard

const money = (minor: number): string => `$${(minor / 100).toFixed(2)}`

export function scoreboardLayout(c: Columns, score: Scoreboard | null): LabOut {
  const out = empty(c.n)
  const ink = new Ink()
  const lines = score?.lines ?? []
  const X0 = -2.0
  const X1 = 1.3
  const Y0 = -0.35
  const Y1 = 1.25
  const maxX = Math.max(1, ...lines.flatMap((l) => l.points.map((pt) => pt.x)))
  const shares = lines.flatMap((l) => l.points.flatMap((pt) => (pt.share === null ? [] : [pt.share])))
  const top = Math.max(0.5, Math.ceil(Math.max(0, ...shares) * 1.15 * 10) / 10)
  const X = (x: number): number => X0 + ((X1 - X0) * x) / maxX
  const Y = (s: number): number => Y0 + ((Y1 - Y0) * s) / top
  // axes and grid
  ink.line([X0, Y0, 0], [X1, Y0, 0], CLS.axis)
  for (let g = 0.25; g <= top + 1e-9; g += 0.25) {
    ink.line([X0, Y(g), 0], [X1, Y(g), 0], CLS.axis)
    ink.marks.push({
      x: X0 - 0.12,
      y: Y(g),
      z: 0,
      kind: 'tick',
      text: `${String(Math.round(g * 100))} %`,
      align: 'left',
    })
  }
  ink.line([X0, Y0 - 0.04, 0], [X0, Y1 + 0.04, 0], CLS.dashed)
  ink.marks.push({ x: X0, y: Y1 + 0.08, z: 0, kind: 'tick', text: 'CONNECTED TO CORTEX', align: 'right' })
  ink.marks.push({
    x: X1,
    y: Y0 - 0.1,
    z: 0,
    kind: 'tick',
    text: `MONTHS SINCE CONNECTED · ${String(maxX)}`,
    align: 'left',
  })
  // ink: a particle cluster at every month with enough questions, its size by the questions
  const pool: number[] = []
  for (let i = 0; i < c.n && pool.length < 60_000; i++) if (c.layer[i] === LAYER.record) pool.push(i)
  let used = 0
  const valueMarks: LabMark[] = []
  lines.forEach((l, li) => {
    let prev: [number, number] | null = null
    for (const pt of l.points) {
      if (pt.share === null) {
        prev = null
        continue
      }
      const here: [number, number] = [X(pt.x), Y(pt.share)]
      if (prev !== null) ink.line([prev[0], prev[1], 0], [here[0], here[1], 0], CLS.model, 0.2 + li * 0.1)
      prev = here
      const m = Math.min(40, Math.max(3, Math.round(Math.sqrt(pt.trials) * 4)))
      for (let j = 0; j < m && used < pool.length; j++) {
        const i = pool[used++]
        if (i === undefined) break
        const a = hash01(used * 7 + 1) * Math.PI * 2
        const r = 0.035 * Math.sqrt(hash01(used * 13 + 3))
        put4(
          out.target,
          i * 4,
          here[0] + r * Math.cos(a),
          here[1] + r * Math.sin(a),
          (hash01(used * 5) - 0.5) * 0.06 + li * 0.08,
          1,
        )
        out.size[i] = 0.9
        out.color[i] = 12
        out.group[i] = 1 + li
      }
    }
    const last = [...l.points].reverse().find((pt) => pt.share !== null)
    // every name stands right of the chart, at the height its line ends: never inside the lines
    // (critic 8A V3: "MODEL-C 37 %" sat between them)
    const lx = X1
    const ly = last?.share === undefined || last.share === null ? Y0 + 0.05 + li * 0.1 : Y(last.share)
    valueMarks.push({
      x: lx + 0.05,
      y: ly,
      z: li * 0.08,
      kind: 'value',
      text: l.model.toUpperCase(),
      sub: l.last === null ? 'too few' : `${String(Math.round(l.last * 100))} %`,
      align: 'right',
    })
  })
  // the names at the lines' ends never sit on each other: pushed apart upwards, two lines apart at least
  valueMarks.sort((a, b) => a.y - b.y)
  for (let k = 1; k < valueMarks.length; k++) {
    const a = valueMarks[k - 1]
    const b = valueMarks[k]
    if (a !== undefined && b !== undefined && b.y - a.y < 0.16) b.y = a.y + 0.16
  }
  ink.marks.push(...valueMarks)
  if (lines.length === 0)
    ink.marks.push({
      x: (X0 + X1) / 2,
      y: (Y0 + Y1) / 2,
      z: 0,
      kind: 'title',
      text: 'No council has run yet',
      sub: 'The lines appear once hard questions go to several models.',
      align: 'center',
    })
  // under the chart: cost per task kind and questions closed by space, as rows of dots
  const rowY = (k: number): number => -0.78 - k * 0.15
  ink.marks.push({
    x: X0,
    y: -0.6,
    z: 0,
    kind: 'row',
    text: 'COST TO CLOSE · COST TO CHECK · PER TASK KIND',
    align: 'right',
  })
  const costs = score?.costs ?? []
  costs.slice(0, 6).forEach((k, j) => {
    ink.marks.push({
      x: X0,
      y: rowY(j),
      z: 0,
      kind: 'tick',
      text: `${k.task_kind.toUpperCase()} · ${money(k.close_minor)} · ${money(k.check_minor)}`,
      align: 'right',
    })
    const close = Math.min(30, Math.round(k.close_minor))
    const check = Math.min(close, Math.round(k.check_minor))
    for (let d = 0; d < close; d++) ink.dot(X0 + 1.05 + d * 0.028, rowY(j), 0, 2.2, d < check)
  })
  if (costs.length === 0)
    ink.marks.push({ x: X0, y: rowY(0), z: 0, kind: 'tick', text: 'No finished council yet', align: 'right' })
  const QX = 0.15
  ink.marks.push({
    x: QX,
    y: -0.6,
    z: 0,
    kind: 'row',
    text: 'OPEN QUESTIONS CLOSED · BY SPACE',
    align: 'right',
  })
  const spaces = score?.spaces ?? []
  spaces.slice(0, 6).forEach((s, j) => {
    ink.marks.push({
      x: QX,
      y: rowY(j),
      z: 0,
      kind: 'tick',
      text: `${shortText(s.name.toUpperCase(), 16)} · ${String(s.closed)} / ${String(s.asked)}`,
      align: 'right',
    })
    for (let d = 0; d < Math.min(24, s.asked); d++)
      ink.dot(QX + 0.9 + d * 0.028, rowY(j), 0, 2.2, d < s.closed)
  })
  if (spaces.length === 0)
    ink.marks.push({
      x: QX,
      y: rowY(0),
      z: 0,
      kind: 'tick',
      text: 'No open question recorded yet',
      align: 'right',
    })
  frame(c, out, [
    [X0 - 0.35, rowY(Math.max(1, Math.max(costs.length, spaces.length)) - 1) - 0.1],
    // room above the chart for the editorial headline
    [X1 + 0.6, Y1 + 0.85],
  ])
  const lead = lines.filter((l) => l.last !== null).sort((a, b) => (b.last ?? 0) - (a.last ?? 0))[0]
  out.sentence = {
    models: lines.length,
    lead: lead?.model ?? '',
    share: lead?.last ?? 0,
    runs: score?.runs ?? 0,
    demo: score?.demo === true ? 1 : 0,
    closed: spaces.reduce((a, s) => a + s.closed, 0),
    asked: spaces.reduce((a, s) => a + s.asked, 0),
  }
  out.overlay = ink.done(1.2, { demo: score?.demo === true })
  return out
}

/** The layout of a Lab view. */
export function labLayout(form: LabName, c: Columns, meta: VizMeta, p: LabParams): LabOut {
  switch (form) {
    case 'candidates':
      return candidatesLayout(c, meta, p.run)
    case 'tree':
      return treeLayout(c, meta, p.run)
    case 'spectrum':
      return spectrumLayout(c, p)
    case 'scoreboard':
      return scoreboardLayout(c, p.score)
  }
}
