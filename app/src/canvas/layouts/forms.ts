// The other forms of 09 §5: Ribbon, Wheel, Spheres, Shells, Clusters, Folders. Each is a pure function
// of the columns; it returns targets for every particle (non-participants parked, alpha 0), group ids
// for stagger and labels, anchors and the inputs of the plain-text answer.
import { LAYER, NONE16, type Columns, type VizMeta } from '../data/columns'
import { hash01, sourceName } from './anatomy'
import type { FormResult } from './grid'
import { buildAxis, type TimeAxis } from './axis'
import { put4 } from './put4'
import { categoryColour, isNeutral } from '../answers/colour'

export type GroupBy = 'space' | 'project' | 'source' | 'speaker' | 'kind' | 'field'
/** What a form groups by: a choice of the lens, or the folders (the Folders form, once there are some). */
type Grouping = GroupBy | 'folder'

// the field of every particle (spec 19 §5: Clusters as filled bubbles with field as colour), set by the
// worker from `records.bin` when a view needs it; 0 = no field
let fieldCol: Uint8Array | null = null
let fieldNames: Record<number, string> = {}
/** The field column and the field names for `groupBy: 'field'` (range/layouts.ts joins it). */
export function setFieldColumn(col: Uint8Array | null, names: Record<number, string>): void {
  fieldCol = col
  fieldNames = names
}

export interface Anchor {
  key: string
  label: string
  x: number
  y: number
  z: number
  count: number
  kind: string
  /** group id of this anchor's points in the layout (`group[i]`), for counts inside a time window */
  g?: number
  /** the label stands outward from the form's centre (Wheel): in a time window it moves in to the
   *  part of its group that is left */
  radial?: boolean
  /** cluster rim ring (09 §5.7): centre xyz, radius, colour index */
  ring?: [number, number, number, number, number]
  /** the group's disc on screen for label placement where no ring is drawn (Spheres): centre xyz, radius */
  disc?: [number, number, number, number]
  /** ANSWERS guide lines and flow paths (answers/common.ts): world points, drawn not labelled */
  path?: number[]
  line?: { c: number; w?: number; a?: number; fill?: number; dash?: boolean }
  /** ANSWERS labels (D-061): palette index of the group's colour, shown as a swatch in its box */
  c?: number
  /** ANSWERS labels: the answer's subject (named in the sentence), drawn bright and placed first */
  hi?: boolean
  /** Anatomy (16 §2.5): the anatomical name of the region or nerve ("Superior frontal gyrus · Frontal
   *  lobe", "Brachial plexus · C5–T1") and its part for the explosion view (layouts/anatomyFx.ts) */
  anat?: string
  part?: number
}

export interface FormOut extends FormResult {
  anchors: Anchor[]
}

const SPEAKERS = ['You', 'AI', 'Tool', 'Other']

/** Group key and label for an object; spaces fall back to project, then source (no spaces yet). */
export function grouping(
  c: Columns,
  meta: VizMeta,
  by: Grouping,
): { key: (i: number) => number; label: (g: number) => string } {
  const hasSpaces = meta.spaces.length > 0
  const eff: Grouping = by === 'space' && !hasSpaces ? 'project' : by
  switch (eff) {
    case 'field':
      return {
        key: (i) => (fieldCol?.[i] ?? 0) || NONE16,
        label: (g) => (g === NONE16 ? 'No field yet' : (fieldNames[g] ?? 'Field')),
      }
    case 'space':
      return {
        key: (i) => c.space[i] ?? NONE16,
        label: (g) => (g === NONE16 ? 'Not in a space' : (meta.spaces[g]?.name ?? 'Space')),
      }
    case 'project':
      return {
        key: (i) => (c.project[i] !== NONE16 ? (c.project[i] ?? NONE16) : 0x8000 + (c.source[i] ?? 0)),
        label: (g) => (g >= 0x8000 ? sourceName(meta, g - 0x8000) : (meta.projects[g]?.name ?? 'Project')),
      }
    case 'folder':
      return {
        key: (i) => c.folder[i] ?? NONE16,
        label: (g) => (g === NONE16 ? 'Not in a folder' : (meta.folders?.[g]?.name ?? 'Folder')),
      }
    case 'source':
      return { key: (i) => c.source[i] ?? 0, label: (g) => sourceName(meta, g) }
    case 'speaker':
      return { key: (i) => c.speaker[i] ?? 0, label: (g) => SPEAKERS[g] ?? 'Other' }
    default:
      return { key: (i) => c.kind[i] ?? 0, label: (g) => meta.kinds[g] ?? 'none' }
  }
}

