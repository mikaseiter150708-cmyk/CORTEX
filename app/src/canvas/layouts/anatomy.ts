// Anatomy (09 §5.1): the whole record as a brain of particles seen from the side (forehead left).
// Crown = derived knowledge (before notes exist: one point per conversation, §5.1.6) sampled in the
// cortex band of a procedural SDF brain; originals form brain stem, a long spinal cord and nerve trees
// shaped like a body. Deterministic for a given input (fixed seeds).
import { snoiseGrad } from '../engine/sim/noise'
import { LAYER, NONE16, type Columns, type VizMeta } from '../data/columns'
import { put4 } from './put4'
import { PATH_N, resamplePath } from '../engine/sim/paths'
import { orbitRow } from './flowPaths'

export const ANATOMY_GENERATOR = 1
/** particles whose anchor the shader moves (cord pendulum, branch sway), 09 §5.1.4 */
const PROCEDURAL = 1 << 6
/** the brightest few of the crown (Points FLAG.HUB): larger and brighter, they keep the brain alive */
export const HUB = 1 << 9
export const HUB_SHARE = 0.03
/** the cord's light against the crown's 1: the cortex stays the brightest mass (critic round 5 of the
 *  start film: the dense white trunk outshone the brain) */
export const CORD_ALPHA = 0.55

// ---------- deterministic randomness ----------
export function rng(seed: number): () => number {
  let a = seed >>> 0
  return () => {
    a = (a + 0x6d2b79f5) >>> 0
    let t = a
    t = Math.imul(t ^ (t >>> 15), t | 1)
    t ^= t + Math.imul(t ^ (t >>> 7), t | 61)
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296
  }
}

export function hash01(x: number): number {
  let h = x >>> 0
  h ^= h >>> 16
  h = Math.imul(h, 0x7feb352d)
  h ^= h >>> 15
  h = Math.imul(h, 0x846ca68b)
  h ^= h >>> 16
  return (h & 0x00ffffff) / 16777216
}

// ---------- SDF brain (09 §5.1.1) ----------
type V3 = [number, number, number]

function ellipsoid(px: number, py: number, pz: number, rx: number, ry: number, rz: number): number {
  const k0 = Math.hypot(px / rx, py / ry, pz / rz)
  const k1 = Math.hypot(px / (rx * rx), py / (ry * ry), pz / (rz * rz))
  return k1 === 0 ? -Math.min(rx, ry, rz) : (k0 * (k0 - 1)) / k1
}
function smin(a: number, b: number, k: number): number {
  const h = Math.max(k - Math.abs(a - b), 0) / k
  return Math.min(a, b) - h * h * k * 0.25
}
const smax = (a: number, b: number, k: number): number => -smin(-a, -b, k)
const ridged = (x: number, y: number, z: number): number => 1 - Math.abs(snoiseGrad(x, y, z)[3])

function hemi(x: number, y: number, z: number, s: number): number {
  return smin(
    ellipsoid(x - 0.0, y - 0.1, z - s * 0.36, 1.0, 0.7, 0.4),
    smin(
      ellipsoid(x + 0.55, y - 0.05, z - s * 0.34, 0.5, 0.55, 0.36),
      smin(
        ellipsoid(x - 0.62, y - 0.0, z - s * 0.33, 0.45, 0.52, 0.34),
        ellipsoid(x - 0.05, y + 0.38, z - s * 0.38, 0.62, 0.3, 0.3),
        0.18,
      ),
      0.2,
    ),
    0.22,
  )
}

function capsuleCurve(x: number, y: number, z: number, pts: V3[], r0: number, r1: number): number {
  let best = Infinity
  const n = pts.length - 1
  for (let i = 0; i < n; i++) {
    const a = pts[i] as V3
    const b = pts[i + 1] as V3
    const abx = b[0] - a[0]
    const aby = b[1] - a[1]
    const abz = b[2] - a[2]
    const t = Math.max(
      0,
      Math.min(
        1,
        ((x - a[0]) * abx + (y - a[1]) * aby + (z - a[2]) * abz) / (abx * abx + aby * aby + abz * abz),
      ),
    )
    const u = (i + t) / n
    const d = Math.hypot(x - a[0] - abx * t, y - a[1] - aby * t, z - a[2] - abz * t) - (r0 + (r1 - r0) * u)
    best = Math.min(best, d)
  }
  return best
}

const STEM: V3[] = [
  [0.3, -0.3, 0],
  [0.42, -0.7, 0],
  [0.46, -1.05, 0],
]

