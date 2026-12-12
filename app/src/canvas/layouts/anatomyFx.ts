// Anatomy polish of phase 6 (spec 16 §2.4, §2.5; only nodes by D-031, the original layout by D-033):
// the pure parts that the worker, the engine's shaders, the labels and the tests share — lobes and
// parts of the brain, the explosion offsets, the 31 spinal segments, the cut plane, the cross-fade of
// the levels of detail, the stream and firing paths and the tone curve. No GPU, no DOM.

export type V3 = [number, number, number]

/** The anatomical parts the explosion view pulls apart (16 §2.5) and hover names. */
export const PART = {
  none: 0,
  frontal: 1,
  parietal: 2,
  temporal: 3,
  occipital: 4,
  limbic: 5,
  cerebellum: 6,
  brainstem: 7,
  cord: 8,
  nerve: 9,
} as const

export const PART_NAME: Record<number, string> = {
  1: 'Frontal lobe',
  2: 'Parietal lobe',
  3: 'Temporal lobe',
  4: 'Occipital lobe',
  5: 'Cingulate and insula',
  6: 'Cerebellum',
  7: 'Brainstem',
  8: 'Spinal cord',
  9: 'Spinal nerve',
}

/** The lobe of an atlas cortex region by its name (Z-Anatomy names, assets/anatomy/anatomy.json). */
export function lobeOf(name: string): number {
  const n = name.toLowerCase()
  if (/cingulate|insula|circular sulcus|subcallosal|parahippocampal|collateral|lingula of/.test(n))
    return PART.limbic
  if (/occipitotemporal|fusiform/.test(n)) return PART.temporal
  if (/occipit|\bcuneus|lingual|calcarine|lunate|occipital pole/.test(n)) return PART.occipital
  if (/temporal|fusiform|occipitotemporal|lat_fis-post/.test(n)) return PART.temporal
  // the atlas's paracentral and central sulcus regions reach far forward: they go with the frontal lobe
  if (/paracentral sulcus|^central sulcus/.test(n)) return PART.frontal
  if (/parietal|postcentral|supramarginal|\bangular|precuneus|subparietal|jensen|paracentral/.test(n))
    return PART.parietal
  if (
    /frontal|precentral|orbital|rectus|olfactory|opercular|triangular|frontopolar|lat_fis-ant|central sulcus/.test(
      n,
    )
  )
    return PART.frontal
  return PART.limbic
}

/** Which way each part moves in the explosion view (old frame: anterior −x, up +y, left +z), and how
 *  far it moves sideways away from the midline (cortex lobes: the hemispheres part). One table: the
 *  shader's copy is generated from it (`EXPLODE_GLSL`), so labels, streams and points agree. */
export const EXPLODE_DIR: V3[] = [
  [0, 0, 0], // none
  [-0.95, 0.3, 0], // frontal
  [0.25, 0.97, 0], // parietal
  [-0.35, -0.94, 0], // temporal
  [0.97, 0.22, 0], // occipital
  [0, 0.15, 0], // limbic, insula: stays near the middle
  [0.65, -0.76, 0], // cerebellum
  [0.12, -0.55, 0], // brainstem
  [0.08, -1, 0], // cord
  [0.08, -1, 0], // nerves go with the cord
]
export const EXPLODE_SIDE = [0, 0.55, 0.55, 0.7, 0.55, 0.3, 0.25, 0, 0, 0]
/** How far a part moves at full explosion, in world units (the brain is about 2.3 units long). */
export const EXPLODE_DIST = 0.55

/** The explosion offset of a point of `part` on side `z` (its rest z) at explosion `k` ∈ [0, 1]. */
export function explodeOffset(part: number, z: number, k: number): V3 {
  const d = EXPLODE_DIR[part] ?? [0, 0, 0]
  const side = (EXPLODE_SIDE[part] ?? 0) * (z >= 0 ? 1 : -1)
  const s = EXPLODE_DIST * k
  return [d[0] * s, d[1] * s, (d[2] + side) * s]
}

/** One step of the explosion's spring (16 §2.5 "mit Feder"): Full overshoots a little, Calm not at
 *  all, Off jumps. Returns [position, velocity]. */