function empty(n: number): FormOut {
  return {
    target: new Float32Array(n * 4),
    color: new Uint8Array(n),
    size: new Float32Array(n).fill(1),
    group: new Uint32Array(n),
    anchors: [],
    sentence: {},
  }
}

/** Records only, grouped, groups sorted by size (descending); small groups folded into "Other". */
let largestLimit = 0
/** MERGE AND FOLD → Largest (0 = the form's default). */
export function setLargest(n: number): void {
  largestLimit = n
}

function groups(c: Columns, meta: VizMeta, by: Grouping, defaultMax = 12) {
  const maxGroups = largestLimit > 0 ? largestLimit + 1 : defaultMax
  const g = grouping(c, meta, by)
  const map = new Map<number, number[]>()
  for (let i = 0; i < c.n; i++) {
    if (c.layer[i] !== LAYER.record) continue
    const k = g.key(i)
    const l = map.get(k)
    if (l === undefined) map.set(k, [i])
    else l.push(i)
  }
  let list = [...map.entries()]
    .map(([k, m]) => ({ key: k, label: g.label(k), members: m }))
    .sort((a, b) => b.members.length - a.members.length)
  if (list.length > maxGroups) {
    const rest = list.slice(maxGroups - 1).flatMap((x) => x.members)
    list = [...list.slice(0, maxGroups - 1), { key: -1, label: 'Other', members: rest }]
  }
  // two groups with one name (e.g. two "Quick capture" projects): number the smaller ones
  const seen = new Map<string, number>()
  for (const g of list) {
    const k = seen.get(g.label) ?? 0
    seen.set(g.label, k + 1)
    if (k > 0) g.label = `${g.label} ${String(k + 1)}`
  }
  return list
}

function park(c: Columns, out: FormOut): void {
  for (let i = 0; i < c.n; i++) {
    if (c.layer[i] === LAYER.record) continue
    put4(out.target, i * 4, 0, 0, 0, 0)
    out.size[i] = 0.4
  }
}

function timeRange(c: Columns): [number, number] {
  let lo = Infinity
  let hi = -Infinity
  for (let i = 0; i < c.n; i++) {
    if (c.layer[i] !== LAYER.record) continue
    const t = c.t[i] ?? 0
    if (t < lo) lo = t
    if (t > hi) hi = t
  }
  if (!Number.isFinite(lo)) return [0, 1]
  if (hi - lo < 1) return [lo - 0.5, hi + 0.5] // ±12 h window (09 §5.0)
  return [lo, hi]
}

/** Robust time range for radial axes: 1st to 99.5th percentile, so a few stray dates (a note from
 *  today in an older record) do not squeeze everything else into the middle; outliers sit at the rim. */
function robustTimeRange(c: Columns): [number, number] {
  const ts: number[] = []
  for (let i = 0; i < c.n; i++) if (c.layer[i] === LAYER.record) ts.push(c.t[i] ?? 0)
  if (ts.length < 20) return timeRange(c)
  ts.sort((a, b) => a - b)
  const lo = ts[Math.floor(ts.length * 0.01)] ?? 0
  const hi = ts[Math.min(ts.length - 1, Math.floor(ts.length * 0.995))] ?? 1
  return hi - lo < 1 ? timeRange(c) : [lo, hi]
}

// gaussian from two hashes (Box-Muller)
function gauss(i: number): number {
  const u = Math.max(1e-6, hash01(i * 2 + 11))
  const v = hash01(i * 2 + 12)
  return Math.sqrt(-2 * Math.log(u)) * Math.cos(2 * Math.PI * v)
}

const MONTHS = ['Jan', 'Feb', 'Mar', 'Apr', 'May', 'Jun', 'Jul', 'Aug', 'Sep', 'Oct', 'Nov', 'Dec']

/** Month ticks of a time axis (09 §5.3 "Zeitachse unten, Monatsticks"): at most 7, as axis anchors
 *  below the band; `xOf` maps corpus days to world x. */
