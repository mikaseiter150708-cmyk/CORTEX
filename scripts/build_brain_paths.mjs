#!/usr/bin/env node
// The paths the start film writes its code along (spec 21 §6): contours of the TEMPLATE brain — the
// crests of the cerebral gyri, the midline, the folia of the cerebellum, the brainstem — derived once,
// offline, from the same atlas template as phase 2 (assets/anatomy, D-033). No record data goes in.
//
//   node scripts/build_brain_paths.mjs   →   app/src/boot/brain_paths.bin (≤ 300 KB)
//
// Every path is a run of Catmull-Rom control points at an even spacing along its arc (so the shader
// finds a character's place from its arc length without a search), stored as Float16: position and
// surface normal. What draws the brain from the side: each hemisphere's outline, the midline, the
// sulci (fundus lines) and gyri (crests) of the near hemisphere, the cerebellum's outline and folia as
// arcs, the brainstem's edges. The paths are ordered as the film grows them: from one seed on the near
// surface, each further path starts on a point of a path already drawn (Prim's order, weighted outward),
// and each carries its distance from the seed along the net, so the writing travels outward as a front
// (21 §2 act A: one connected net that grows from a point, not loose strokes).
//
// Frames: cortex and cerebellum paths are in the atlas frame (the page fits the atlas into the old
// brain's place, as the layout worker does); the brainstem paths follow the procedural cord of the
// anatomy layout (layouts/anatomy.ts CORD) and are already in the page's frame.
//
// File layout (little endian):
//   'CXBP' · u16 version 2 · u16 paths · u32 points · f32 spacing atlas · f32 spacing page
//   paths × { u32 first point · u16 count · u8 flags · u8 0 · i16 parent · u16 parent point ·
//             f32 distance from the seed along the net (atlas units) }
//   points × { f16 x y z · f16 nx ny nz }
//   flags: bit 0 page frame, bits 1–2 side (0 midline, 1 left z>0, 2 right z<0),
//          bits 4–6 kind (0 gyrus, 1 midline, 2 cerebellum, 3 brainstem, 4 outline, 5 sulcus)
import { readFileSync, writeFileSync } from 'node:fs'
import { dirname, join, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'

const root = resolve(dirname(fileURLToPath(import.meta.url)), '..')
const meta = JSON.parse(readFileSync(join(root, 'assets/anatomy/anatomy.json'), 'utf8'))
const buf = readFileSync(join(root, 'assets/anatomy/samples.bin'))
const ab = buf.buffer.slice(buf.byteOffset, buf.byteOffset + buf.byteLength)
const N = meta.samples.count
const P = new Float32Array(ab, 0, N * 3)
const NRM = new Int8Array(ab, N * 12, N * 4)
const REG = new Uint16Array(ab, N * 16, N)
const set = (g) => meta.samples.sets.find((s) => s.group === g)

const DA = 0.035 // control point spacing in the atlas frame
const DP = 0.024 // … in the page frame (the atlas is scaled by ≈ 0.68 into the old brain's place)
const MAX_LEN = 0.8 // longest path in atlas units (≈ 45 characters at the film's 9 px)
const MIN_LEN = 0.26

const v3 = (i) => [P[i * 3], P[i * 3 + 1], P[i * 3 + 2]]
const n3 = (i) => [NRM[i * 4] / 127, NRM[i * 4 + 1] / 127, NRM[i * 4 + 2] / 127]
const sub = (a, b) => [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
const add = (a, b) => [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
const mul = (a, s) => [a[0] * s, a[1] * s, a[2] * s]
const dot = (a, b) => a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
const len = (a) => Math.hypot(a[0], a[1], a[2])
const norm = (a) => {
  const l = len(a) || 1
  return [a[0] / l, a[1] / l, a[2] / l]
}

/** Principal axis of a point set (power iteration on the covariance). */
function principal(pts) {
  const m = pts.reduce((s, p) => add(s, p), [0, 0, 0]).map((x) => x / pts.length)
  const c = [0, 0, 0, 0, 0, 0, 0, 0, 0]
  for (const p of pts) {
    const d = sub(p, m)
    for (let i = 0; i < 3; i++) for (let j = 0; j < 3; j++) c[i * 3 + j] += d[i] * d[j]
  }
  let v = [1, 0.3, 0.2]
  for (let k = 0; k < 40; k++) {
    v = norm([
      c[0] * v[0] + c[1] * v[1] + c[2] * v[2],
      c[3] * v[0] + c[4] * v[1] + c[5] * v[2],
      c[6] * v[0] + c[7] * v[1] + c[8] * v[2],
    ])
  }
  return { mean: m, axis: v }
}

/** Smooth a polyline (pos + normal pairs) with a 3-tap filter, ends kept. */
function smooth(line, passes = 2) {
  let l = line
  for (let k = 0; k < passes; k++)
    l = l.map((q, i) =>
      i === 0 || i === l.length - 1
        ? q
        : {
            p: mul(add(add(l[i - 1].p, mul(q.p, 2)), l[i + 1].p), 0.25),
            n: norm(add(add(l[i - 1].n, mul(q.n, 2)), l[i + 1].n)),
          },
    )
  return l
}

/** Even spacing `d` along the arc (linear between the given points). */
function resample(line, d) {
  const out = [line[0]]
  let carry = 0
  for (let i = 1; i < line.length; i++) {
    const a = line[i - 1]
    const b = line[i]
    const seg = len(sub(b.p, a.p))
    let t = d - carry
    while (t <= seg) {
      const u = t / seg
      out.push({ p: add(a.p, mul(sub(b.p, a.p), u)), n: norm(add(mul(a.n, 1 - u), mul(b.n, u))) })
      t += d
    }
    carry = seg - (t - d)
  }
  return out
}

const arcLen = (line) => {
  let s = 0
  for (let i = 1; i < line.length; i++) s += len(sub(line[i].p, line[i - 1].p))
  return s
}

/** Split a resampled line into pieces of at most `max` (equal parts), dropping pieces under `min`. */
function split(line, d, max, min) {
  const L = (line.length - 1) * d
  if (L < min) return []
  const parts = Math.ceil(L / max)
  const per = Math.floor((line.length - 1) / parts)
  const out = []
  for (let k = 0; k < parts; k++) out.push(line.slice(k * per, k === parts - 1 ? line.length : (k + 1) * per + 1))
  return out.filter((l) => (l.length - 1) * d >= min)
}


// The film looks at the left hemisphere (z > 0) from the side: what draws the brain there are its
// outline, the midline, the sulci and the gyri of that side, the cerebellum's outline and folia, the
// brainstem. The right hemisphere gets its outline and midline only (it shows faintly through).
const cx = set('cortex')
const regionName = (i) => meta.regions[REG[i]]?.name ?? ''
const regionSide = (i) => meta.regions[REG[i]]?.side ?? 'm'

/** A line along a point set's principal axis: per bin the points that stand out (crest) or lie deepest
 *  (fundus) along the set's own mean normal. */
function axisLine(idx, mode) {
  const pts = idx.map(v3)
  const { mean, axis } = principal(pts)
  const nAvg = norm(idx.map(n3).reduce((s, n) => add(s, n), [0, 0, 0]))
  let lo = Infinity
  let hi = -Infinity
  const t = pts.map((p) => {
    const v = dot(sub(p, mean), axis)
    lo = Math.min(lo, v)
    hi = Math.max(hi, v)
    return v
  })
  const bins = Math.max(4, Math.round((hi - lo) / 0.06))
  const groups = Array.from({ length: bins }, () => [])
  t.forEach((v, k) => {
    groups[Math.min(bins - 1, Math.floor(((v - lo) / (hi - lo + 1e-9)) * bins))].push(k)
  })
  const line = []
  for (const g of groups) {
    if (g.length < 6) continue
    const h = (k) => dot(sub(pts[k], mean), nAvg)
    g.sort((a, b) => (mode === 'crest' ? h(b) - h(a) : h(a) - h(b)))
    const top = g.slice(0, Math.max(3, Math.ceil(g.length * 0.15)))
    const p = mul(top.reduce((s, k) => add(s, pts[k]), [0, 0, 0]), 1 / top.length)
    const n = norm(top.reduce((s, k) => add(s, n3(idx[k])), [0, 0, 0]))
    line.push({ p, n })
  }
  return line
}

/** The outline of a point set seen from the side (+z): per angle around its centre in x–y the
 *  farthest point, as a closed loop starting at angle `start`. */
function outline(idx, bins, start) {
  const pts = idx.map(v3)
  const c = mul(pts.reduce((s, p) => add(s, p), [0, 0, 0]), 1 / pts.length)
  const best = new Array(bins).fill(-1)
  const far = new Array(bins).fill(-1)
  pts.forEach((p, k) => {
    let a = Math.atan2(p[1] - c[1], p[0] - c[0]) - start
    a = ((a % (2 * Math.PI)) + 2 * Math.PI) % (2 * Math.PI)
    const b = Math.min(bins - 1, Math.floor((a / (2 * Math.PI)) * bins))
    const r = Math.hypot(p[0] - c[0], p[1] - c[1])
    if (r > far[b]) {
      far[b] = r
      best[b] = k
    }
  })
  const line = []
  for (const k of best) if (k >= 0) line.push({ p: pts[k], n: norm(add(n3(idx[k]), [0, 0, 0.5])) })
  return line
}

const paths = [] // { pts: [{p, n}], frame, side, kind, key }
const push = (line, side, kind, max = MAX_LEN, min = MIN_LEN, d = DA, frame = 0) => {
  if (line.length < 3) return
  for (const part of split(resample(smooth(line, 2), d), d, max, min)) paths.push({ pts: part, frame, side, kind })
}

// ---------- the outline of each hemisphere (the sagittal silhouette) ----------
for (const sgn of [1, -1]) {
  const idx = []
  for (let i = cx.start; i < cx.start + cx.count; i += 2) if (P[i * 3 + 2] * sgn > 0.05) idx.push(i)
  // a closed loop, opened at the bottom of the temporal lobe; two smoothing passes keep its shape
  const loop = outline(idx, 140, -Math.PI / 2)
  push(loop, sgn > 0 ? 1 : 2, 4, MAX_LEN, MIN_LEN)
}

// ---------- the midline: upper margin of each hemisphere along the interhemispheric fissure ----------
for (const sgn of [1, -1]) {
  const cand = []
  for (let i = cx.start; i < cx.start + cx.count; i++) {
    const z = P[i * 3 + 2] * sgn
    if (z > 0 && z < 0.16) cand.push(i)
  }
  const B = 46
  const line = []
  for (let b = 0; b < B; b++) {
    const x0 = -1.5 + (3.0 * b) / B
    const x1 = x0 + 3.0 / B
    let best = -1
    for (const i of cand) {
      const x = P[i * 3]
      if (x < x0 || x >= x1) continue
      if (best < 0 || P[i * 3 + 1] > P[best * 3 + 1]) best = i
    }
    if (best >= 0 && P[best * 3 + 1] > 0.05) line.push({ p: v3(best), n: norm(add(n3(best), [0, 0.6, 0])) })
  }
  push(line, sgn > 0 ? 1 : 2, 1)
}

// ---------- sulci (fundus lines) and gyri (crests) of the near hemisphere ----------
const byRegion = new Map()
for (let i = cx.start; i < cx.start + cx.count; i++) {
  if (regionSide(i) !== 'l') continue
  const key = regionName(i)
  if (!byRegion.has(key)) byRegion.set(key, [])
  byRegion.get(key).push(i)
}
for (const [name, idx] of [...byRegion.entries()].sort((a, b) => (a[0] < b[0] ? -1 : 1))) {
  if (idx.length < 80) continue
  const sulcus = /sulc|fis/i.test(name) && !/gyr/i.test(name)
  // the medial face is hidden from the side: only regions with a lateral (z > 0) mean normal
  const nz = idx.reduce((s, i) => s + NRM[i * 4 + 2] / 127, 0) / idx.length
  if (nz < -0.15) continue
  push(axisLine(idx, sulcus ? 'fundus' : 'crest'), 1, sulcus ? 5 : 0)
}

// ---------- the cerebellum: no paths of its own ----------
// The app's end view shows the cerebellum only as faint nodes under the crown, the template brain of
// acts B-D too: a drawn cerebellum loop in act A was a third anatomy (critic round 4). Its nodes stay in
// the template; act A draws the cortex, the midline and the trunk.

// ---------- brainstem and the top of the cord, on the anatomy layout's procedural cord ----------
{
  const CORD = [
    [0.4, -0.55, 0],
    [0.45, -1.05, 0],
    [0.42, -1.6, 0],
    [0.36, -2.2, 0],
    [0.38, -2.8, 0],
    [0.44, -3.4, 0],
    [0.4, -4.0, 0],
    [0.34, -4.6, 0],
  ]
  const cord = (u) => {
    const segs = CORD.length - 1
    const f = Math.min(Math.max(u, 0), 1) * segs
    const i = Math.min(Math.floor(f), segs - 1)
    const t = f - i
    const q = (k) => CORD[Math.max(0, Math.min(segs, k))]
    const [p0, p1, p2, p3] = [q(i - 1), q(i), q(i + 1), q(i + 2)]
    return [0, 1, 2].map(
      (a) =>
        0.5 *
        (2 * p1[a] +
          (-p0[a] + p2[a]) * t +
          (2 * p0[a] - 5 * p1[a] + 4 * p2[a] - p3[a]) * t * t +
          (-p0[a] + 3 * p1[a] - 3 * p2[a] + p3[a]) * t * t * t),
    )
  }
  const radius = (u) => 0.13 * Math.pow(1 - 0.75 * u, 1.2) + 0.012
  // the trunk as the app's end view shows it: the cord from the brainstem down past the bottom edge, as
  // wide as the cord, written by four strands that wind slowly round it like the fibres of a nerve (a
  // braid, not rails; critic round 3: two straight rails; round 4: a 1-px line ending in mid-air — one
  // anatomy, the end view's head, trunk and root origin from act A on)
  const U0 = 0.02
  const U1 = 0.72
  for (let strand = 0; strand < 4; strand++) {
    const line = []
    for (let s = 0; s <= 160; s++) {
      const u = U0 + ((U1 - U0) * s) / 160
      const p = cord(u)
      const q = cord(u + 0.002)
      const tl = Math.hypot(q[0] - p[0], q[1] - p[1]) || 1
      const tx = (q[0] - p[0]) / tl
      const ty = (q[1] - p[1]) / tl
      const th = (strand * Math.PI) / 2 + 0.6 * Math.PI * (s / 160)
      const r = radius(u) * 0.85
      const ox = Math.cos(th) * r
      const oz = Math.sin(th) * r
      line.push({ p: [p[0] - ty * ox, p[1] + tx * ox, p[2] + oz], n: norm([-ty * Math.cos(th), tx * Math.cos(th), Math.sin(th)]) })
    }
    for (const part of split(resample(line, DP), DP, MAX_LEN * 0.7, MIN_LEN * 0.6))
      paths.push({ pts: part, frame: 1, side: 1, kind: 3 })
  }
}

// ---------- growth: Prim's order from one seed on the near side ----------
// every page-frame path is mapped to the atlas frame for the distance tests with the fit the layout
// worker uses (approximately: same scale, same centre); only the order depends on it
const cortexMid = (() => {
  let lo = [Infinity, Infinity, Infinity]
  let hi = [-Infinity, -Infinity, -Infinity]
  for (let i = cx.start; i < cx.start + cx.count; i++) {
    const p = v3(i)
    lo = lo.map((v, k) => Math.min(v, p[k]))
    hi = hi.map((v, k) => Math.max(v, p[k]))
  }
  return { lo, hi, mid: lo.map((v, k) => (v + hi[k]) / 2) }
})()
const FIT_S = 2.32 / (cortexMid.hi[0] - cortexMid.lo[0])
const toAtlas = (p) => [
  cortexMid.mid[0] + (p[0] - 0.0) / FIT_S,
  cortexMid.mid[1] + (p[1] + 0.12) / FIT_S,
  cortexMid.mid[2] + p[2] / FIT_S,
]
const atlasPts = (path) => path.pts.map((q) => (path.frame === 1 ? toAtlas(q.p) : q.p))
const spacingAtlas = (path) => (path.frame === 1 ? DP / FIT_S : DA)

// the seed: the near surface point closest to the brain's centre as seen from the side (where the
// wordmark stands before the first line leaves it)
let seed = null
{
  let bd = Infinity
  for (let i = cx.start; i < cx.start + cx.count; i += 3) {
    if (P[i * 3 + 2] < 0.3 || NRM[i * 4 + 2] < 60) continue
    const d = Math.hypot(P[i * 3] - cortexMid.mid[0], P[i * 3 + 1] - cortexMid.mid[1])
    if (d < bd) {
      bd = d
      seed = v3(i)
    }
  }
}

const order = [] // { path, parent, parentPt, reversed, dist, gap }
const grown = [{ pi: -1, j: 0, at: seed, dist: 0 }]
const left = new Set(paths.map((_, k) => k))
const best = new Map() // path k → { d, g, end }
const consider = (k, from) => {
  const a = atlasPts(paths[k])
  const e0 = a[0]
  const e1 = a[a.length - 1]
  let b = best.get(k) ?? { d: Infinity }
  for (const g of from) {
    const d0 = len(sub(e0, g.at))
    const d1 = len(sub(e1, g.at))
    // growth runs outward: a path is reached through the point nearest along the net, weighted by how
    // far that point already is from the seed (no long jumps back to the centre)
    const w0 = d0 + 0.08 * g.dist
    const w1 = d1 + 0.08 * g.dist
    if (w0 < b.w || b.w === undefined) b = { d: d0, w: w0, g, end: 0 }
    if (w1 < b.w) b = { d: d1, w: w1, g, end: 1 }
  }
  best.set(k, b)
}
for (const k of left) consider(k, grown)
while (left.size > 0) {
  let pick = -1
  let bw = Infinity
  for (const k of left) {
    const b = best.get(k)
    if (b.w < bw) {
      bw = b.w
      pick = k
    }
  }
  left.delete(pick)
  const b = best.get(pick)
  const pa = paths[pick]
  const rev = b.end === 1
  const oi = order.length
  const own = rev ? [...pa.pts].reverse() : pa.pts
  let pts = own
  if (b.g.pi >= 0) {
    const parentOrder = order[b.g.pi]
    const first = parentOrder.path.frame === pa.frame ? parentOrder.path.pts[b.g.j] : null
    if (first !== null && b.d > 0.01) pts = [first, ...own]
  } else if (pa.frame === 0 && b.d > 0.01) pts = [{ p: seed, n: own[0].n }, ...own]
  const dist = b.g.dist + b.d
  order.push({ path: { ...pa, pts }, parent: b.g.pi, parentPt: b.g.j, reversed: false, gap: b.d, dist })
  const sp = spacingAtlas(pa)
  const fresh = (pa.frame === 1 ? pts.map((q) => toAtlas(q.p)) : pts.map((q) => q.p)).map((at, j) => ({
    pi: oi,
    j,
    at,
    dist: dist + j * sp,
  }))
  grown.push(...fresh)
  for (const k of left) consider(k, fresh)
}

// ---------- write ----------
const totalPts = order.reduce((s, o) => s + o.path.pts.length, 0)
const head = 4 + 2 + 2 + 4 + 4 + 4
const out = Buffer.alloc(head + order.length * 16 + totalPts * 12)
out.write('CXBP', 0, 'ascii')
out.writeUInt16LE(2, 4)
out.writeUInt16LE(order.length, 6)
out.writeUInt32LE(totalPts, 8)
out.writeFloatLE(DA, 12)
out.writeFloatLE(DP, 16)
const f16 = (x) => {
  const f = new Float32Array([x])
  const u = new Uint32Array(f.buffer)[0]
  const sign = (u >> 16) & 0x8000
  let e = ((u >> 23) & 0xff) - 127 + 15
  let m = u & 0x7fffff
  if (e <= 0) return sign
  if (e >= 31) return sign | 0x7c00
  m += 0x1000
  if (m & 0x800000) {
    m = 0
    e += 1
  }
  return sign | (e << 10) | (m >> 13)
}
let o = head
let first = 0
for (const it of order) {
  const pa = it.path
  const pts = it.reversed ? [...pa.pts].reverse() : pa.pts
  it.pts = pts
  out.writeUInt32LE(first, o)
  out.writeUInt16LE(pts.length, o + 4)
  out.writeUInt8((pa.frame & 1) | ((pa.side & 3) << 1) | (pa.spoke ? 8 : 0) | ((pa.kind & 7) << 4), o + 6)
  out.writeInt16LE(it.parent, o + 8)
  out.writeUInt16LE(it.parentPt, o + 10)
  out.writeFloatLE(it.dist, o + 12)
  o += 16
  first += pts.length
}
for (const it of order) {
  for (const q of it.pts) {
    for (const v of [...q.p, ...q.n]) {
      out.writeUInt16LE(f16(v), o)
      o += 2
    }
  }
}
const file = join(root, 'app/src/boot/brain_paths.bin')
writeFileSync(file, out)
const kinds = [0, 0, 0, 0, 0, 0]
for (const it of order) kinds[it.path.kind]++
console.log(
  JSON.stringify({
    paths: order.length,
    points: totalPts,
    bytes: out.length,
    gyri: kinds[0],
    midline: kinds[1],
    cerebellum: kinds[2],
    brainstem: kinds[3],
    outline: kinds[4],
    sulci: kinds[5],
    maxDist: Math.max(...order.map((it) => it.dist)).toFixed(2),
    seed: seed.map((v) => v.toFixed(2)).join(","),
    mid: cortexMid.mid.map((v) => v.toFixed(2)).join(","),
    longest: Math.max(...order.map((it) => arcLen(it.pts))).toFixed(2),
    gaps: order.filter((it) => it.gap > 0.15).length,
    maxGap: Math.max(...order.map((it) => it.gap ?? 0)).toFixed(2),
  }),
)