export function explodeSpring(
  x: number,
  v: number,
  goal: number,
  dt: number,
  motion: 'full' | 'calm' | 'off',
): [number, number] {
  if (motion === 'off') return [goal, 0]
  const k = 60
  const c = 2 * (motion === 'calm' ? 1 : 0.62) * Math.sqrt(k)
  const steps = 4
  const h = Math.min(Math.max(0, dt), 1 / 20) / steps
  let px = x
  let pv = v
  for (let i = 0; i < steps; i++) {
    pv += (-k * (px - goal) - c * pv) * h
    px += pv * h
  }
  if (Math.abs(px - goal) < 1e-4 && Math.abs(pv) < 1e-4) return [goal, 0]
  return [px, pv]
}

const f = (x: number): string => (Number.isInteger(x) ? `${String(x)}.0` : String(x))
/** GLSL of `explodeOffset` (the same table). */
export const EXPLODE_GLSL = `
const vec3 EXPLODE_DIR[10] = vec3[10](${EXPLODE_DIR.map((d) => `vec3(${d.map(f).join(', ')})`).join(', ')});
const float EXPLODE_SIDE[10] = float[10](${EXPLODE_SIDE.map(f).join(', ')});
vec3 explodeOffset(int part, float z, float k) {
  if (part <= 0 || part > 9) return vec3(0.0);
  float s = ${f(EXPLODE_DIST)} * k;
  return vec3(EXPLODE_DIR[part].xy * s, (EXPLODE_DIR[part].z + EXPLODE_SIDE[part] * (z >= 0.0 ? 1.0 : -1.0)) * s);
}`

// ---------------------------------------------------------------- the 31 spinal segments

/** The 31 segments of the spinal cord, top to bottom (8 cervical, 12 thoracic, 5 lumbar, 5 sacral,
 *  1 coccygeal), each with a pair of spinal nerves. */
export const SPINAL_SEGMENTS: string[] = [
  ...Array.from({ length: 8 }, (_, i) => `C${String(i + 1)}`),
  ...Array.from({ length: 12 }, (_, i) => `T${String(i + 1)}`),
  ...Array.from({ length: 5 }, (_, i) => `L${String(i + 1)}`),
  ...Array.from({ length: 5 }, (_, i) => `S${String(i + 1)}`),
  'Co1',
]
/** Where the regions of the cord begin on the layout's cord (u from the brainstem's top, 0, to the
 *  cord's tip, 1): the brainstem ends at 0.07; cervical, thoracic, lumbar, sacral, coccygeal follow,
 *  each with its share of the real cord's length (cervical enlargement around the arm roots). */
export const CORD_REGIONS: [number, number, number][] = [
  // [u from, u to, first segment index]
  [0.07, 0.16, 0],
  [0.16, 0.62, 8],
  [0.62, 0.8, 20],
  [0.8, 0.96, 25],
  [0.96, 1.0001, 30],
]
const REGION_COUNT = [8, 12, 5, 5, 1]

/** The spinal segment at cord position `u`, or −1 in the brainstem. */
export function segmentAt(u: number): number {
  for (let r = 0; r < CORD_REGIONS.length; r++) {
    const [a, b, first] = CORD_REGIONS[r] ?? [0, 0, 0]
    if (u >= a && u < b) {
      const n = REGION_COUNT[r] ?? 1
      return first + Math.min(n - 1, Math.floor(((u - a) / (b - a)) * n))
    }
  }
  return u >= 1 ? 30 : -1
}

/** The anatomical name of a nerve branch that leaves the cord at `u` (hover and click, 16 §2.5). */
export function nerveName(u: number, kind: 'arm' | 'leg' | 'trunk'): string {
  if (kind === 'arm') return 'Brachial plexus · C5–T1'
  if (kind === 'leg') return 'Sciatic nerve · L4–S3'
  const s = SPINAL_SEGMENTS[segmentAt(u)] ?? 'T1'
  return s.startsWith('T') ? `Intercostal nerve · ${s}` : `Spinal nerve · ${s}`
}

// ---------------------------------------------------------------- per-node data for the shader