function monthTicks(meta: VizMeta, ax: TimeAxis, xOf: (t: number) => number, y: number): Anchor[] {
  const DAY = 86_400_000
  // month starts that fall inside a stretch with entries: a tick inside a shortened gap would claim a
  // place on a linear axis that is not there (critic round 9: "MAY" and "JUL" 159 px apart)
  const covered = ax.segments.reduce((s, [a, b]) => s + (b - a), 0) / 30.44
  const step = [1, 2, 3, 6, 12, 24].find((m) => covered / m <= 7) ?? 24
  const out: Anchor[] = []
  for (const [a, b] of ax.segments) {
    const d0 = new Date(meta.t0 + a * DAY)
    let yy = d0.getUTCFullYear()
    let mm = Math.ceil((d0.getUTCMonth() + (d0.getUTCDate() > 1 ? 1 : 0)) / step) * step
    for (let k = 0; k < 40; k++) {
      const d = new Date(Date.UTC(yy, mm, 1))
      const t = (d.getTime() - meta.t0) / DAY
      if (t > b) break
      const last = out[out.length - 1]
      if (t >= a && (last === undefined || Math.abs(xOf(t) - last.x) > 0.3))
        out.push({
          key: `tick${String(d.getUTCFullYear())}-${String(d.getUTCMonth())}`,
          label: `${MONTHS[d.getUTCMonth()] ?? ''} ${String(d.getUTCFullYear())}`,
          x: xOf(t),
          y,
          z: 0,
          count: 0,
          kind: 'tick',
        })
      mm += step
      if (mm > 11) {
        yy += Math.floor(mm / 12)
        mm %= 12
      }
    }
  }
  return out
}

/** The record's time axis on [0, 1], broken over quiet gaps like the histogram's (layouts/axis.ts). */
function recordAxis01(c: Columns): TimeAxis {
  const ts: number[] = []
  for (let i = 0; i < c.n; i++) if (c.layer[i] === LAYER.record) ts.push(c.t[i] ?? 0)
  ts.sort((a, b) => a - b)
  return buildAxis(ts, 1)
}

/** Spread within the day: dates are whole days, so without it every day is one vertical streak
 *  (critic: "barcode"). */
const dayJitter = (i: number): number => hash01(i * 13 + 5) - 0.5

/** Ribbon (09 §5.3): x = time, a band per group, depth from the conversation. */
export function ribbon(c: Columns, meta: VizMeta, by: GroupBy): FormOut {
  const out = empty(c.n)
  const gs = groups(c, meta, by)
  // positions and the "last month" use the robust range: one stray date must not make its group lead
  // (critic round 3: "Claude Code leads the last month" with 2 entries)
  const [, r1] = robustTimeRange(c)
  const ax = recordAxis01(c) // positions over the whole record, quiet gaps broken short
  const t1 = r1
  const K = Math.max(1, gs.length)
  const bandH = 1.6 / K
  gs.forEach((g, k) => {
    const yc = 0.8 - 1.6 * ((k + 0.5) / K)
    for (const i of g.members) {
      const x = -1.6 + 3.2 * ax.x((c.t[i] ?? 0) + dayJitter(i))
      const y = yc + Math.max(-0.45, Math.min(0.45, gauss(i) * 0.25)) * bandH
      const z = 0.35 * (hash01((c.conversation[i] ?? i) + 7) * 2 - 1)
      put4(out.target, i * 4, x, y, z, 1)
      out.color[i] = k % 12
      out.group[i] = k
    }
    out.anchors.push({
      key: `g${String(g.key)}`,
      g: k,
      label: g.label,
      x: -1.7,
      y: yc,
      z: 0,
      count: g.members.length,
      kind: 'row', // left of its band, never on it (critic round 3)
    })
  })
  out.anchors.push(...monthTicks(meta, ax, (t) => -1.6 + 3.2 * ax.x(t), -0.82))
  park(c, out)
  // lead group in the last 30 days of the data, densest week over all (09 §5.3)
  let lead = ''
  let leadN = -1
  for (const g of gs) {
    const n = g.members.filter((i) => (c.t[i] ?? 0) >= t1 - 30 && (c.t[i] ?? 0) <= t1).length
    if (n > leadN) {
      leadN = n
      lead = g.label
    }
  }
  const weeks = new Map<number, number>()
  for (const g of gs)
    for (const i of g.members) {
      const w = Math.floor((c.t[i] ?? 0) / 7)
      weeks.set(w, (weeks.get(w) ?? 0) + 1)
    }
  let week = 0
  let weekN = 0
  for (const [w, n] of weeks) if (n > weekN) [week, weekN] = [w, n]
  out.sentence = { space: lead, monthEnd: t1, week: week * 7, count: weekN, groups: gs.length }
  return out
}

