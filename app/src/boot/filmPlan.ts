// The start film's plan (spec 21 §2, §3, §6): which code line runs along which path of the template
// brain, when each path starts writing, and the instance arrays the film layer draws in one call. Pure
// functions without a GPU, so the timing rules can be tested. Everything here is computed once per act,
// never per character per frame: the shader reads the paths and places every character itself.

/** Act times of the full film in seconds (21 §2). `short` maps A + B into 1.2 s (`warp`). */
export const T = {
  linesFrom: 0.06,
  linesDone: 2.35,
  aEnd: 2.6,
  /** act B: characters shed their particles from 2.55 s, from the outside in, all landed by 3.2 s */
  collapse: 2.45,
  collapsed: 3.08,
  /** the characters let go from the outside in over this long (critic round 5: all in 3 frames read as
   *  an explosion; spec 21: "Schrift verschwindet von aussen nach innen") */
  release: 0.35,
  /** the fibres between the hubs draw themselves while the last particles land */
  fibres: 2.95,
  /** the first heartbeat right as the nodes stand (critic round 3: a dim valley at f85-89 before it) */
  beat: 2.76,
  bEnd: 4.0,
  wordmark: 4.5,
  sparksLand: 4.3,
  cEnd: 5.0,
  /** the real window takes over as the sparks' pen closes the frame (4.73 s): solid at once, content fading */
  handover: 4.74,
  /** act D, relative to the sign-in: the line writes itself (0.15–0.8 s, every letter locked by 0.95 s),
   *  stands finished while the cursor blinks twice (0.95–1.4 s, 14 frames: critic round 3 — the name
   *  was never held), then its letters fly into the brain; act E starts while they are still in flight
   *  (no lull between them) */
  dWrite: 0.15,
  dWritten: 0.8,
  dHold: 0.95,
  dDissolve: 1.4,
  dEnd: 1.72,
  /** the cursor stands solid while the line writes and holds, goes out once at `blinkOff` (8 frames
   *  before the letters leave) and stays out (critic round 4: 4 on, 3 off, 3 on read as an 8 Hz stutter) */
  blinkOff: 1.13,
  /** act E, relative to its start: the morph (eased in), when the film's layer (the last letters, the
   *  climax's twinkles and impulses) is done, and when the brain has settled into the app's light */
  eMorph: 1.1,
  eLanded: 1.5,
  eSettle: 1.64,
} as const

/** Nominal film time for a real time in mode `short` (A + B together 1.2 s, 21 §1), identity otherwise. */
export function warp(t: number, short: boolean): number {
  if (!short) return t
  if (t < 0.8) return (t / 0.8) * T.aEnd
  if (t < 1.2) return T.aEnd + ((t - 0.8) / 0.4) * (T.bEnd - T.aEnd)
  return T.bEnd + (t - 1.2)
}

/** Real time at which the nominal time `n` is reached (inverse of `warp`). */
export function unwarp(n: number, short: boolean): number {
  if (!short) return n
  if (n < T.aEnd) return (n / T.aEnd) * 0.8
  if (n < T.bEnd) return 0.8 + ((n - T.aEnd) / (T.bEnd - T.aEnd)) * 0.4
  return 1.2 + (n - T.bEnd)
}

/** Seeded random numbers in [0, 1) (mulberry32). */
export function seeded(seed: number): () => number {
  let a = seed >>> 0
  return () => {
    a = (a + 0x6d2b79f5) >>> 0
    let t = a
    t = Math.imul(t ^ (t >>> 15), t | 1)
    t ^= t + Math.imul(t ^ (t >>> 7), t | 61)
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296
  }
}

// ---------------------------------------------------------------- brain paths

export interface BrainPaths {
  count: number
  first: Uint32Array
  n: Uint16Array
  flags: Uint8Array
  parent: Int16Array
  parentPt: Uint16Array
  /** distance of each path's start from the seed along the net, in page units (the growth front) */
  dist: Float32Array
  /** control point spacing of each path in page units (even along its arc) */
  spacing: Float32Array
  /** 8 floats per control point: x y z 0 nx ny nz 0, in the page's frame */
  pts: Float32Array
}

export const PATH_FLAG = { page: 1 } as const
export const PATH_KIND = { gyrus: 0, midline: 1, cerebellum: 2, brainstem: 3, outline: 4, sulcus: 5 } as const
export const sideOf = (flags: number): number => (flags >> 1) & 3
export const kindOf = (flags: number): number => (flags >> 4) & 7