/** Octahedral encoding of a unit normal into two bytes (0–255 each). */
export function octEncode(x: number, y: number, z: number): [number, number] {
  const l = Math.abs(x) + Math.abs(y) + Math.abs(z) || 1
  let u = x / l
  let v = y / l
  if (z < 0) {
    const ou = u
    u = (1 - Math.abs(v)) * (ou >= 0 ? 1 : -1)
    v = (1 - Math.abs(ou)) * (v >= 0 ? 1 : -1)
  }
  return [Math.round((u * 0.5 + 0.5) * 255), Math.round((v * 0.5 + 0.5) * 255)]
}

/** Inverse of `octEncode` (the shader does the same). */
export function octDecode(a: number, b: number): V3 {
  const u = (a / 255) * 2 - 1
  const v = (b / 255) * 2 - 1
  const z = 1 - Math.abs(u) - Math.abs(v)
  let x = u
  let y = v
  if (z < 0) {
    x = (1 - Math.abs(v)) * (u >= 0 ? 1 : -1)
    y = (1 - Math.abs(u)) * (v >= 0 ? 1 : -1)
  }
  const l = Math.hypot(x, y, z) || 1
  return [x / l, y / l, z / l]
}

/** Region code of a layout group for the hover lift: 1–199 crown regions, 200 the cord, 201–254
 *  the nerve branches, 0 none. */
export function regionCode(group: number): number {
  if (group < 1000) return 1 + (group % 199)
  if (group === 1000) return 200
  if (group < 2000) return 201 + ((group - 1001) % 54)
  return 0
}

/** The four bytes of a node for the shader: octahedral normal (0, 0 = no normal), part (low 4 bits)
 *  with the furrow depth (high 4 bits, 0 crest … 15 deep), region code. */
export function auxBytes(
  out: Uint8Array,
  i: number,
  n: V3 | null,
  part: number,
  cavity: number,
  region: number,
): void {
  const o = i * 4
  if (n === null) {
    out[o] = 0
    out[o + 1] = 0
  } else {
    const [a, b] = octEncode(n[0], n[1], n[2])
    // (0, 0) means "no normal": nudge a real normal that encodes there
    out[o] = a === 0 && b === 0 ? 1 : a
    out[o + 1] = b
  }
  out[o + 2] = (part & 15) | (Math.max(0, Math.min(15, Math.round(cavity * 15))) << 4)
  out[o + 3] = region & 255
}

// ---------------------------------------------------------------- cut plane

export type SectionAxis = 'off' | 'sagittal' | 'coronal' | 'axial'
export const SECTION_AXES: SectionAxis[] = ['off', 'sagittal', 'coronal', 'axial']

/** The cut plane (normal, offset) of an MRT-like section through the brain (16 §2.5): sagittal
 *  divides left from right (the left part goes), coronal front from back (the front goes), axial top
 *  from bottom (the top goes). `pos` ∈ [−1, 1] moves the plane across the brain's box. Points with
 *  dot(n, p) > d are cut away. */
export function sectionPlane(
  axis: SectionAxis,
  pos: number,
  box: { min: V3; max: V3 },
): [number, number, number, number] {
  const k = axis === 'sagittal' ? 2 : axis === 'coronal' ? 0 : 1
  // anterior is −x: the coronal cut removes the front, so its normal points to −x
  const sign = axis === 'coronal' ? -1 : 1
  const n: V3 = [k === 0 ? sign : 0, k === 1 ? sign : 0, k === 2 ? sign : 0]
  const lo = k === 0 ? box.min[0] : k === 1 ? box.min[1] : box.min[2]
  const hi = k === 0 ? box.max[0] : k === 1 ? box.max[1] : box.max[2]
  const at = (lo + hi) / 2 + Math.max(-1, Math.min(1, pos)) * ((hi - lo) / 2) * 0.92
  return [n[0], n[1], n[2], sign * at]
}

// ---------------------------------------------------------------- level-of-detail cross-fade

/** How long the cross-fade between the levels of detail runs, seconds (16 test 19: ≥ 150 ms). */
export const LOD_FADE = 0.35
/** Near when the camera is closer than this share of the form's start distance (with hysteresis). */
export const LOD_NEAR_ON = 0.55
export const LOD_NEAR_OFF = 0.65

/** The fine level's goal for a camera at `dist` (start view at `home`), given the current goal. */
export function lodGoal(dist: number, home: number, current: number): number {
  const r = dist / Math.max(1e-6, home)
  if (current >= 0.5) return r > LOD_NEAR_OFF ? 0 : 1
  return r < LOD_NEAR_ON ? 1 : 0
}