/** Wheel (09 §5.4): sectors per group from 12 o'clock clockwise, radius = time (oldest inside). */
export function wheel(c: Columns, meta: VizMeta, by: GroupBy): FormOut {
  const out = empty(c.n)
  const gs = groups(c, meta, by)
  const [t0, t1] = robustTimeRange(c)
  const N = gs.reduce((a, g) => a + g.members.length, 0) || 1
  const pad = 0.02
  let theta = Math.PI / 2 // 12 o'clock
  gs.forEach((g, k) => {
    const dTheta = ((2 * Math.PI - gs.length * pad) * g.members.length) / N
    let rMax = 0.25
    g.members.forEach((i, j) => {
      const u = Math.min(1, Math.max(0, ((c.t[i] ?? 0) - t0) / (t1 - t0)))
      const r = 0.25 + 0.7 * u
      rMax = Math.max(rMax, r)
      const a = theta - dTheta * ((0.5 + j * 0.7548776662) % 1) // clockwise
      put4(out.target, i * 4, Math.cos(a) * r, Math.sin(a) * r, 0, 1)
      out.color[i] = k % 12
      out.group[i] = k
    })
    const mid = theta - dTheta / 2
    out.anchors.push({
      key: `g${String(g.key)}`,
      g: k,
      label: g.label,
      // just outside the group's own outer edge
      x: Math.cos(mid) * (rMax + 0.06),
      y: Math.sin(mid) * (rMax + 0.06),
      z: 0,
      count: g.members.length,
      kind: 'group',
      radial: true,
    })
    theta -= dTheta + pad
  })
  park(c, out)
  const firsts = gs
    .map((g) => ({ label: g.label, t: Math.min(...g.members.map((i) => c.t[i] ?? 0)) }))
    .sort((a, b) => a.t - b.t)
  const o = firsts[0]
  const nw = firsts[firsts.length - 1]
  out.sentence = {
    space: o?.label ?? '',
    date: o?.t ?? 0,
    space2: nw?.label ?? '',
    date2: nw?.t ?? 0,
    groups: gs.length,
  }
  return out
}

/** Circle packing by greedy spiral search (stand-in for d3.packSiblings), largest first. */
function pack(radii: number[], gap: number): [number, number][] {
  const placed: { x: number; y: number; r: number }[] = []
  const out: [number, number][] = []
  radii.forEach((r, i) => {
    if (i === 0) {
      placed.push({ x: 0, y: 0, r })
      out.push([0, 0])
      return
    }
    for (let s = 0; s < 20_000; s++) {
      const a = s * 0.35
      const d = 0.02 * s * 0.12
      const x = Math.cos(a) * d
      const y = Math.sin(a) * d * 0.8
      if (placed.every((p) => Math.hypot(p.x - x, p.y - y) >= p.r + r + gap)) {
        placed.push({ x, y, r })
        out.push([x, y])
        return
      }
    }
    out.push([0, 0])
  })
  return out
}