function half(h: number): number {
  const s = h & 0x8000 ? -1 : 1
  const e = (h >> 10) & 0x1f
  const m = h & 0x3ff
  if (e === 0) return s * m * 2 ** -24
  if (e === 31) return m === 0 ? s * Infinity : NaN
  return s * (1 + m / 1024) * 2 ** (e - 15)
}

/** The atlas → page fit of the layout worker (scale, atlas centre, page centre). */
export interface Fit {
  s: number
  from: [number, number, number]
  to: [number, number, number]
}

/** Read `brain_paths.bin` (scripts/build_brain_paths.mjs) and put the atlas-frame paths into the page's
 *  frame with the same fit the layout worker uses for the template brain. */
export function parseBrainPaths(buf: ArrayBuffer, fit: Fit): BrainPaths {
  const dv = new DataView(buf)
  const magic = String.fromCharCode(dv.getUint8(0), dv.getUint8(1), dv.getUint8(2), dv.getUint8(3))
  if (magic !== 'CXBP') throw new Error('brain_paths.bin: not a path file')
  const version = dv.getUint16(4, true)
  const row = version >= 2 ? 16 : 12
  const count = dv.getUint16(6, true)
  const total = dv.getUint32(8, true)
  const da = dv.getFloat32(12, true)
  const dp = dv.getFloat32(16, true)
  const head = 20
  const first = new Uint32Array(count)
  const n = new Uint16Array(count)
  const flags = new Uint8Array(count)
  const parent = new Int16Array(count)
  const parentPt = new Uint16Array(count)
  const dist = new Float32Array(count)
  const spacing = new Float32Array(count)
  for (let p = 0; p < count; p++) {
    const o = head + p * row
    first[p] = dv.getUint32(o, true)
    n[p] = dv.getUint16(o + 4, true)
    flags[p] = dv.getUint8(o + 6)
    parent[p] = dv.getInt16(o + 8, true)
    parentPt[p] = dv.getUint16(o + 10, true)
    dist[p] = row === 16 ? dv.getFloat32(o + 12, true) * fit.s : p * 0.05
    spacing[p] = ((flags[p] ?? 0) & PATH_FLAG.page) !== 0 ? dp : da * fit.s
  }
  const pts = new Float32Array(total * 8)
  const base = head + count * row
  for (let p = 0; p < count; p++) {
    const page = ((flags[p] ?? 0) & PATH_FLAG.page) !== 0
    const f0 = first[p] ?? 0
    for (let j = 0; j < (n[p] ?? 0); j++) {
      const i = f0 + j
      const o = base + i * 12
      const v = [0, 1, 2, 3, 4, 5].map((k) => half(dv.getUint16(o + k * 2, true)))
      const x = v[0] ?? 0
      const y = v[1] ?? 0
      const z = v[2] ?? 0
      pts[i * 8] = page ? x : fit.to[0] + (x - fit.from[0]) * fit.s
      pts[i * 8 + 1] = page ? y : fit.to[1] + (y - fit.from[1]) * fit.s
      pts[i * 8 + 2] = page ? z : fit.to[2] + (z - fit.from[2]) * fit.s
      pts[i * 8 + 4] = v[3] ?? 0
      pts[i * 8 + 5] = v[4] ?? 0
      pts[i * 8 + 6] = v[5] ?? 0
    }
  }
  return { count, first, n, flags, parent, parentPt, dist, spacing, pts }
}

/** Point `j` of path `p` (clamped to the path). */
export function pathPoint(b: BrainPaths, p: number, j: number): [number, number, number] {
  const i = (b.first[p] ?? 0) + Math.max(0, Math.min((b.n[p] ?? 1) - 1, j))
  return [b.pts[i * 8] ?? 0, b.pts[i * 8 + 1] ?? 0, b.pts[i * 8 + 2] ?? 0]
}

export const arcOf = (b: BrainPaths, p: number): number => ((b.n[p] ?? 1) - 1) * (b.spacing[p] ?? 0)

// ---------------------------------------------------------------- glyphs

export interface GlyphMeta {
  atlas: number
  em: number
  spread: number
  cellW: number
  cellH: number
  baseline: number
  cols: number
  cells: number
  advance: number
  chars: string
}

/** char → glyph index in the atlas (-1: not in it). */
export function glyphIndex(meta: GlyphMeta): (ch: string) => number {
  const map = new Map<string, number>()
  Array.from(meta.chars).forEach((c, i) => map.set(c, i))
  return (ch) => map.get(ch) ?? -1
}