/** Signed distance of the brain at p (negative inside). */
export function brainSdf(x: number, y: number, z: number): number {
  const cer = smax(Math.min(hemi(x, y, z, 1), hemi(x, y, z, -1)), -(Math.abs(z) - 0.018), 0.02)
  const gyri = 0.035 * ridged(x * 5.5, y * 5.5, z * 5.5) + 0.012 * ridged(x * 13 + 7.1, y * 13, z * 13)
  // lateral (Sylvian) sulcus: a groove along a plane tilted 25° through (-0.15, -0.12)
  const tilt = (25 * Math.PI) / 180
  const dPlane = (y + 0.12) * Math.cos(tilt) - (x + 0.15) * Math.sin(tilt)
  const lateral = Math.max(0, Math.min(1, (0.55 - Math.abs(x + 0.05)) / 0.25))
  const sylvian = 0.05 * Math.exp(-(dPlane * dPlane) / 0.0016) * lateral
  const cerebellum = ellipsoid(x - 0.78, y + 0.52, z, 0.42, 0.26, 0.55) + 0.01 * Math.sin(y * 90)
  const stem = capsuleCurve(x, y, z, STEM, 0.15, 0.11)
  return smin(smin(cer - gyri + sylvian, cerebellum, 0.05), stem, 0.08)
}

// ---------- crown sampling: weighted sample elimination (Yuksel 2015) ----------
const BOX = { min: [-1.2, -1.2, -0.9] as V3, max: [1.2, 0.9, 0.9] as V3 }

/** Exactly `m` blue-noise points in the cortex band −0.12 ≤ sdf ≤ 0 (x, y, z, sdf per point). */
export function sampleCrown(m: number, seed = 0xc0c7e): Float32Array {
  const rand = rng(seed)
  const want = Math.max(m * 5, 64)
  const cand = new Float32Array(want * 4)
  let k = 0
  let tries = 0
  while (k < want && tries < want * 60) {
    tries++
    const x = BOX.min[0] + rand() * (BOX.max[0] - BOX.min[0])
    const y = BOX.min[1] + rand() * (BOX.max[1] - BOX.min[1])
    const z = BOX.min[2] + rand() * (BOX.max[2] - BOX.min[2])
    // the brain stem belongs to the originals, not to the crown
    if (y < -0.62 && x > 0.15 && x < 0.62 && Math.abs(z) < 0.2) continue
    const d = brainSdf(x, y, z)
    if (d <= 0 && d >= -0.12) {
      put4(cand, k * 4, x, y, z, d)
      k++
    }
  }
  const n = k
  if (n <= m) return cand.slice(0, n * 4)
  // band volume ≈ box volume × acceptance; r_max = 2 ∛(V / (4√2 m))
  const boxV = (BOX.max[0] - BOX.min[0]) * (BOX.max[1] - BOX.min[1]) * (BOX.max[2] - BOX.min[2])
  const v = (boxV * n) / tries
  const rmax = 2 * Math.cbrt(v / (4 * Math.SQRT2 * m))
  const r2 = 2 * rmax
  // uniform grid for neighbour queries
  const cell = r2
  const key = (x: number, y: number, z: number): number =>
    (Math.floor((x - BOX.min[0]) / cell) * 4096 + Math.floor((y - BOX.min[1]) / cell)) * 4096 +
    Math.floor((z - BOX.min[2]) / cell)
  const grid = new Map<number, number[]>()
  for (let i = 0; i < n; i++) {
    const kk = key(cand[i * 4] ?? 0, cand[i * 4 + 1] ?? 0, cand[i * 4 + 2] ?? 0)
    const list = grid.get(kk)
    if (list === undefined) grid.set(kk, [i])
    else list.push(i)
  }
  const neighbours = (i: number, f: (j: number, d: number) => void): void => {
    const x = cand[i * 4] ?? 0
    const y = cand[i * 4 + 1] ?? 0
    const z = cand[i * 4 + 2] ?? 0
    const cx = Math.floor((x - BOX.min[0]) / cell)
    const cy = Math.floor((y - BOX.min[1]) / cell)
    const cz = Math.floor((z - BOX.min[2]) / cell)
    for (let a = -1; a <= 1; a++)
      for (let b = -1; b <= 1; b++)
        for (let c = -1; c <= 1; c++) {
          const list = grid.get(((cx + a) * 4096 + (cy + b)) * 4096 + (cz + c))
          if (list === undefined) continue
          for (const j of list) {
            if (j === i) continue
            const d = Math.hypot(
              (cand[j * 4] ?? 0) - x,
              (cand[j * 4 + 1] ?? 0) - y,
              (cand[j * 4 + 2] ?? 0) - z,
            )
            if (d < r2) f(j, d)
          }
        }
  }
  const wfun = (d: number): number => Math.pow(1 - d / r2, 8)
  const w = new Float64Array(n)
  for (let i = 0; i < n; i++) neighbours(i, (_j, d) => (w[i] = (w[i] ?? 0) + wfun(d)))
  // max-heap on weight
  const heap = new Int32Array(n)
  const pos = new Int32Array(n)
  for (let i = 0; i < n; i++) {
    heap[i] = i
    pos[i] = i
  }
  const swap = (a: number, b: number): void => {
    const ia = heap[a] ?? 0
    const ib = heap[b] ?? 0
    heap[a] = ib
    heap[b] = ia
    pos[ib] = a
    pos[ia] = b
  }
  const wt = (h: number): number => w[heap[h] ?? 0] ?? 0
  const down = (h: number, size: number): void => {
    for (;;) {
      const l = 2 * h + 1
      const r = l + 1
      let big = h
      if (l < size && wt(l) > wt(big)) big = l
      if (r < size && wt(r) > wt(big)) big = r
      if (big === h) return
      swap(h, big)
      h = big
    }
  }
  const up = (h: number): void => {
    while (h > 0) {
      const p = (h - 1) >> 1
      if (wt(p) >= wt(h)) return
      swap(p, h)
      h = p
    }
  }
  for (let h = (n >> 1) - 1; h >= 0; h--) down(h, n)
  let size = n
  const removed = new Uint8Array(n)
  while (size > m) {
    const top = heap[0] ?? 0
    removed[top] = 1
    swap(0, size - 1)
    size--
    down(0, size)
    neighbours(top, (j, d) => {
      if (removed[j] === 1) return
      w[j] = (w[j] ?? 0) - wfun(d)
      const h = pos[j] ?? 0
      down(h, size)
      up(pos[j] ?? 0)
    })
  }
  const out = new Float32Array(m * 4)
  let o = 0
  for (let i = 0; i < n && o < m; i++) {
    if (removed[i] === 1) continue
    out.set(cand.subarray(i * 4, i * 4 + 4), o * 4)
    o++
  }
  return out
}