/** Spheres (09 §5.5): one Fibonacci sphere per group, radius ∝ ∛ count. */
export function spheres(c: Columns, meta: VizMeta, by: GroupBy): FormOut {
  const out = empty(c.n)
  const gs = groups(c, meta, by, 40)
  const nMax = Math.max(1, ...gs.map((g) => g.members.length))
  const radii = gs.map((g) => 0.08 + 0.42 * Math.cbrt(g.members.length / nMax))
  const centers = pack(
    radii.map((r) => r * 1.15),
    0.02,
  )
  // normalise into the unit sphere
  let ext = 0
  centers.forEach(([x, y], k) => {
    ext = Math.max(ext, Math.hypot(x, y) + (radii[k] ?? 0))
  })
  const sc = 1 / Math.max(1, ext)
  gs.forEach((g, k) => {
    const [cx0, cy0] = centers[k] ?? [0, 0]
    const R = (radii[k] ?? 0.1) * sc
    const cx = cx0 * sc
    const cy = cy0 * sc
    const cz = 0.2 * Math.sin(2.4 * k) * sc
    const n = g.members.length
    g.members.forEach((i, j) => {
      const y = 1 - (2 * (j + 0.5)) / n
      const rho = Math.sqrt(Math.max(0, 1 - y * y))
      const phi = j * Math.PI * (3 - Math.sqrt(5))
      const jit = 1 + 0.03 * (hash01(i) - 0.5)
      out.target.set(
        [cx + R * rho * Math.cos(phi) * jit, cy + R * y * jit, cz + R * rho * Math.sin(phi) * jit, 1],
        i * 4,
      )
      out.color[i] = k % 12
      out.group[i] = k
    })
    out.anchors.push({
      key: `g${String(g.key)}`,
      g: k,
      label: g.label,
      x: cx + R * 0.75,
      y: cy + R * 0.75,
      z: cz,
      disc: [cx, cy, cz, R],
      count: n,
      kind: 'group',
    })
  })
  park(c, out)
  const a = gs[0]
  const b = gs[1]
  out.sentence = {
    k: gs.length,
    g: a?.label ?? '',
    g2: b?.label ?? '',
    x: a !== undefined && b !== undefined ? a.members.length / b.members.length : 1,
  }
  return out
}

/** Shells (09 §5.6): concentric spheres by layer, the same group sectors on every shell. */
const SHELL_NAMES: Record<number, string> = {
  0: 'Originals',
  2: 'Facts',
  3: 'Notes',
  4: 'Lessons',
  8: 'Directions',
}

export function shells(c: Columns, meta: VizMeta, by: GroupBy): FormOut {
  const out = empty(c.n)
  const g = grouping(c, meta, by)
  const radius: Record<number, number> = {
    [LAYER.record]: 0.35,
    2: 0.55,
    3: 0.75,
    4: 0.95,
    5: 0.95,
    6: 0.95,
    8: 0.85,
    9: 0.85,
  }
  const byLayer = new Map<number, number[]>()
  for (let i = 0; i < c.n; i++) {
    const l = c.layer[i] ?? 0
    if (radius[l] === undefined) {
      put4(out.target, i * 4, 0, 0, 0, 0) // conversations and hubs are parked (09 §5.0)
      out.size[i] = 0.4
      continue
    }
    const list = byLayer.get(l)
    if (list === undefined) byLayer.set(l, [i])
    else list.push(i)
  }
  // azimuth sectors per group, the same on every shell (09 §5.6): wedge widths from the groups' share of
  // all placed objects, in the order of the group keys
  const share = new Map<number, number>()
  let total = 0
  for (const list of byLayer.values())
    for (const i of list) {
      share.set(g.key(i), (share.get(g.key(i)) ?? 0) + 1)
      total++
    }
  const wedge = new Map<number, [number, number]>()
  let acc = 0
  for (const k of [...share.keys()].sort((a, b) => a - b)) {
    const w = ((share.get(k) ?? 0) / Math.max(1, total)) * 2 * Math.PI
    wedge.set(k, [acc, acc + w])
    acc += w
  }
  for (const [l, list] of byLayer) {
    const R = radius[l] ?? 0.5
    const byGroup = new Map<number, number[]>()
    for (const i of list) {
      const k = g.key(i)
      const m = byGroup.get(k)
      if (m === undefined) byGroup.set(k, [i])
      else m.push(i)
    }
    for (const [k, members] of byGroup) {
      members.sort((a, b) => (c.t[a] ?? 0) - (c.t[b] ?? 0))
      const [p0, p1] = wedge.get(k) ?? [0, 2 * Math.PI]
      const n = members.length
      members.forEach((i, j) => {
        // area-uniform inside the wedge: latitude by index, longitude by the golden sequence
        const y = 1 - (2 * (j + 0.5)) / n
        const rho = Math.sqrt(Math.max(0, 1 - y * y))
        const phi = p0 + ((j * 0.6180339887) % 1) * (p1 - p0)
        const r = R + 0.02 * (hash01(i) - 0.5) * 2
        put4(out.target, i * 4, r * rho * Math.cos(phi), r * y, r * rho * Math.sin(phi), 1)
        out.color[i] = k % 12
        out.group[i] = l
      })
    }
    out.anchors.push({
      key: `l${String(l)}`,
      g: l,
      label: SHELL_NAMES[l] ?? 'Knowledge',
      x: R * 0.72,
      y: R * 0.72,
      z: 0,
      count: list.length,
      kind: 'group',
    })
  }
  // an empty shell is only a thin circle with "No lessons yet" (09 §5.6)
  for (const l of [LAYER.record, LAYER.fact, LAYER.note, LAYER.lesson]) {
    if ((byLayer.get(l)?.length ?? 0) > 0) continue
    const R = radius[l] ?? 0.5
    out.anchors.push({
      key: `empty${String(l)}`,
      label: `No ${(SHELL_NAMES[l] ?? 'entries').toLowerCase()} yet`,
      x: R * 0.72,
      y: R * 0.72,
      z: 0,
      count: 0,
      kind: 'empty',
      ring: [0, 0, 0, R, -1],
    })
  }
  out.sentence = { records: byLayer.get(LAYER.record)?.length ?? 0 }
  return out
}