/** The code characters of the welcome's scramble (21 §2 act D). */
export const SCRAMBLE = Array.from('{};<>/=_01λ')

// ---------------------------------------------------------------- act A: which line, when

export interface PathPlan {
  path: number
  /** seconds (nominal) the writing starts */
  start: number
  /** characters per second */
  speed: number
  /** arc length per character in page units */
  adv: number
  line: string
  /** the path runs right to left on screen: the line is laid backwards so it reads left to right */
  rev: boolean
  end: number
}

/**
 * Gives each path a real code line that fits its length at about 10 px, and times it as a growth front:
 * a path starts writing when the front, travelling outward from the seed along the net, reaches its
 * first point, and its head runs on at the front's speed — so heads are still moving outward at 1.5 s
 * and the outermost lines close at 2.2–2.4 s (21 §2 act A: one net growing from a point). Calm (`limit`
 * below the count) keeps the lines that draw the brain: outline, midline, sulci, cerebellum, stem.
 */
export function planPaths(
  b: BrainPaths,
  limit: number,
  lines: string[],
  rand: () => number,
  pxPerUnit: number,
  screenDx: (p: number) => number,
  /** 0 … 1: how far a path's start lies from the seed on screen (the growth reads as a radial front) */
  radial: (p: number) => number = () => 0,
): PathPlan[] {
  const keep: number[] = []
  for (let p = 0; p < b.count; p++) keep.push(p)
  if (limit < b.count) {
    const essential = (p: number): boolean => kindOf(b.flags[p] ?? 0) !== PATH_KIND.gyrus
    const ess = keep.filter(essential)
    const rest = keep.filter((p) => !essential(p))
    keep.length = 0
    keep.push(...ess.slice(0, limit), ...rest.slice(0, Math.max(0, limit - ess.length)))
    keep.sort((x, y) => x - y)
  }
  const pool = lines.filter((l) => l.length >= 12)
  // a seeded shuffle of the lines: every start draws different lines, a recording the same ones
  for (let i = pool.length - 1; i > 0; i--) {
    const j = Math.floor(rand() * (i + 1))
    const t = pool[i] ?? ''
    pool[i] = pool[j] ?? ''
    pool[j] = t
  }
  const used = new Set<number>()
  const emWorld = 10 / Math.max(1e-6, pxPerUnit)
  let dmax = 1e-6
  for (const p of keep) dmax = Math.max(dmax, b.dist[p] ?? 0)
  // the front's place by rank of the distance: an even growth over the whole act (the distances bunch
  // near the seed; by distance alone the net stood complete after 1.4 s, critic round 1)
  const byDist = [...keep].sort((x, y) => (b.dist[x] ?? 0) - (b.dist[y] ?? 0))
  const rank = new Map<number, number>()
  byDist.forEach((p, r) => rank.set(p, r / Math.max(1, byDist.length - 1)))
  // the front reaches the farthest start at 1.9 s; heads run a little faster than the front
  const frontFrom = T.linesFrom
  const frontTo = T.linesDone - 0.45
  const head = (1.15 * dmax) / (frontTo - frontFrom)
  const plans: PathPlan[] = []
  for (const p of keep) {
    const arc = arcOf(b, p)
    const want = Math.max(12, Math.min(64, Math.round(arc / (0.6 * emWorld))))
    // the best fitting unused line among the next few of the shuffled pool
    let best = -1
    let bd = Infinity
    for (let k = 0, seen = 0; k < pool.length && seen < 48; k++) {
      if (used.has(k)) continue
      seen++
      const d = Math.abs((pool[k]?.length ?? 0) - want)
      if (d < bd) {
        bd = d
        best = k
      }
    }
    if (best < 0) {
      used.clear()
      best = 0
    }
    used.add(best)
    const line = pool[best] ?? ''
    // where the front is: mostly how far out on screen, partly how far along the net; the outline closes last
    let f = 0.55 * radial(p) + 0.3 * (rank.get(p) ?? 0) + 0.15 * ((b.dist[p] ?? 0) / dmax)
    if (kindOf(b.flags[p] ?? 0) === PATH_KIND.outline) f = Math.max(f, 0.72 + 0.28 * radial(p))
    // the first lines leave the wordmark at once, twice as fast as the front later (critic round 4: a
    // timid opening, frames 6-10 barely moved)
    f = Math.min(1, f)
    f = f < 0.15 ? f * 0.5 : 0.075 + ((f - 0.15) * 0.925) / 0.85
    const start = frontFrom + (frontTo - frontFrom) * f + 0.03 * rand()
    // 1.5–3 characters per frame at 60 fps where the front allows; never past the end of act A
    let speed = Math.min(200, Math.max(60, line.length / Math.max(0.05, arc / head)))
    speed = Math.max(speed, line.length / Math.max(0.05, T.linesDone - start))
    plans.push({
      path: p,
      start,
      speed,
      adv: arc / Math.max(1, line.length),
      line,
      rev: screenDx(p) < 0,
      end: start + line.length / speed,
    })
  }
  return plans
}