// ---------- spinal cord (09 §5.1.4) ----------
export const CORD: V3[] = [
  [0.4, -0.55, 0],
  [0.45, -1.05, 0],
  [0.42, -1.6, 0],
  [0.36, -2.2, 0],
  [0.38, -2.8, 0],
  [0.44, -3.4, 0],
  [0.4, -4.0, 0],
  [0.34, -4.6, 0],
]

/** Centripetal Catmull-Rom through the cord points; u ∈ [0, 1]. */
export function cordPoint(u: number): V3 {
  const pts = CORD
  const segs = pts.length - 1
  const f = Math.min(Math.max(u, 0), 1) * segs
  const i = Math.min(Math.floor(f), segs - 1)
  const t = f - i
  const p0 = pts[Math.max(0, i - 1)] as V3
  const p1 = pts[i] as V3
  const p2 = pts[i + 1] as V3
  const p3 = pts[Math.min(segs, i + 2)] as V3
  const out: V3 = [0, 0, 0]
  const t2 = t * t
  const t3 = t2 * t
  for (let a = 0; a < 3; a++) {
    out[a] =
      0.5 *
      (2 * (p1[a] ?? 0) +
        (-(p0[a] ?? 0) + (p2[a] ?? 0)) * t +
        (2 * (p0[a] ?? 0) - 5 * (p1[a] ?? 0) + 4 * (p2[a] ?? 0) - (p3[a] ?? 0)) * t2 +
        (-(p0[a] ?? 0) + 3 * (p1[a] ?? 0) - 3 * (p2[a] ?? 0) + (p3[a] ?? 0)) * t3)
  }
  return out
}

export const cordRadius = (u: number): number => 0.13 * Math.pow(1 - 0.75 * u, 1.2) + 0.012

// ---------- nerve trees (09 §5.1.4) ----------
interface Seg {
  a: V3
  b: V3
  depth: number
  len: number
  dist: number // path length from the root to `a`
  parent: number // index of the segment this one grows from (-1 = the root segment)
}