/** An S-curve from one goal to the next over a fixed time: never a jump (16 test 19). */
export class Fade {
  value: number
  private from: number
  private goal: number
  private t0 = -1e9
  constructor(
    v = 0,
    readonly seconds = LOD_FADE,
  ) {
    this.value = v
    this.from = v
    this.goal = v
  }
  set(goal: number, t: number, instant = false): void {
    if (instant) {
      this.value = goal
      this.from = goal
      this.goal = goal
      this.t0 = -1e9
      return
    }
    if (Math.abs(goal - this.goal) < 1e-6) return
    this.from = this.value
    this.goal = goal
    this.t0 = t
  }
  at(t: number): number {
    const u = Math.min(1, Math.max(0, (t - this.t0) / this.seconds))
    this.value = this.from + (this.goal - this.from) * u * u * (3 - 2 * u)
    return this.value
  }
  get target(): number {
    return this.goal
  }
}

// ---------------------------------------------------------------- weak hardware

/** Seconds the governor must sit at its lowest two levels in the anatomy before the fallback. */
export const WEAK_SECONDS = 6

/** One frame of the fallback rule (16 §2.4, test 20): `level` is the governor's level index (0 = Q0,
 *  1 = Q1). Weak = the governor had to go down to Q1 or Q0 and stayed there for `WEAK_SECONDS` in the
 *  anatomy. Once weak, it stays weak (the message comes once). */
export function weakStep(
  s: { since: number; weak: boolean },
  anatomyOn: boolean,
  level: number,
  t: number,
): { since: number; weak: boolean } {
  if (s.weak) return s
  if (!anatomyOn || level > 1) return { since: -1, weak: false }
  if (s.since < 0) return { since: t, weak: false }
  return { since: s.since, weak: t - s.since >= WEAK_SECONDS }
}

// ---------------------------------------------------------------- streams along the real paths

/** A polyline: x y z per point. */
export type Poly = Float32Array

export function polyLength(p: Poly): number {
  let l = 0
  for (let i = 3; i < p.length; i += 3)
    l += Math.hypot(
      (p[i] ?? 0) - (p[i - 3] ?? 0),
      (p[i + 1] ?? 0) - (p[i - 2] ?? 0),
      (p[i + 2] ?? 0) - (p[i - 1] ?? 0),
    )
  return l
}

/** The point at arc length `s` along `p` (clamped), written to `out`. */
export function polyAt(p: Poly, s: number, out: V3): V3 {
  let left = Math.max(0, s)
  for (let i = 3; i < p.length; i += 3) {
    const ax = p[i - 3] ?? 0
    const ay = p[i - 2] ?? 0
    const az = p[i - 1] ?? 0
    const bx = p[i] ?? 0
    const by = p[i + 1] ?? 0
    const bz = p[i + 2] ?? 0
    const l = Math.hypot(bx - ax, by - ay, bz - az)
    if (left <= l || i + 3 >= p.length) {
      const t = l > 0 ? Math.min(1, left / l) : 0
      out[0] = ax + (bx - ax) * t
      out[1] = ay + (by - ay) * t
      out[2] = az + (bz - az) * t
      return out
    }
    left -= l
  }
  out[0] = p[0] ?? 0
  out[1] = p[1] ?? 0
  out[2] = p[2] ?? 0
  return out
}

/** Distance from `q` to the polyline `p`. */
export function polyDistance(p: Poly, q: V3): number {
  let best = Infinity
  for (let i = 3; i < p.length; i += 3) {
    const ax = p[i - 3] ?? 0
    const ay = p[i - 2] ?? 0
    const az = p[i - 1] ?? 0
    const dx = (p[i] ?? 0) - ax
    const dy = (p[i + 1] ?? 0) - ay
    const dz = (p[i + 2] ?? 0) - az
    const ll = dx * dx + dy * dy + dz * dz
    const t =
      ll > 0 ? Math.max(0, Math.min(1, ((q[0] - ax) * dx + (q[1] - ay) * dy + (q[2] - az) * dz) / ll)) : 0
    best = Math.min(best, Math.hypot(q[0] - ax - dx * t, q[1] - ay - dy * t, q[2] - az - dz * t))
  }
  return best
}