// ---------------------------------------------------------------- instances

/** Floats per instance: three vec4 attributes (kind and parameters; see FilmLayer's shader). */
export const STRIDE = 12

export const KIND = {
  glyph: 0,
  node: 1,
  spark: 2,
  welcome: 3,
  cursor: 4,
  stream: 5,
  loading: 6,
  dust: 7,
  impulse: 8,
  fibre: 9,
  twinkle: 10,
  pen: 11,
} as const

export class Instances {
  data: Float32Array
  count = 0
  glyphs = 0
  constructor(capacity: number) {
    this.data = new Float32Array(capacity * STRIDE)
  }
  push(a: number[], b: number[] = [], c: number[] = []): void {
    if (this.count * STRIDE + STRIDE > this.data.length) {
      const grown = new Float32Array(this.data.length * 2)
      grown.set(this.data)
      this.data = grown
    }
    const o = this.count * STRIDE
    for (let k = 0; k < 4; k++) {
      this.data[o + k] = a[k] ?? 0
      this.data[o + 4 + k] = b[k] ?? 0
      this.data[o + 8 + k] = c[k] ?? 0
    }
    if (a[0] === KIND.glyph) this.glyphs++
    this.count++
  }
  view(): Float32Array {
    return this.data.subarray(0, this.count * STRIDE)
  }
}

/** Act A: every character of every planned line, and a node where each path starts and ends. Each
 *  character knows the template node it becomes in act B (`target`, from its place on the path). */
export function actAInstances(
  plans: PathPlan[],
  glyph: (ch: string) => number,
  rand: () => number,
  target: (path: number, arc: number) => [number, number, number] = () => [0, 0, 0],
): Instances {
  const total = plans.reduce((s, p) => s + p.line.length, 0)
  const out = new Instances(total + plans.length * 2 + 64)
  for (const pl of plans) {
    const L = pl.line.length
    for (let k = 0; k < L; k++) {
      const ch = pl.rev ? pl.line[L - 1 - k] : pl.line[k]
      if (ch === undefined || ch === ' ') continue
      const g = glyph(ch)
      if (g < 0) continue
      out.push([KIND.glyph, pl.path, k, g], [0, rand(), 0, rand()], target(pl.path, (k + 0.5) * pl.adv))
    }
    // nodes: where the path leaves the net (it flashes when the writing starts) and where it ends
    out.push([KIND.node, pl.path, 0, 1.2], [pl.start, 0, 0, rand()])
    out.push([KIND.node, pl.path, -1, 1], [pl.end, 0, 0, rand()])
  }
  return out
}

// ---------------------------------------------------------------- act B: a net of nodes

/** The template brain as a net (critic round 2: a starfield is not a brain): one hub node per cell of a
 *  grid, kept with a probability, each joined to its two or three nearest hubs by a fibre. Hubs are
 *  template nodes (their indices), so the brain the engine draws holds them as its large, bright nodes. */
export interface HubNet {
  /** template node index of each hub */
  idx: number[]
  /** hub pairs joined by a fibre */
  edges: [number, number][]
  /** hub → the hubs it is joined to */
  nbr: number[][]
}