/** Van der Corput radical inverse in base 2: a low-discrepancy sequence in [0, 1). */
function radicalInverse(i: number): number {
  let b = i >>> 0
  b = ((b << 16) | (b >>> 16)) >>> 0
  b = (((b & 0x55555555) << 1) | ((b & 0xaaaaaaaa) >>> 1)) >>> 0
  b = (((b & 0x33333333) << 2) | ((b & 0xcccccccc) >>> 2)) >>> 0
  b = (((b & 0x0f0f0f0f) << 4) | ((b & 0xf0f0f0f0) >>> 4)) >>> 0
  b = (((b & 0x00ff00ff) << 8) | ((b & 0xff00ff00) >>> 8)) >>> 0
  return b / 4294967296
}

/** Clusters 2D (09 §5.7): the largest group in the middle, the others on rings, Vogel-filled discs. */
export function clusters(c: Columns, meta: VizMeta, by: GroupBy, threeD = false): FormOut {
  const out = empty(c.n)
  const gs = groups(c, meta, by, 40)
  const nMax = Math.max(1, ...gs.map((g) => g.members.length))
  const R0 = 0.34
  const rad = gs.map((g) => R0 * Math.sqrt(g.members.length / nMax))
  const centers: [number, number][] = [[0, 0]]
  // rings around the middle circle; overflow to the next ring
  let k = 1
  let ringR = R0 + 0.08 + (rad[1] ?? 0.05)
  while (k < gs.length) {
    const rMax = rad[k] ?? 0.05
    const circumference = 2 * Math.PI * ringR
    let used = 0
    const start = k
    while (k < gs.length && used + 2 * (rad[k] ?? 0) + 0.05 <= circumference) {
      used += 2 * (rad[k] ?? 0) + 0.05
      k++
    }
    if (k === start) k++ // a single huge circle still goes on the ring
    let acc = 0
    for (let j = start; j < k; j++) {
      const w = 2 * (rad[j] ?? 0) + 0.05
      const a = Math.PI / 2 - (2 * Math.PI * (acc + w / 2)) / Math.max(used, 1e-6)
      centers[j] = [Math.cos(a) * ringR, Math.sin(a) * ringR]
      acc += w
    }
    ringR += 2 * rMax + 0.1
  }
  let ext = 0
  gs.forEach((_, j) => {
    const [x, y] = centers[j] ?? [0, 0]
    ext = Math.max(ext, Math.hypot(x, y) + (rad[j] ?? 0))
  })
  const sc = 1 / Math.max(1, ext)
  // one colour per category, the same as the lens's SPACES footer and every answer view (D-061):
  // "Not in a space" grey, "Other" dim; fields (spec 19 §5 bubbles) keep their own order
  const colourOf = (key: number, j: number): number =>
    by === 'field' ? j % 12 : categoryColour(meta, by, key)
  gs.forEach((g, j) => {
    const [x0, y0] = centers[j] ?? [0, 0]
    const R = (rad[j] ?? 0.05) * sc
    const col = colourOf(g.key, j)
    const n = g.members.length
    g.members.forEach((i, m) => {
      let x: number
      let y: number
      let z = 0
      if (threeD) {
        // a filled ball: direction from the Fibonacci spiral, depth from a separate sequence (van der
        // Corput), so the radius does not follow the latitude (that pinched the top into a funnel)
        const rr = R * Math.cbrt(radicalInverse(m + 1))
        const yy = 1 - (2 * (m + 0.5)) / n
        const rho = Math.sqrt(Math.max(0, 1 - yy * yy))
        const phi = m * Math.PI * (3 - Math.sqrt(5))
        x = rr * rho * Math.cos(phi)
        y = rr * yy
        z = rr * rho * Math.sin(phi)
      } else {
        const rr = R * Math.sqrt((m + 0.5) / n)
        const a = m * 2.39996
        x = rr * Math.cos(a)
        y = rr * Math.sin(a)
      }
      put4(out.target, i * 4, x0 * sc + x, y0 * sc + y, z, 1)
      out.color[i] = col
      out.group[i] = j
    })
    out.anchors.push({
      key: `g${String(g.key)}`,
      g: j,
      label: g.label,
      x: x0 * sc + R * 0.8,
      y: y0 * sc + R * 0.8,
      z: 0,
      count: n,
      kind: 'group',
      ring: [x0 * sc, y0 * sc, 0, R, col],
    })
  })
  park(c, out)
  let unsorted = 0
  for (let i = 0; i < c.n; i++) if (c.layer[i] === LAYER.record && c.space[i] === NONE16) unsorted++
  // without spaces the groups are projects (grouping falls back): the sentence says so
  const byProject = by === 'space' && meta.spaces.length === 0 ? 1 : 0
  // the largest real group is the answer; "Not in a space" and "Other" never are (D-061)
  const hero = gs.find((g) => !isNeutral(meta, by === 'field' ? 'project' : by, g.key)) ?? gs[0]
  out.sentence = {
    k: gs.length,
    g: hero?.label ?? '',
    n: hero?.members.length ?? 0,
    u: unsorted,
    p: byProject,
  }
  return out
}