/** A stream path: the polyline from its old end to its new end (time runs along it), its radius
 *  (how thick the nerve or cord is there) and its part (cord or nerve, for the explosion). */
export interface StreamPath {
  poly: Poly
  radius: number
  part: number
  /** relative activity: more entries, more and brighter stream particles */
  weight: number
  /** the layout group the path carries (1000 the cord, 1001 + k a branch) */
  g?: number
  /** where a branch leaves the cord (u of the cord) */
  rootU?: number
}

/** The rest of polyline `p` from the vertex nearest `q` to its end (x y z per point). */
export function polyFrom(p: Poly, q: V3): Float32Array {
  let best = Infinity
  let bi = 0
  for (let i = 0; i < p.length; i += 3) {
    const d = ((p[i] ?? 0) - q[0]) ** 2 + ((p[i + 1] ?? 0) - q[1]) ** 2 + ((p[i + 2] ?? 0) - q[2]) ** 2
    if (d < best) {
      best = d
      bi = i
    }
  }
  return p.slice(bi)
}

/** Join polylines end to start into one (x y z per point). */
export function polyJoin(...parts: Float32Array[]): Float32Array {
  const out = new Float32Array(parts.reduce((n, x) => n + x.length, 0))
  let o = 0
  for (const x of parts) {
    out.set(x, o)
    o += x.length
  }
  return out
}

/** Reverse a polyline (x y z per point). */
export function polyReverse(p: Float32Array): Float32Array {
  const out = new Float32Array(p.length)
  const n = p.length / 3
  for (let i = 0; i < n; i++) out.set(p.subarray(i * 3, i * 3 + 3), (n - 1 - i) * 3)
  return out
}

/** A deterministic number in [0, 1) for `i`. */
export function h01(i: number): number {
  const x = Math.sin(i * 12.9898 + 78.233) * 43758.5453
  return x - Math.floor(x)
}

/** Stream particles per path (16 §2.3 "Ströme entlang der echten Nervenbahnen"): each particle runs
 *  from the path's old end to its new end at its own speed, a little off the centre line but always
 *  inside the nerve (16 test 14: deviation ≤ the path's radius). Writes x y z brightness per particle
 *  into `out` and returns how many it wrote. */
export function streamPositions(
  paths: StreamPath[],
  t: number,
  out: Float32Array,
  perUnit = 18,
  partOut?: Uint8Array,
): number {
  let k = 0
  const p: V3 = [0, 0, 0]
  const cap = out.length / 4
  paths.forEach((path, pi) => {
    const len = polyLength(path.poly)
    const n = Math.max(2, Math.round(len * perUnit * Math.min(2, 0.4 + path.weight)))
    for (let j = 0; j < n && k < cap; j++) {
      const id = pi * 997 + j
      const speed = 0.22 + 0.18 * h01(id * 3 + 1) // world units per second
      const s = (((h01(id) * len + t * speed) % len) + len) % len
      polyAt(path.poly, s, p)
      // a fixed offset inside the nerve: at most 60 % of its radius
      const a = 2 * Math.PI * h01(id * 5 + 2)
      const r = path.radius * 0.6 * Math.sqrt(h01(id * 7 + 3))
      out[k * 4] = p[0] + Math.cos(a) * r
      out[k * 4 + 1] = p[1] + Math.sin(a) * r * 0.6
      out[k * 4 + 2] = p[2] + Math.sin(a) * r
      // brighter in the middle of their run, so a particle never pops in or out at an end
      const u = s / len
      out[k * 4 + 3] = Math.sin(Math.PI * u) * (0.55 + 0.45 * h01(id * 11 + 4))
      if (partOut !== undefined) partOut[k] = path.part
      k++
    }
  })
  return k
}

// ---------------------------------------------------------------- recall firing along the net

/** The brain's net of real paths (gyri, midline, folia, brainstem; boot/brain_paths.bin), as a tree:
 *  `parent[p]` is the path `p` starts on, at its point `parentPt[p]`. */
export interface PathNet {
  count: number
  first: Uint32Array
  n: Uint16Array
  parent: Int16Array
  parentPt: Uint16Array
  /** 8 floats per point (x y z · nx ny nz ·) */
  pts: Float32Array
}