export function hubNet(
  target: Float32Array,
  count: number,
  cell: number,
  keep: number,
  rand: () => number,
  /** which nodes may be hubs (default: all) */
  allow: (i: number) => boolean = () => true,
  /** the longest fibre (default 2.4 cells) */
  maxLen = 2.4 * cell,
): HubNet {
  const key = (i: number): string =>
    `${String(Math.floor((target[i * 4] ?? 0) / cell))},${String(Math.floor((target[i * 4 + 1] ?? 0) / cell))},${String(Math.floor((target[i * 4 + 2] ?? 0) / cell))}`
  const best = new Map<string, [number, number]>()
  for (let i = 0; i < count; i++) {
    const r = rand()
    if (!allow(i)) continue
    const k = key(i)
    const b = best.get(k)
    if (b === undefined || r < b[1]) best.set(k, [i, r])
  }
  const idx: number[] = []
  for (const [i] of best.values()) if (rand() < keep) idx.push(i)
  idx.sort((x, y) => x - y)
  const P = (h: number, k: number): number => target[(idx[h] ?? 0) * 4 + k] ?? 0
  const seen = new Set<number>()
  const edges: [number, number][] = []
  const nbr: number[][] = idx.map(() => [])
  // each hub keeps its one or two shortest links (1.5 on average, critic round 5: fewer fibres read as
  // neurons, a mesh of chords as a stock plexus)
  for (let a = 0; a < idx.length; a++) {
    const near: [number, number][] = []
    for (let b = 0; b < idx.length; b++) {
      if (b === a) continue
      const d = Math.hypot(P(a, 0) - P(b, 0), P(a, 1) - P(b, 1), P(a, 2) - P(b, 2))
      if (d < maxLen) near.push([d, b])
    }
    near.sort((x, y) => x[0] - y[0])
    const take = rand() < 0.5 ? 2 : 1
    for (const [, b] of near.slice(0, take)) {
      const lo = Math.min(a, b)
      const hi = Math.max(a, b)
      if (seen.has(lo * 65536 + hi)) continue
      seen.add(lo * 65536 + hi)
      edges.push([lo, hi])
      nbr[lo]?.push(hi)
      nbr[hi]?.push(lo)
    }
  }
  return { idx, edges, nbr }
}

const hubPos = (net: HubNet, pos: Float32Array, h: number): [number, number, number] => {
  const i = net.idx[h] ?? 0
  return [pos[i * 4] ?? 0, pos[i * 4 + 1] ?? 0, pos[i * 4 + 2] ?? 0]
}

/** straight pieces a fibre's curve is drawn with */
export const FIBRE_PIECES = 10

/** The fibres between hubs (21 act B): each draws itself from one hub to the other from `from` on,
 *  near the centre first. */
export function netFibres(
  out: Instances,
  net: HubNet,
  pos: Float32Array,
  from: number,
  rand: () => number,
): void {
  for (const [a, b] of net.edges) {
    const A = hubPos(net, pos, a)
    const B = hubPos(net, pos, b)
    const at = from + 0.25 * rand()
    const light = 0.55 + 0.45 * rand()
    // a curved tract in pieces (filmLayer `tract`): each piece one instance
    for (let k = 0; k < FIBRE_PIECES; k++)
      out.push([KIND.fibre, A[0], A[1], A[2]], [B[0], B[1], B[2], at], [light, k, FIBRE_PIECES])
  }
}

/** Thought impulses (21 act B): light that hops along the fibres from hub to hub, 6–10 frames per hop,
 *  in chains of three to five hops, each chain looping with its own period. */
export function netImpulses(
  out: Instances,
  net: HubNet,
  pos: Float32Array,
  chains: number,
  from: number,
  rand: () => number,
  bright = 1,
): void {
  if (net.edges.length === 0) return
  for (let c = 0; c < chains; c++) {
    let at = Math.floor(rand() * net.idx.length)
    let prev = -1
    let t = from + rand() * 0.9
    const period = 1.4 + 1.6 * rand()
    const hops = 3 + Math.floor(rand() * 3)
    for (let k = 0; k < hops; k++) {
      const next = (net.nbr[at] ?? []).filter((n) => n !== prev)
      if (next.length === 0) break
      const to = next[Math.floor(rand() * next.length)] ?? at
      const dur = 0.2 + 0.13 * rand()
      const A = hubPos(net, pos, at)
      const B = hubPos(net, pos, to)
      out.push([KIND.impulse, A[0], A[1], A[2]], [B[0], B[1], B[2], t], [dur, period, rand(), bright])
      t += dur
      prev = at
      at = to
    }
  }
}

/** Slow twinkles on the hubs while the brain thinks and waits (21 act B, the sign-in hold). */
export function netTwinkles(out: Instances, net: HubNet, pos: Float32Array, rand: () => number): void {
  for (let h = 0; h < net.idx.length; h++) {
    if (rand() > 0.8) continue
    const P = hubPos(net, pos, h)
    out.push(
      [KIND.twinkle, P[0], P[1], P[2]],
      [rand(), 1.2 + 1.4 * rand(), 0.6 + 0.4 * rand(), 6 + 4 * rand()],
    )
  }
}