function rotate2(dx: number, dy: number, ang: number): [number, number] {
  const c = Math.cos(ang)
  const s = Math.sin(ang)
  return [dx * c - dy * s, dx * s + dy * c]
}

/** L-system-like tree in the screen plane with slight depth: depth 4, two children ±22–38°, ×0.68. */
function tree(root: V3, dir: [number, number], len: number, gravity: number, seed: number): Seg[] {
  const rand = rng(seed)
  const out: Seg[] = []
  const grow = (a: V3, d: [number, number], l: number, depth: number, dist: number, parent: number): void => {
    const b: V3 = [a[0] + d[0] * l, a[1] + d[1] * l, a[2] + (rand() - 0.5) * 0.12 * l]
    const me = out.length
    out.push({ a, b, depth, len: l, dist, parent })
    if (depth >= 4) return
    for (const sign of [-1, 1]) {
      const ang = (sign * ((22 + rand() * 16) * Math.PI)) / 180
      let nd = rotate2(d[0], d[1], ang)
      // bend toward the ground (arms fall down after the shoulder)
      nd = [nd[0], nd[1] - gravity]
      const nl = Math.hypot(nd[0], nd[1]) || 1
      grow(b, [nd[0] / nl, nd[1] / nl], l * 0.68, depth + 1, dist + l, me)
    }
  }
  grow(root, dir, len, 0, 0, -1)
  return out
}

/** Body slots: arms high on the cord, legs at the end, trunk branches in between (09 §5.1.4). */
export function branchSlot(k: number): { u: number; dir: [number, number]; len: number; gravity: number } {
  const side = k % 2 === 0 ? -1 : 1
  if (k < 2) return { u: 0.12, dir: [side * 0.96, -0.28], len: 0.8, gravity: 0.35 } // arms, length ≈ 2.2
  if (k < 4) return { u: 0.97, dir: [side * 0.22, -0.97], len: 0.94, gravity: 0.05 } // legs, length ≈ 2.6
  const j = Math.floor((k - 4) / 2)
  return { u: 0.3 + 0.1 * (j % 5), dir: [side * 0.99, -0.1], len: 0.26 + 0.06 * (j % 3), gravity: 0.1 } // trunk
}

// ---------- the layout ----------
export interface AnatomyResult {
  target: Float32Array
  color: Uint8Array
  size: Float32Array
  group: Uint32Array
  flags: Uint16Array
  anchors: {
    key: string
    label: string
    x: number
    y: number
    z: number
    count: number
    kind: 'region' | 'branch'
    g?: number
  }[]
  sentence: Record<string, number | string>
  crownCenter: V3
  /** the nerve branches as drawn (phase 6 polish: fibres, streams, names), one per branch source */
  branches?: {
    g: number
    u: number
    kind: 'arm' | 'leg' | 'trunk'
    segs: { a: V3; b: V3; depth: number }[]
  }[]
  /** per particle: the region (anchor `g`) whose label counts this original; 0xffffffff = none. The
   *  crown is laid out from conversations, but a region's label counts its entries, as Numbers and the
   *  lens do (D-119); the time window counts by this too */
  entryGroup?: Uint32Array
  /** Flow paths (engine/sim/paths.ts, D-115): per particle (path + 1, arc length of its place; 0 = none)
   *  and the paths (PATH_N points each): the cord from its tip up into the brainstem, each nerve branch
   *  from its root on the cord out to every tip, along its bends */
  flowP?: Float32Array
  paths?: Float32Array
}

/** Region key of a crown object: folder, else space, else project, else source (09 §5.1.3, §5.1.6). */
function regionOf(c: Columns, i: number): string {
  if (c.folder[i] !== NONE16) return `f${String(c.folder[i])}`
  if (c.space[i] !== NONE16) return `s${String(c.space[i])}`
  if (c.project[i] !== NONE16) return `p${String(c.project[i])}`
  return `src${String(c.source[i])}`
}

function regionLabel(meta: VizMeta, key: string): string {
  const n = Number(key.replace(/^\D+/, ''))
  // `src` before `s`: both start with s
  // crown groups are laid out from conversations; the source's branch below carries the plain source name
  // (the label counts entries since D-119: "Claude Code · no project 2", not "Claude Code chats 2")
  if (key.startsWith('src')) return `${sourceName(meta, n)} · no project`
  if (key.startsWith('s')) return meta.spaces[n]?.name ?? 'Space'
  if (key.startsWith('p')) return meta.projects[n]?.name ?? 'Project'
  // the snapshot names its folders since round 3 (before, no record carried one)
  return meta.folders?.[n]?.name ?? 'Folder'
}