/** The net point nearest to `q`: [path, point]. */
export function nearestOnNet(net: PathNet, q: V3): [number, number] {
  let best = Infinity
  let bp = 0
  let bj = 0
  for (let p = 0; p < net.count; p++) {
    const f0 = net.first[p] ?? 0
    for (let j = 0; j < (net.n[p] ?? 0); j++) {
      const o = (f0 + j) * 8
      const d =
        ((net.pts[o] ?? 0) - q[0]) ** 2 +
        ((net.pts[o + 1] ?? 0) - q[1]) ** 2 +
        ((net.pts[o + 2] ?? 0) - q[2]) ** 2
      if (d < best) {
        best = d
        bp = p
        bj = j
      }
    }
  }
  return [bp, bj]
}

/** Neighbours closer than this join the net's paths where they cross or meet (page units). */
export const NET_JOIN = 0.06

/** The net as a graph: consecutive points of a path, and points of different paths within
 *  `NET_JOIN` (where gyri meet), plus the tree's own joins. Made once per net. */
const graphs = new WeakMap<PathNet, { edges: Int32Array[]; total: number }>()
function graphOf(net: PathNet): { edges: Int32Array[]; total: number } {
  const have = graphs.get(net)
  if (have !== undefined) return have
  const total = net.pts.length / 8
  const adj: number[][] = Array.from({ length: total }, () => [])
  const link = (x: number, y: number): void => {
    if (x === y) return
    adj[x]?.push(y)
    adj[y]?.push(x)
  }
  for (let p = 0; p < net.count; p++) {
    const f0 = net.first[p] ?? 0
    for (let j = 1; j < (net.n[p] ?? 0); j++) link(f0 + j - 1, f0 + j)
    const par = net.parent[p] ?? -1
    if (par >= 0) link(f0, (net.first[par] ?? 0) + (net.parentPt[p] ?? 0))
  }
  const cell = NET_JOIN
  const grid = new Map<string, number[]>()
  const key = (x: number, y: number, z: number): string => `${String(x)},${String(y)},${String(z)}`
  for (let i = 0; i < total; i++) {
    const k = key(
      Math.floor((net.pts[i * 8] ?? 0) / cell),
      Math.floor((net.pts[i * 8 + 1] ?? 0) / cell),
      Math.floor((net.pts[i * 8 + 2] ?? 0) / cell),
    )
    const l = grid.get(k)
    if (l === undefined) grid.set(k, [i])
    else l.push(i)
  }
  for (let i = 0; i < total; i++) {
    const x = net.pts[i * 8] ?? 0
    const y = net.pts[i * 8 + 1] ?? 0
    const z = net.pts[i * 8 + 2] ?? 0
    const cx = Math.floor(x / cell)
    const cy = Math.floor(y / cell)
    const cz = Math.floor(z / cell)
    for (let dx = -1; dx <= 1; dx++)
      for (let dy = -1; dy <= 1; dy++)
        for (let dz = -1; dz <= 1; dz++)
          for (const j of grid.get(key(cx + dx, cy + dy, cz + dz)) ?? []) {
            if (j <= i) continue
            const d = Math.hypot(
              (net.pts[j * 8] ?? 0) - x,
              (net.pts[j * 8 + 1] ?? 0) - y,
              (net.pts[j * 8 + 2] ?? 0) - z,
            )
            if (d < NET_JOIN) link(i, j)
          }
  }
  const g = { edges: adj.map((l) => Int32Array.from(l)), total }
  graphs.set(net, g)
  return g
}

/** The route along the net from the point nearest `a` to the point nearest `b` (16 test 15): the
 *  shortest way along the paths (Dijkstra over the net's graph). World points, x y z each. */