/** Folders (09 §5.8): one row per group, records along a shared time axis, the band rustles with
 *  activity; rows active in the last 14 days in colour, older ones grey. */
export function folders(c: Columns, meta: VizMeta, by: GroupBy): FormOut {
  const out = empty(c.n)
  // one row per folder once the record has folders (a merge then shows as two rows becoming one)
  const gs = groups(c, meta, (meta.folders?.length ?? 0) > 0 ? 'folder' : by, 24)
  // positions and activity use the robust range (stray dates sit at the edge)
  const [, r1] = robustTimeRange(c)
  const ax = recordAxis01(c) // positions over the whole record, quiet gaps broken short
  const rows = Math.max(1, gs.length)
  const rowH = Math.min(0.14, 1.8 / rows)
  gs.forEach((g, k) => {
    const y = 0.9 - (k + 0.5) * rowH
    let latest = -Infinity
    for (const i of g.members) latest = Math.max(latest, c.t[i] ?? 0)
    // active = entries in the last 14 days of the record (09 §5.8), measured from the robust end so one
    // stray future date does not grey out every row
    const active = r1 - Math.min(latest, r1) <= 14
    for (const i of g.members) {
      const x = -1.05 + 2.55 * ax.x((c.t[i] ?? 0) + dayJitter(i))
      const jy = Math.max(-0.45, Math.min(0.45, gauss(i) * 0.22)) * rowH
      put4(out.target, i * 4, x, y + jy, 0, 1)
      out.color[i] = active ? k % 12 : 17
      out.group[i] = k
    }
    out.anchors.push({
      key: `g${String(g.key)}`,
      g: k,
      label: g.label,
      x: -1.12,
      y,
      z: 0,
      count: g.members.length,
      kind: 'row',
    })
  })
  out.anchors.push(...monthTicks(meta, ax, (t) => -1.05 + 2.55 * ax.x(t), 0.9 - rows * rowH - 0.06))
  park(c, out)
  let inbox = 0
  for (let i = 0; i < c.n; i++) if (c.layer[i] === LAYER.record && c.folder[i] === NONE16) inbox++
  out.sentence = {
    f: new Set(Array.from(c.folder).filter((f) => f !== NONE16)).size,
    i: inbox,
    rows: gs.length,
  }
  return out
}