const SOURCE_NAMES: Record<string, string> = {
  claude_code: 'Claude Code',
  claude_export: 'Claude.ai',
  chatgpt_export: 'ChatGPT',
  gemini_takeout: 'Gemini',
  quick_capture: 'Quick capture',
  markdown_vault: 'Notes',
  codex_cli: 'Codex CLI',
  gemini_cli: 'Gemini CLI',
  antigravity: 'Antigravity',
  windsurf: 'Windsurf',
  cursor: 'Cursor',
  apple_notes: 'Apple Notes',
  whatsapp: 'WhatsApp',
  kindle: 'Kindle',
  voice_memos: 'Voice memos',
}

/** A source's name as the person knows it; an importer the list does not know yet reads as words
 *  ("day_one" → "Day one"), never as its internal kind (critic round 3: "CODEX_CLI CHATS 2"). */
export function sourceName(meta: VizMeta, s: number): string {
  const k = meta.sources[s]?.kind ?? ''
  const known = SOURCE_NAMES[k]
  if (known !== undefined) return known
  const words = k.replace(/_/g, ' ').trim()
  return words === '' ? k : words.charAt(0).toUpperCase() + words.slice(1)
}

export function anatomy(
  c: Columns,
  meta: VizMeta,
  crownSamples: Float32Array,
  order: 'oldest' | 'newest' | 'size' = 'oldest',
): AnatomyResult {
  const n = c.n
  const target = new Float32Array(n * 4)
  const color = new Uint8Array(n)
  const size = new Float32Array(n)
  const group = new Uint32Array(n)
  const flags = new Uint16Array(n)
  const anchors: AnatomyResult['anchors'] = []
  const branches: NonNullable<AnatomyResult['branches']> = []

  // ----- crown: everything that is not an original -----
  const crown: number[] = []
  const records: number[] = []
  for (let i = 0; i < n; i++) (c.layer[i] === LAYER.record ? records : crown).push(i)

  // regions: groups ordered by name (no embeddings yet → by space/name, §5.1.3 step 1)
  const regions = new Map<string, number[]>()
  for (const i of crown) {
    const k = regionOf(c, i)
    const list = regions.get(k)
    if (list === undefined) regions.set(k, [i])
    else list.push(i)
  }
  const regionKeys = [...regions.keys()].sort((a, b) =>
    regionLabel(meta, a).localeCompare(regionLabel(meta, b)),
  )
  // samples sorted by angle around the brain centre, left hemisphere then right reversed (closed loop)
  const m = crownSamples.length / 4
  const sIdx = Array.from({ length: m }, (_, i) => i)
  const ang = (i: number): number =>
    Math.atan2((crownSamples[i * 4 + 1] ?? 0) - 0.05, crownSamples[i * 4] ?? 0)
  const left = sIdx.filter((i) => (crownSamples[i * 4 + 2] ?? 0) >= 0).sort((a, b) => ang(a) - ang(b))
  const right = sIdx.filter((i) => (crownSamples[i * 4 + 2] ?? 0) < 0).sort((a, b) => ang(b) - ang(a))
  const loop = [...left, ...right]
  // capacity: each region gets a contiguous run of samples proportional to its size (reserve spread)
  const totalCrown = Math.max(1, crown.length)
  let cursor = 0
  let cx = 0
  let cy = 0
  let cz = 0
  // the originals of each region, the number its label shows (the same count as Numbers, D-119)
  const regionIndex = new Map(regionKeys.map((k, ri) => [k, ri]))
  const entryGroup = new Uint32Array(n).fill(0xffffffff)
  const entries = new Array<number>(regionKeys.length).fill(0)
  for (const i of records) {
    const ri = regionIndex.get(regionOf(c, i))
    if (ri === undefined) continue
    entryGroup[i] = ri
    entries[ri] = (entries[ri] ?? 0) + 1
  }
  regionKeys.forEach((key, ri) => {
    const members = (regions.get(key) ?? []).sort((a, b) => (c.t[a] ?? 0) - (c.t[b] ?? 0))
    const span = Math.max(members.length, Math.round((members.length / totalCrown) * loop.length))
    let rx = 0
    let ry = 0
    let rz = 0
    // the label anchor: the surface point in the middle of the region's run (a large region's centroid
    // lies deep inside the brain; critic round 3: "ATLAS" sat in the middle of the brain)
    let mid: V3 = [0, 0, 0]
    members.forEach((i, k) => {
      const slot =
        loop[Math.min(loop.length - 1, cursor + Math.floor((k * span) / Math.max(1, members.length)))] ?? 0
      const x = crownSamples[slot * 4] ?? 0
      const y = crownSamples[slot * 4 + 1] ?? 0
      const z = crownSamples[slot * 4 + 2] ?? 0
      put4(target, i * 4, x, y, z, 1)
      if (k === Math.floor(members.length / 2)) mid = [x, y, z]
      color[i] = ri % 12
      size[i] = 1
      group[i] = ri
      rx += x
      ry += y
      rz += z
    })
    cursor += span
    const cnt = Math.max(1, members.length)
    cx += rx
    cy += ry
    cz += rz
    anchors.push({
      key,
      g: ri,
      label: regionLabel(meta, key),
      x: members.length > 0 ? mid[0] : rx / cnt,
      y: members.length > 0 ? mid[1] : ry / cnt,
      z: members.length > 0 ? mid[2] : rz / cnt,
      count: entries[ri] ?? 0,
      kind: 'region',
    })
  })
  const crownCenter: V3 =
    crown.length > 0 ? [cx / crown.length, cy / crown.length, cz / crown.length] : [0, 0.05, 0]
  // hubs: the top 3 % of the crown by links (then size) stand out, ×2.4 size and ×1.6 light, so the brain
  // keeps points of light after the start film has handed over (critic round 5: the end view was fog)
  const score = (i: number): number => (c.hub[i] ?? 0) * 65536 + (c.tokens[i] ?? 0) + hash01(i * 17 + 9)
  const ranked = [...crown].sort((a, b) => score(b) - score(a))
  for (const i of ranked.slice(0, Math.round(crown.length * HUB_SHARE))) {
    size[i] = 2.4
    target[i * 4 + 3] = 1.6
    flags[i] = HUB
  }

  // region labels sit at the outer edge of their region (09 §5.1.8), not on its points
  for (const an of anchors) {
    const dx = an.x - crownCenter[0]
    const dy = an.y - crownCenter[1]
    const dz = an.z - crownCenter[2]
    const l = Math.hypot(dx, dy, dz) || 1
    an.x += (dx / l) * 0.18
    an.y += (dy / l) * 0.18
    an.z += (dz / l) * 0.18
  }
  // ----- originals: stem/cord, or a branch per source -----
  const bySource = new Map<number, number[]>()
  for (const i of records) {
    const s = c.source[i] ?? 0
    const list = bySource.get(s)
    if (list === undefined) bySource.set(s, [i])
    else list.push(i)
  }
  const sortedT = records.map((i) => c.t[i] ?? 0).sort((a, b) => a - b)
  const youngCut = sortedT[Math.floor(sortedT.length * 0.65)] ?? Infinity
  const nRec = Math.max(1, records.length)
  const branchSources = [...bySource.entries()]
    .filter(([, l]) => l.length / nRec >= 0.02)
    .sort((a, b) => b[1].length - a[1].length)
    .map(([s]) => s)
  const inStem: number[] = []
  const inBranch = new Map<number, number[]>()
  for (const i of records) {
    const s = c.source[i] ?? 0
    if ((c.t[i] ?? 0) >= youngCut || !branchSources.includes(s)) inStem.push(i)
    else {
      const list = inBranch.get(s)
      if (list === undefined) inBranch.set(s, [i])
      else list.push(i)
    }
  }
  // stem and cord: u by time (oldest at the tip when order = oldest first)
  // (Size: by tokens, the largest at the top by the brainstem, 09 §5.1.5)
  if (order === 'size') inStem.sort((a, b) => (c.tokens[a] ?? 0) - (c.tokens[b] ?? 0))
  else inStem.sort((a, b) => (c.t[a] ?? 0) - (c.t[b] ?? 0))
  // flow paths: row 0 is the cord, tip (u = 1) up to the brainstem (u = 0); arc length by u from a
  // dense polyline, so a point's place on the path matches where it sits on the cord
  const flowP = new Float32Array(n * 2)
  const pathPts: number[][] = []
  const CORD_K = 256
  const cordPts: number[] = []
  const cordCum = new Float64Array(CORD_K)
  for (let j = 0; j < CORD_K; j++) {
    const p = cordPoint(1 - j / (CORD_K - 1))
    cordPts.push(p[0], p[1], p[2])
    if (j > 0)
      cordCum[j] =
        (cordCum[j - 1] ?? 0) +
        Math.hypot(
          p[0] - (cordPts[j * 3 - 3] ?? 0),
          p[1] - (cordPts[j * 3 - 2] ?? 0),
          p[2] - (cordPts[j * 3 - 1] ?? 0),
        )
  }
  pathPts.push(cordPts)
  const cordArc = (u: number): number => {
    const f = Math.min(Math.max(1 - u, 0), 1) * (CORD_K - 1)
    const j = Math.min(Math.floor(f), CORD_K - 2)
    return (cordCum[j] ?? 0) + ((cordCum[j + 1] ?? 0) - (cordCum[j] ?? 0)) * (f - j)
  }
  const ns = inStem.length
  inStem.forEach((i, k) => {
    const rank = ns <= 1 ? 0 : k / (ns - 1)
    const u = order === 'newest' ? rank : 1 - rank
    const p = cordPoint(u)
    const q = cordPoint(Math.min(1, u + 0.002))
    let tx = q[0] - p[0]
    let ty = q[1] - p[1]
    const tl = Math.hypot(tx, ty) || 1
    tx /= tl
    ty /= tl
    // frame: normal in the screen plane, binormal = z
    const theta = 2 * Math.PI * hash01(i * 2 + 1)
    const rho = cordRadius(u) * Math.sqrt(hash01(i * 2 + 7))
    const ox = Math.cos(theta) * rho
    const oz = Math.sin(theta) * rho
    put4(target, i * 4, p[0] - ty * ox, p[1] + tx * ox, p[2] + oz, CORD_ALPHA)
    color[i] = 12 // --text: the cord stays white
    flags[i] = PROCEDURAL
    flowP[i * 2] = 1
    flowP[i * 2 + 1] = cordArc(u)
    size[i] = 0.69 // 1.8 px of 2.6
    group[i] = 1000
  })
  // branches
  branchSources.forEach((s, k) => {
    const list = inBranch.get(s) ?? []
    if (list.length === 0) return
    const slot = branchSlot(k)
    const root = cordPoint(slot.u)
    const segs = tree(root, slot.dir, slot.len, slot.gravity, 0x5eed + s * 977)
    branches.push({
      g: 1001 + k,
      u: slot.u,
      kind: k < 2 ? 'arm' : k < 4 ? 'leg' : 'trunk',
      segs: segs.map((g) => ({ a: g.a, b: g.b, depth: g.depth })),
    })
    // slots along edges: weight = length × depth weight (stem denser than tips)
    const weights = segs.map((g) => g.len / (1 + 0.6 * g.depth))
    const wsum = weights.reduce((a, b) => a + b, 0)
    // one flow path per tip: root → … → tip along the branch's own segments
    const kids: number[][] = segs.map(() => [])
    segs.forEach((g, gi) => {
      if (g.parent >= 0) kids[g.parent]?.push(gi)
    })
    const leafPath = new Map<number, number>()
    segs.forEach((g, gi) => {
      if ((kids[gi]?.length ?? 0) > 0) return
      const chain: number[] = []
      for (let at = gi; at >= 0; at = segs[at]?.parent ?? -1) chain.unshift(at)
      const pts: number[] = []
      const first = segs[chain[0] ?? 0]
      if (first !== undefined) pts.push(...first.a)
      for (const ci of chain) {
        const sg = segs[ci]
        if (sg !== undefined) pts.push(...sg.b)
      }
      leafPath.set(gi, pathPts.length)
      pathPts.push(pts)
    })
    const slots: { p: V3; dist: number; depth: number; seg: number }[] = []
    const rand = rng(0xb7a9 + s)
    segs.forEach((g, gi) => {
      const cnt = Math.max(1, Math.round(((weights[gi] ?? 0) / wsum) * list.length * 1.02))
      const gap = g.depth >= 3 ? 1.6 : 1
      for (let j = 0; j < cnt; j++) {
        const t = Math.min(1, ((j + rand()) / cnt) * gap)
        if (t > 1) break
        const r = (0.02 - 0.004 * g.depth) * (rand() - 0.5) * 2
        slots.push({
          p: [
            g.a[0] + (g.b[0] - g.a[0]) * t + r,
            g.a[1] + (g.b[1] - g.a[1]) * t + r * 0.7,
            g.a[2] + (g.b[2] - g.a[2]) * t + r,
          ],
          dist: g.dist + g.len * t,
          depth: g.depth,
          seg: gi,
        })
      }
    })
    slots.sort((a, b) => a.dist - b.dist)
    // newer near the cord, older at the tips
    const recs = [...list].sort((a, b) => (c.t[b] ?? 0) - (c.t[a] ?? 0))
    recs.forEach((i, j) => {
      const sl = slots[Math.min(slots.length - 1, Math.floor((j * slots.length) / recs.length))]
      if (sl === undefined) return
      put4(target, i * 4, sl.p[0], sl.p[1], sl.p[2], 0.75)
      color[i] = 12
      flags[i] = PROCEDURAL
      size[i] = 0.54 // 1.4 px of 2.6
      // its comet runs out to one of the tips beyond its own segment (chosen per point, fixed)
      let at = sl.seg
      for (let d = 0; (kids[at]?.length ?? 0) > 0 && d < 8; d++) {
        const ks = kids[at] ?? []
        at = ks[Math.min(ks.length - 1, Math.floor(hash01(i * 13 + 5 + d * 7919) * ks.length))] ?? at
      }
      const pi = leafPath.get(at)
      if (pi !== undefined) {
        flowP[i * 2] = pi + 1
        flowP[i * 2 + 1] = sl.dist
      }
      group[i] = 1001 + k
    })
    // the label stands in the open space under the root's first fork, a little back towards the cord:
    // the root comes in above it, the fork's children leave down and away beyond it (critic round 4 of
    // the start film: a label sat on a root line in 16:9 and the root ran straight through it in 9:16);
    // a root that runs down (the legs) keeps its label on its outer side
    const tip = segs[0]
    const fork = tip?.b ?? root
    const across = Math.abs(slot.dir[1]) < 0.7
    anchors.push({
      key: `branch${String(s)}`,
      g: 1001 + k,
      label: sourceName(meta, s),
      x: across ? fork[0] - slot.dir[0] * 0.16 : fork[0] + (Math.sign(slot.dir[0]) || 1) * 0.42,
      y: across ? fork[1] - slot.dir[1] * 0.16 - 0.22 : fork[1],
      z: fork[2],
      // every original of the source, the newest on the cord too: "Claude Code 27" beside "27 originals
      // from 1 source", not 17 (D-119)
      count: bySource.get(s)?.length ?? list.length,
      kind: 'branch',
    })
  })

  const largest = anchors.filter((a) => a.kind === 'region').sort((a, b) => b.count - a.count)[0]
  return {
    target,
    color,
    size,
    group,
    flags,
    anchors,
    crownCenter,
    branches,
    entryGroup,
    flowP,
    paths: ((): Float32Array => {
      // the crown: its signals run around each hemisphere's centre on the cortex's own ellipsoid shell
      // (front, top, back), so they stay in the brain's outline
      const halves = [
        crown.filter((i) => (target[i * 4 + 2] ?? 0) >= 0),
        crown.filter((i) => (target[i * 4 + 2] ?? 0) < 0),
      ]
      const rows = halves.filter((h) => h.length >= 12)
      const out = new Float32Array((pathPts.length + rows.length) * PATH_N * 4)
      pathPts.forEach((p, r) => resamplePath(p, out, r))
      rows.forEach((h, k) => {
        const row = pathPts.length + k
        const lo = [Infinity, Infinity, Infinity]
        const hi = [-Infinity, -Infinity, -Infinity]
        for (const i of h)
          for (let a = 0; a < 3; a++) {
            const v = target[i * 4 + a] ?? 0
            lo[a] = Math.min(lo[a] ?? 0, v)
            hi[a] = Math.max(hi[a] ?? 0, v)
          }
        const ext = [0, 1, 2].map((a) => Math.max(1e-3, ((hi[a] ?? 0) - (lo[a] ?? 0)) / 2))
        const big = Math.max(...ext)
        orbitRow(
          out,
          row,
          [
            ((lo[0] ?? 0) + (hi[0] ?? 0)) / 2,
            ((lo[1] ?? 0) + (hi[1] ?? 0)) / 2,
            ((lo[2] ?? 0) + (hi[2] ?? 0)) / 2,
          ],
          [0, 0, 1],
          [(ext[0] ?? 1) / big, (ext[1] ?? 1) / big, 1],
        )
        for (const i of h) flowP[i * 2] = -(row + 1)
      })
      return out
    })(),
    sentence: {
      records: records.length,
      sources: bySource.size,
      region: largest?.label ?? '',
      regionCount: largest?.count ?? 0,
    },
  }
}