export function netRoute(net: PathNet, a: V3, b: V3): Float32Array {
  const [pa, ja] = nearestOnNet(net, a)
  const [pb, jb] = nearestOnNet(net, b)
  const from = (net.first[pa] ?? 0) + ja
  const to = (net.first[pb] ?? 0) + jb
  const { edges, total } = graphOf(net)
  const dist = new Float64Array(total).fill(Infinity)
  const prev = new Int32Array(total).fill(-1)
  const done = new Uint8Array(total)
  dist[from] = 0
  // a binary heap of [distance, node]
  const heap: [number, number][] = [[0, from]]
  const pop = (): [number, number] | undefined => {
    const top = heap[0]
    const last = heap.pop()
    if (heap.length > 0 && last !== undefined) {
      heap[0] = last
      let i = 0
      for (;;) {
        const l = i * 2 + 1
        const r = l + 1
        let m = i
        if (l < heap.length && (heap[l]?.[0] ?? 0) < (heap[m]?.[0] ?? 0)) m = l
        if (r < heap.length && (heap[r]?.[0] ?? 0) < (heap[m]?.[0] ?? 0)) m = r
        if (m === i) break
        const t = heap[i] as [number, number]
        heap[i] = heap[m] as [number, number]
        heap[m] = t
        i = m
      }
    }
    return top
  }
  const push = (e: [number, number]): void => {
    heap.push(e)
    let i = heap.length - 1
    while (i > 0) {
      const p = (i - 1) >> 1
      if ((heap[p]?.[0] ?? 0) <= e[0]) break
      heap[i] = heap[p] as [number, number]
      i = p
    }
    heap[i] = e
  }
  for (let top = pop(); top !== undefined; top = pop()) {
    const u = top[1]
    if (done[u] === 1) continue
    done[u] = 1
    if (u === to) break
    for (const v of edges[u] ?? []) {
      const len = Math.hypot(
        (net.pts[v * 8] ?? 0) - (net.pts[u * 8] ?? 0),
        (net.pts[v * 8 + 1] ?? 0) - (net.pts[u * 8 + 1] ?? 0),
        (net.pts[v * 8 + 2] ?? 0) - (net.pts[u * 8 + 2] ?? 0),
      )
      // a long join of the tree (a path's start that does not sit on its parent) is a last resort
      const w = len > NET_JOIN ? len * 6 : len
      const d = (dist[u] ?? 0) + w
      if (d < (dist[v] ?? Infinity)) {
        dist[v] = d
        prev[v] = u
        push([d, v])
      }
    }
  }
  const chain: number[] = []
  for (let v = to; v >= 0; v = prev[v] ?? -1) {
    chain.push(v)
    if (v === from) break
  }
  chain.reverse()
  const out = new Float32Array(chain.length * 3)
  chain.forEach((v, i) => {
    out[i * 3] = net.pts[v * 8] ?? 0
    out[i * 3 + 1] = net.pts[v * 8 + 1] ?? 0
    out[i * 3 + 2] = net.pts[v * 8 + 2] ?? 0
  })
  return out
}

// ---------------------------------------------------------------- tone curve

/** Where the AgX-like shoulder starts (below it colours stay exact, 09 §1.13). */
export const TONE_KNEE = 0.6

/** AgX-like tone curve (16 §2.4): no channel ever clips — the brightest channel rolls off smoothly
 *  towards 1 with the hue kept, and very bright light turns towards white as film does. Below the
 *  knee nothing changes. CPU mirror of `TONE_GLSL`. */
export function toneAgx(c: V3): V3 {
  const m = Math.max(c[0], c[1], c[2])
  if (m <= TONE_KNEE) return [c[0], c[1], c[2]]
  const k = TONE_KNEE
  const mt = k + (1 - k) * (1 - Math.exp(-(m - k) / (1 - k)))
  const w = 0.6 * smooth01((m - 1) / 2)
  return [0, 1, 2].map((i) => {
    const hue = (c[i] ?? 0) / m
    return (hue * (1 - w) + w) * mt
  }) as V3
}
function smooth01(x: number): number {
  const t = Math.min(1, Math.max(0, x))
  return t * t * (3 - 2 * t)
}

export const TONE_GLSL = `
vec3 toneAgx(vec3 c) {
  float m = max(c.r, max(c.g, c.b));
  if (m <= ${f(TONE_KNEE)}) return c;
  float k = ${f(TONE_KNEE)};
  float mt = k + (1.0 - k) * (1.0 - exp(-(m - k) / (1.0 - k)));
  float w = 0.6 * smoothstep(0.0, 1.0, (m - 1.0) / 2.0);
  return (c / m * (1.0 - w) + w) * mt;
}`
