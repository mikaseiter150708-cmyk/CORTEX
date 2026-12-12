// Layouts of the five Range views (spec 19 §2) in the worker: pure functions of the columns, the field
// column joined from `records.bin`, and what the service read for the view. Every record particle gets a
// place (or is parked, alpha 0); the lines, boxes and marks go back as an overlay in world space.
import { LAYER, NONE16, type Columns, type VizMeta } from '../data/columns'
import { hash01 } from '../layouts/anatomy'
import type { Anchor, FormOut } from '../layouts/forms'
import { put4 } from '../layouts/put4'
import {
  fieldColor,
  type BridgeData,
  type LineageData,
  type RangeName,
  type RangeOverlay,
  type RangeParams,
  type TransferData,
} from './names'

const DAY = 86_400_000
const MONTHS = ['Jan', 'Feb', 'Mar', 'Apr', 'May', 'Jun', 'Jul', 'Aug', 'Sep', 'Oct', 'Nov', 'Dec']

export interface RangeOut extends FormOut {
  overlay: RangeOverlay
}

/** The field column of the canvas: `field[i]` = strongest field id of particle i (0: none). */
export interface FieldColumn {
  field: Uint8Array
  second: Uint8Array
}

/** Join `records.bin` (sorted by `num`) to the particles by their reference (`cols.ref` = num). */
export function joinFields(c: Columns, bin: ArrayBuffer | null): FieldColumn {
  const field = new Uint8Array(c.n)
  const second = new Uint8Array(c.n)
  if (bin === null || bin.byteLength < 8) return { field, second }
  const dv = new DataView(bin)
  const m = Math.floor(bin.byteLength / 8)
  for (let i = 0; i < c.n; i++) {
    if (c.layer[i] !== LAYER.record) continue
    const num = c.ref[i] ?? -1
    let lo = 0
    let hi = m - 1
    while (lo <= hi) {
      const mid = (lo + hi) >> 1
      const v = dv.getUint32(mid * 8, true)
      if (v === num) {
        field[i] = dv.getUint8(mid * 8 + 4)
        second[i] = dv.getUint8(mid * 8 + 6)
        break
      }
      if (v < num) lo = mid + 1
      else hi = mid - 1
    }
  }
  return { field, second }
}

function empty(n: number): RangeOut {
  return {
    target: new Float32Array(n * 4),
    color: new Uint8Array(n),
    size: new Float32Array(n).fill(1),
    group: new Uint32Array(n),
    anchors: [],
    sentence: {},
    overlay: { paths: [], rects: [], dots: [] },
  }
}

/** Every particle without a place here is parked (alpha 0) where it is. */
function parkAll(out: RangeOut, n: number): void {
  for (let i = 0; i < n; i++) {
    put4(out.target, i * 4, 0, 0, 0, 0)
    out.size[i] = 0.4
  }
}

/** Frame points: a few particles that are no entries (conversations, notes) hold the corners of what
 *  the view draws besides its particles — row labels on the left, the idea column on the right — so the
 *  camera frames them too (the frame is taken from the particles). Nearly transparent, tiny. */
function frame(c: Columns, out: RangeOut, pts: [number, number][]): void {
  let k = 0
  for (let i = 0; i < c.n && k < pts.length; i++) {
    if (c.layer[i] === LAYER.record) continue
    const p = pts[k++]
    if (p === undefined) break
    put4(out.target, i * 4, p[0], p[1], 0, 0.002)
    out.size[i] = 0.01
  }
}

/** `text` in at most `n` characters, cut between words, never inside one (critic p5 item 9). */
export function clipWords(text: string, n: number): string {
  const t = text.trim()
  if (t.length <= n) return t
  const head = t.slice(0, n - 1)
  const sp = head.lastIndexOf(' ')
  const cut = sp >= n / 2 ? head.slice(0, sp) : head
  return `${cut.replace(/[\s,;:–-]+$/, '')}…`
}

const nameOf = (p: RangeParams, f: number): string => p.names[f] ?? `Field ${String(f)}`

/** Calendar month index (UTC) of a particle: year · 12 + month. */
export function monthOf(meta: VizMeta, t: number): number {
  const d = new Date(meta.t0 + t * DAY)
  return d.getUTCFullYear() * 12 + d.getUTCMonth()
}

/** Week index from a Monday (UTC), like the service's (`(day + 3) / 7`). */
export function weekOf(meta: VizMeta, t: number): number {
  return Math.floor((Math.floor((meta.t0 + t * DAY) / DAY) + 3) / 7)
}

const monthLabel = (m: number): string => `${MONTHS[m % 12] ?? ''} ${String(Math.floor(m / 12))}`

// ------------------------------------------------------------------------------------------ Range

export interface Rect {
  x0: number
  y0: number
  x1: number
  y1: number
}

/** Squarified treemap (Bruls et al.): rectangles with areas proportional to `values`, filling `r`
 *  exactly (no gaps), in the order given (sort descending first for the best aspect ratios). */
export function squarify(values: number[], r: Rect): Rect[] {
  const out: Rect[] = values.map(() => ({ x0: r.x0, y0: r.y0, x1: r.x0, y1: r.y0 }))
  const total = values.reduce((a, b) => a + b, 0)
  if (total <= 0) return out
  const area = (r.x1 - r.x0) * (r.y1 - r.y0)
  const scaled = values.map((v) => (v / total) * area)
  let rest: Rect = { ...r }
  let i = 0
  const worst = (row: number[], side: number): number => {
    const s = row.reduce((a, b) => a + b, 0)
    let w = 0
    for (const a of row) w = Math.max(w, Math.max((side * side * a) / (s * s), (s * s) / (side * side * a)))
    return w
  }
  while (i < scaled.length) {
    const wd = rest.x1 - rest.x0
    const ht = rest.y1 - rest.y0
    const side = Math.min(wd, ht)
    const row: number[] = [scaled[i] ?? 0]
    let j = i + 1
    while (j < scaled.length && worst([...row, scaled[j] ?? 0], side) <= worst(row, side)) {
      row.push(scaled[j] ?? 0)
      j++
    }
    const s = row.reduce((a, b) => a + b, 0)
    const last = j >= scaled.length
    if (wd >= ht) {
      // a column on the left of the rest
      const w = last ? wd : s / ht
      let y = rest.y1
      row.forEach((a, k) => {
        const h = last && k === row.length - 1 ? y - rest.y0 : a / w
        out[i + k] = { x0: rest.x0, y0: y - h, x1: rest.x0 + w, y1: y }
        y -= h
      })
      rest = { ...rest, x0: rest.x0 + w }
    } else {
      // a row along the top of the rest
      const h = last ? ht : s / wd
      let x = rest.x0
      row.forEach((a, k) => {
        const w = last && k === row.length - 1 ? rest.x1 - x : a / h
        out[i + k] = { x0: x, y0: rest.y1 - h, x1: x + w, y1: rest.y1 }
        x += w
      })
      rest = { ...rest, y1: rest.y1 - h }
    }
    i = j
  }
  return out
}

/** Members of a rectangle in a jittered grid, oldest first from the top left. */
function fillRect(
  c: Columns,
  out: RangeOut,
  members: number[],
  r: Rect,
  pad: number,
  color: number,
  group: number,
  z: number,
  lift: number,
): void {
  const x0 = r.x0 + pad
  const y0 = r.y0 + pad
  const w = Math.max(1e-4, r.x1 - r.x0 - 2 * pad)
  const h = Math.max(1e-4, r.y1 - r.y0 - 2 * pad)
  const k = members.length
  const cols = Math.max(1, Math.round(Math.sqrt((k * w) / h)))
  const rows = Math.max(1, Math.ceil(k / cols))
  members.sort((a, b) => (c.t[a] ?? 0) - (c.t[b] ?? 0))
  members.forEach((i, m) => {
    const cx = (m % cols) + 0.5 + (hash01(i * 3 + 1) - 0.5) * 0.7
    const cy = Math.floor(m / cols) + 0.5 + (hash01(i * 3 + 2) - 0.5) * 0.7
    put4(out.target, i * 4, x0 + (cx / cols) * w, y0 + h - (cy / rows) * h, z + lift * hash01(i * 7 + 5), 1)
    out.color[i] = color
    out.group[i] = group
    out.size[i] = 1
  })
}

/** A field rectangle smaller than this (world units²) does not carry its own name. */
export const SMALL_FIELD = 0.03
const rectArea = (r: Rect): number => (r.x1 - r.x0) * (r.y1 - r.y0)

export const TREEMAP: Rect = { x0: -1.55, y0: -0.86, x1: 1.55, y1: 0.86 }
/** Inner padding of a field's rectangle (its children fill the rest, proportionally) */
export const FIELD_PAD = 0.012
const MAX_CHILDREN = 14

/** Range (19 §2): treemap field → project → entries; zoomed, project → conversation → entries. */
export function rangeTreemap(
  c: Columns,
  meta: VizMeta,
  p: RangeParams,
  fc: FieldColumn,
  threeD: boolean,
): RangeOut {
  const out = empty(c.n)
  parkAll(out, c.n)
  const zoom = p.zoom
  // level 1: fields (or the zoomed field's projects); level 2 inside: projects (or conversations)
  const top = new Map<number, number[]>()
  for (let i = 0; i < c.n; i++) {
    if (c.layer[i] !== LAYER.record) continue
    const f = fc.field[i] ?? 0
    if (f === 0) continue
    if (zoom !== null && f !== zoom) continue
    const k = zoom === null ? f : (c.project[i] ?? NONE16)
    const l = top.get(k)
    if (l === undefined) top.set(k, [i])
    else l.push(i)
  }
  const level1 = [...top.entries()].sort((a, b) => b[1].length - a[1].length || a[0] - b[0])
  const rects = squarify(
    level1.map((x) => x[1].length),
    TREEMAP,
  )
  const total = level1.reduce((a, x) => a + x[1].length, 0)
  const label1 = (k: number): string =>
    zoom === null ? nameOf(p, k) : k === NONE16 ? 'No project' : (meta.projects[k]?.name ?? 'Project')
  let noProject: { area: number; x: number; y: number; count: number; key: string } | null = null
  const small: string[] = []
  level1.forEach(([key, members], g) => {
    const r = rects[g]
    if (r === undefined) return
    const col = zoom === null ? fieldColor(key) : g % 12
    out.overlay.rects.push({
      r: [r.x0, r.y0, r.x1, r.y1, 0],
      cls: 'field',
      color: col,
      ...(zoom === null ? { field: key } : {}),
    })
    // children
    const kids = new Map<number, number[]>()
    for (const i of members) {
      const k = zoom === null ? (c.project[i] ?? NONE16) : (c.conversation[i] ?? 0)
      const l = kids.get(k)
      if (l === undefined) kids.set(k, [i])
      else l.push(i)
    }
    let list = [...kids.entries()].sort((a, b) => b[1].length - a[1].length || a[0] - b[0])
    if (list.length > MAX_CHILDREN) {
      const rest = list.slice(MAX_CHILDREN - 1).flatMap((x) => x[1])
      list = [...list.slice(0, MAX_CHILDREN - 1), [-1, rest]]
    }
    const inner: Rect = {
      x0: r.x0 + FIELD_PAD,
      y0: r.y0 + FIELD_PAD,
      x1: r.x1 - FIELD_PAD,
      y1: r.y1 - FIELD_PAD * 3,
    }
    const sub = squarify(
      list.map((x) => x[1].length),
      inner,
    )
    const share = members.length / Math.max(1, total)
    list.forEach(([k, ms], j) => {
      const s = sub[j]
      if (s === undefined) return
      out.overlay.rects.push({ r: [s.x0, s.y0, s.x1, s.y1, 0], cls: 'project', color: col })
      fillRect(c, out, ms, s, 0.004, col, g, 0, threeD ? 0.06 + 0.3 * Math.sqrt(share) : 0)
      const area = (s.x1 - s.x0) * (s.y1 - s.y0)
      const big = area > 0.03
      // entries without a project are named once, on their largest box (critic p5 item 9: seven
      // "No project" labels); the other such boxes stay unnamed and are told by the hover
      if (zoom === null && k === NONE16) {
        if (big && list.length > 1 && (noProject === null || area > noProject.area))
          noProject = {
            area,
            x: s.x0 + 0.01,
            y: s.y1 - 0.01,
            count: ms.length,
            key: `p${String(key)}-${String(k)}`,
          }
        return
      }
      if (big && list.length > 1) {
        const name =
          k === -1 ? 'Other' : zoom === null ? (meta.projects[k]?.name ?? 'Project') : 'Conversation'
        out.anchors.push({
          key: `p${String(key)}-${String(k)}`,
          label: name,
          x: s.x0 + 0.01,
          y: s.y1 - 0.01,
          z: 0,
          count: ms.length,
          kind: 'sub',
        })
      }
    })
    // a field too small to carry its name is listed in the "+N more" line instead (critic p5 item 9:
    // every field named)
    if (zoom === null && rectArea(r) < SMALL_FIELD) {
      small.push(label1(key))
      return
    }
    out.anchors.push({
      key: `f${String(key)}`,
      g,
      label: label1(key),
      x: r.x0 + 0.015,
      y: r.y1 - 0.012,
      z: 0,
      count: members.length,
      kind: 'group',
    })
  })
  if (small.length > 0)
    out.anchors.push({
      key: 'more',
      label: `+${String(small.length)} more: ${small.join(', ')}`,
      x: TREEMAP.x1,
      y: TREEMAP.y0 - 0.03,
      z: 0,
      count: 0,
      kind: 'value',
    })
  const np = noProject as { area: number; x: number; y: number; count: number; key: string } | null
  if (np !== null)
    out.anchors.push({
      key: np.key,
      label: 'No project',
      x: np.x,
      y: np.y,
      z: 0,
      count: np.count,
      kind: 'sub',
    })
  const fields = new Set<number>()
  for (let i = 0; i < c.n; i++)
    if ((fc.field[i] ?? 0) > 0 && c.layer[i] === LAYER.record) fields.add(fc.field[i] ?? 0)
  out.sentence = {
    n: p.summary?.range ?? fields.size,
    all: p.summary?.fields.length ?? fields.size,
    k: level1.length,
    z: zoom === null ? '' : nameOf(p, zoom),
    widest: p.summary?.widest_month?.month ?? '',
    top: level1[0] !== undefined ? label1(level1[0][0]) : '',
    e: p.summary?.entropy ?? 0,
  }
  return out
}

// ------------------------------------------------------------------------------------------ curves

function bezier(p0: number[], p1: number[], p2: number[], p3: number[], u: number): [number, number, number] {
  const v = 1 - u
  const a = v * v * v
  const b = 3 * v * v * u
  const cc = 3 * v * u * u
  const d = u * u * u
  return [
    a * (p0[0] ?? 0) + b * (p1[0] ?? 0) + cc * (p2[0] ?? 0) + d * (p3[0] ?? 0),
    a * (p0[1] ?? 0) + b * (p1[1] ?? 0) + cc * (p2[1] ?? 0) + d * (p3[1] ?? 0),
    a * (p0[2] ?? 0) + b * (p1[2] ?? 0) + cc * (p2[2] ?? 0) + d * (p3[2] ?? 0),
  ]
}

function sample(p0: number[], p1: number[], p2: number[], p3: number[], n = 24): number[] {
  const pts: number[] = []
  for (let k = 0; k <= n; k++) pts.push(...bezier(p0, p1, p2, p3, k / n))
  return pts
}

/** Index of particles by reference (records.num). */
function byRef(c: Columns): Map<number, number> {
  const m = new Map<number, number>()
  for (let i = 0; i < c.n; i++) if (c.layer[i] === LAYER.record) m.set(c.ref[i] ?? -1, i)
  return m
}

// ------------------------------------------------------------------------------------------ Bridges

const MAX_BRIDGES = 36
const MAX_LEFT = 12

/** Bridges (19 §2): fields on the left, bundled lines to the bridge notes on the right. */
export function bridgesLayout(c: Columns, p: RangeParams, fc: FieldColumn, threeD: boolean): RangeOut {
  const out = empty(c.n)
  parkAll(out, c.n)
  const all: BridgeData[] = (p.bridges ?? []).slice(0, MAX_BRIDGES)
  // fields by how many bridges touch them
  const touch = new Map<number, number>()
  for (const b of all) for (const f of b.fields) touch.set(f, (touch.get(f) ?? 0) + 1)
  const left = [...touch.entries()]
    .sort((a, b) => b[1] - a[1] || a[0] - b[0])
    .slice(0, MAX_LEFT)
    .map((x) => x[0])
  const yOfField = new Map<number, number>()
  left.forEach((f, k) => {
    yOfField.set(f, left.length === 1 ? 0 : 0.78 - (1.56 * k) / (left.length - 1))
  })
  const bridges = all.filter((b) => yOfField.has(b.fields[0]) && yOfField.has(b.fields[1]))
  // bridge points sorted by the mean height of their fields: fewer crossings
  const order = bridges
    .map((b, k) => ({ b, k, y: ((yOfField.get(b.fields[0]) ?? 0) + (yOfField.get(b.fields[1]) ?? 0)) / 2 }))
    .sort((a, b) => b.y - a.y || a.k - b.k)
  const XL = -1.35
  const XR = 1.3
  const pts = order.map((o, k) => ({
    b: o.b,
    y: order.length === 1 ? 0 : 0.82 - (1.64 * k) / (order.length - 1),
    z: threeD ? 0.25 * Math.sin(k * 1.7) : 0,
  }))
  // curves: field → trunk in the middle → bridge (edge bundling, β = 0.75)
  const curves = new Map<number, { p: number[][]; w: number }[]>()
  const beta = 0.75
  pts.forEach((q) => {
    for (const f of q.b.fields) {
      const yf = yOfField.get(f) ?? 0
      const zf = threeD ? 0.2 * Math.cos(yf * 4) : 0
      const p0 = [XL + 0.08, yf, zf]
      const p1 = [-0.45, yf * (1 - beta), zf * 0.5]
      const p2 = [0.45, q.y * (1 - beta), q.z * 0.5]
      const p3 = [XR - 0.04, q.y, q.z]
      const l = curves.get(f) ?? []
      l.push({ p: [p0, p1, p2, p3], w: q.b.strength })
      curves.set(f, l)
      out.overlay.paths.push({ pts: sample(p0, p1, p2, p3), cls: 'bundle', color: fieldColor(f) })
    }
  })
  // particles: each field's entries at its start and along its curves; evidence at its bridge
  const refs = byRef(c)
  const evidence = new Set<number>()
  pts.forEach((q, k) => {
    q.b.evidence.forEach((e, j) => {
      const i = refs.get(e.num)
      if (i === undefined) return
      evidence.add(i)
      const a = (k * 2 + j) * 2.39996
      put4(out.target, i * 4, XR + 0.03 * Math.cos(a), q.y + 0.03 * Math.sin(a), q.z, 1)
      out.color[i] = fieldColor(e.field ?? 0)
      out.size[i] = 2.2
      out.group[i] = 100 + k
    })
    out.overlay.dots.push({
      x: XR,
      y: q.y,
      z: q.z,
      r: 4 + 5 * q.b.strength,
      cls: 'bridge',
      color: fieldColor(q.b.fields[0]),
      bridge: k,
    })
    out.anchors.push({
      key: `b${q.b.id}`,
      label: clipWords(q.b.label, 46),
      x: XR + 0.06,
      y: q.y,
      z: q.z,
      count: 2,
      kind: 'bridge',
    })
  })
  for (let i = 0; i < c.n; i++) {
    if (c.layer[i] !== LAYER.record || evidence.has(i)) continue
    const f = fc.field[i] ?? 0
    const yf = yOfField.get(f)
    if (yf === undefined) continue
    const cs = curves.get(f) ?? []
    const col = fieldColor(f)
    const h = hash01(i * 5 + 3)
    if (cs.length === 0 || h < 0.35) {
      // the field's start: a small disc
      const r = 0.07 * Math.sqrt(hash01(i * 5 + 1))
      const a = 6.2832 * hash01(i * 5 + 2)
      put4(
        out.target,
        i * 4,
        XL + r * Math.cos(a),
        yf + r * Math.sin(a) * 0.8,
        threeD ? 0.2 * Math.cos(yf * 4) : 0,
        1,
      )
    } else {
      const cv = cs[Math.floor(hash01(i * 5 + 4) * cs.length) % cs.length]
      if (cv === undefined) continue
      const u = hash01(i * 5 + 6)
      const [x, y, z] = bezier(cv.p[0] ?? [], cv.p[1] ?? [], cv.p[2] ?? [], cv.p[3] ?? [], u)
      const j = 0.006 + 0.012 * Math.sin(u * Math.PI)
      put4(
        out.target,
        i * 4,
        x,
        y + (hash01(i * 5 + 7) - 0.5) * j,
        // 2D lies flat (19 test 9): the bundle's thickness in depth only when the view can turn
        z + (threeD ? (hash01(i * 5 + 8) - 0.5) * j : 0),
        1,
      )
    }
    out.color[i] = col
    out.size[i] = 0.8
    out.group[i] = f
  }
  left.forEach((f) => {
    out.anchors.push({
      key: `f${String(f)}`,
      label: nameOf(p, f),
      x: XL - 0.05,
      y: yOfField.get(f) ?? 0,
      z: threeD ? 0.2 * Math.cos((yOfField.get(f) ?? 0) * 4) : 0,
      count: touch.get(f) ?? 0,
      kind: 'row',
    })
  })
  out.overlay.bridges = pts.map((q) => q.b)
  const s = pts.slice().sort((a, b) => b.b.strength - a.b.strength)[0]
  out.sentence = {
    b: bridges.length,
    all: (p.bridges ?? []).length,
    fa: s?.b.field_names[0] ?? '',
    fb: s?.b.field_names[1] ?? '',
    top: s?.b.label ?? '',
    f: left.length,
  }
  return out
}

// ------------------------------------------------------------------------------------------ Fields × Time

const MAX_ROWS = 16
export const MATRIX = { x0: -1.25, x1: 1.55, y0: -0.8, y1: 0.82 }
/** How far below the matrix the "+N more" line stands: clear of the month labels at y0 - 0.05. */
export const MORE_BELOW = 0.26

export interface Matrix {
  unit: 'month' | 'week'
  /** first bucket index (month: year·12 + month; week: weeks from a Monday) */
  b0: number
  width: number
  rows: { field: number; counts: number[]; total: number }[]
}

/** Counts of the matrix from the columns (what the particles show). */
export function matrixOf(c: Columns, meta: VizMeta, fc: FieldColumn, unit?: 'month' | 'week'): Matrix {
  let lo = Infinity
  let hi = -Infinity
  for (let i = 0; i < c.n; i++) {
    if (c.layer[i] !== LAYER.record || (fc.field[i] ?? 0) === 0) continue
    const m = monthOf(meta, c.t[i] ?? 0)
    lo = Math.min(lo, m)
    hi = Math.max(hi, m)
  }
  const u: 'month' | 'week' = unit ?? (Number.isFinite(lo) && hi - lo < 3 ? 'week' : 'month')
  const bk = (t: number): number => (u === 'month' ? monthOf(meta, t) : weekOf(meta, t))
  let b0 = Infinity
  let b1 = -Infinity
  for (let i = 0; i < c.n; i++) {
    if (c.layer[i] !== LAYER.record || (fc.field[i] ?? 0) === 0) continue
    const b = bk(c.t[i] ?? 0)
    b0 = Math.min(b0, b)
    b1 = Math.max(b1, b)
  }
  if (!Number.isFinite(b0)) return { unit: u, b0: 0, width: 0, rows: [] }
  const width = b1 - b0 + 1
  const rows = new Map<number, number[]>()
  for (let i = 0; i < c.n; i++) {
    const f = fc.field[i] ?? 0
    if (c.layer[i] !== LAYER.record || f === 0) continue
    let r = rows.get(f)
    if (r === undefined) {
      r = new Array<number>(width).fill(0)
      rows.set(f, r)
    }
    const k = bk(c.t[i] ?? 0) - b0
    r[k] = (r[k] ?? 0) + 1
  }
  return {
    unit: u,
    b0,
    width,
    rows: [...rows.entries()]
      .map(([field, counts]) => ({ field, counts, total: counts.reduce((a, b) => a + b, 0) }))
      .sort((a, b) => b.total - a.total || a.field - b.field),
  }
}

/** Fields × Time (19 §2): rows = fields, columns = months (weeks for a short record), cells filled with
 *  their entries; bridges as bright markers joining two rows. */
export function fieldTime(
  c: Columns,
  meta: VizMeta,
  p: RangeParams,
  fc: FieldColumn,
  threeD: boolean,
): RangeOut {
  const out = empty(c.n)
  parkAll(out, c.n)
  const mx = matrixOf(c, meta, fc)
  const rows = mx.rows.slice(0, MAX_ROWS)
  const rowOf = new Map<number, number>()
  rows.forEach((r, k) => rowOf.set(r.field, k))
  const R = Math.max(1, rows.length)
  const W = Math.max(1, mx.width)
  const cw = (MATRIX.x1 - MATRIX.x0) / W
  const rh = (MATRIX.y1 - MATRIX.y0) / R
  let maxCell = 1
  for (const r of rows) for (const n of r.counts) maxCell = Math.max(maxCell, n)
  const bk = (t: number): number => (mx.unit === 'month' ? monthOf(meta, t) : weekOf(meta, t))
  for (let i = 0; i < c.n; i++) {
    const f = fc.field[i] ?? 0
    const k = rowOf.get(f)
    if (c.layer[i] !== LAYER.record || k === undefined) continue
    const b = bk(c.t[i] ?? 0) - mx.b0
    const dens = (rows[k]?.counts[b] ?? 0) / maxCell
    const x = MATRIX.x0 + (b + 0.08 + 0.84 * hash01(i * 3 + 11)) * cw
    const y = MATRIX.y1 - (k + 0.12 + 0.76 * hash01(i * 3 + 12)) * rh
    const z = threeD ? 0.4 * dens * hash01(i * 3 + 13) : 0
    put4(out.target, i * 4, x, y, z, 1)
    out.color[i] = fieldColor(f)
    out.group[i] = k
    out.size[i] = 0.9
  }
  frame(c, out, [
    [MATRIX.x0 - 0.42, MATRIX.y1],
    [MATRIX.x0 - 0.42, MATRIX.y0 - 0.1],
  ])
  rows.forEach((r, k) => {
    out.anchors.push({
      key: `r${String(r.field)}`,
      g: k,
      label: nameOf(p, r.field),
      x: MATRIX.x0 - 0.03,
      y: MATRIX.y1 - (k + 0.5) * rh,
      z: 0,
      count: r.total,
      kind: 'row',
    })
  })
  // ticks: at most 8
  const step = Math.max(1, Math.ceil(W / 8))
  for (let b = 0; b < W; b += step) {
    const m = mx.b0 + b
    const label =
      mx.unit === 'month'
        ? monthLabel(m)
        : (() => {
            const d = new Date((m * 7 - 3) * DAY)
            return `${String(d.getUTCDate())} ${MONTHS[d.getUTCMonth()] ?? ''}`
          })()
    out.anchors.push({
      key: `t${String(m)}`,
      label,
      x: MATRIX.x0 + (b + 0.5) * cw,
      y: MATRIX.y0 - 0.05,
      z: 0,
      count: 0,
      kind: 'tick',
    })
  }
  // bridge markers: a short bright line joining the two rows in the bridge's first bucket
  let markers = 0
  for (const b of p.bridges ?? []) {
    const ka = rowOf.get(b.fields[0])
    const kb = rowOf.get(b.fields[1])
    if (ka === undefined || kb === undefined) continue
    const t = (b.first_at - meta.t0) / DAY
    const col = bk(t) - mx.b0
    if (col < 0 || col >= W) continue
    const x = MATRIX.x0 + (col + 0.5) * cw
    const ya = MATRIX.y1 - (ka + 0.5) * rh
    const yb = MATRIX.y1 - (kb + 0.5) * rh
    // a little in front of the cells when the view can turn; flat in 2D (19 test 9)
    const mz = threeD ? 0.02 : 0
    out.overlay.paths.push({ pts: [x, ya, mz, x, yb, mz], cls: 'marker' })
    out.overlay.dots.push({ x, y: ya, z: mz, r: 2.5, cls: 'marker' })
    out.overlay.dots.push({ x, y: yb, z: mz, r: 2.5, cls: 'marker' })
    markers++
  }
  // the key of the white markers (critic p5 item 9: they had none)
  if (markers > 0)
    out.anchors.push({
      key: 'bridge-key',
      label: `White line: a bridge between two fields, in its first ${mx.unit}`,
      x: MATRIX.x1,
      y: MATRIX.y1 + 0.05,
      z: 0,
      count: 0,
      kind: 'value',
    })
  // fields beyond the rows are named in one line (every field named), below the month labels: at
  // y0 - 0.14 it met them and the label system dropped it (agent S, 50,000-entry record)
  const rest = mx.rows.slice(MAX_ROWS)
  if (rest.length > 0)
    out.anchors.push({
      key: 'more',
      label: `+${String(rest.length)} more: ${rest.map((r) => nameOf(p, r.field)).join(', ')}`,
      x: MATRIX.x0,
      y: MATRIX.y0 - MORE_BELOW,
      z: 0,
      count: 0,
      kind: 'value',
    })
  // the busiest cell
  let best = { f: 0, b: 0, n: 0 }
  for (const r of rows)
    r.counts.forEach((n, b) => {
      if (n > best.n) best = { f: r.field, b, n }
    })
  out.sentence = {
    top: best.n > 0 ? nameOf(p, best.f) : '',
    when:
      best.n > 0
        ? mx.unit === 'month'
          ? monthLabel(mx.b0 + best.b)
          : `the week of ${new Date((mx.b0 + best.b) * 7 * DAY - 3 * DAY).toISOString().slice(0, 10)}`
        : '',
    n: best.n,
    // every field with an entry, the rows shown and the "+N more" line together: the same number as
    // Range's "(N with the ones you touch only now and then)" (critic 5A item 7)
    rows: mx.rows.length,
    cols: W,
    unit: mx.unit,
  }
  return out
}

// ------------------------------------------------------------------------------------------ Transfers

/** Transfers (19 §2): arcs from field A (early) to field B (late) over a time axis, with the gap. */
export function transfersLayout(
  c: Columns,
  meta: VizMeta,
  p: RangeParams,
  fc: FieldColumn,
  threeD: boolean,
): RangeOut {
  const out = empty(c.n)
  parkAll(out, c.n)
  const ts: TransferData[] = p.transfers ?? []
  // rows: the fields of the transfers in the order they first appear
  const fields: number[] = []
  for (const t of [...ts].sort((a, b) => a.from.at - b.from.at))
    for (const f of [t.from_field, t.to_field]) if (!fields.includes(f)) fields.push(f)
  const rowY = new Map<number, number>()
  const R = Math.max(1, fields.length)
  fields.forEach((f, k) => rowY.set(f, R === 1 ? -0.3 : 0.1 - (0.9 * k) / (R - 1)))
  // time axis over the record
  let lo = Infinity
  let hi = -Infinity
  for (let i = 0; i < c.n; i++) {
    if (c.layer[i] !== LAYER.record) continue
    lo = Math.min(lo, c.t[i] ?? 0)
    hi = Math.max(hi, c.t[i] ?? 0)
  }
  if (!Number.isFinite(lo)) [lo, hi] = [0, 1]
  const X0 = -1.3
  const X1 = 1.5
  const xOf = (t: number): number => X0 + ((t - lo) / Math.max(1, hi - lo)) * (X1 - X0)
  const perField = new Map<number, number>()
  for (let i = 0; i < c.n; i++) {
    const f = fc.field[i] ?? 0
    const y = rowY.get(f)
    if (c.layer[i] !== LAYER.record || y === undefined) continue
    const jy = (hash01(i * 7 + 1) - 0.5) * 0.05
    put4(
      out.target,
      i * 4,
      xOf((c.t[i] ?? 0) + hash01(i * 7 + 2) - 0.5),
      y + jy,
      threeD ? (hash01(i * 7 + 3) - 0.5) * 0.08 : 0,
      0.55,
    )
    out.color[i] = fieldColor(f)
    out.size[i] = 0.7
    out.group[i] = f
    perField.set(f, (perField.get(f) ?? 0) + 1)
  }
  const refs = byRef(c)
  frame(c, out, [
    [X0 - 0.4, 0.15],
    [X0 - 0.4, -0.95],
  ])
  // the arcs of the eight longest carries are labelled; the others stay unlabelled lines
  const labelled = new Set(
    [...ts]
      .sort((a, b) => b.months - a.months || a.from.at - b.from.at)
      .slice(0, 8)
      .map((t) => t.id),
  )
  ts.forEach((t, k) => {
    const ya = rowY.get(t.from_field) ?? 0
    const yb = rowY.get(t.to_field) ?? 0
    const xa = xOf((t.from.at - meta.t0) / DAY)
    const xb = xOf((t.to.at - meta.t0) / DAY)
    const lift = 0.18 + 0.5 * Math.min(1, Math.abs(xb - xa) / 2.4)
    const top = Math.max(ya, yb) + lift
    const z = threeD ? 0.3 * Math.sin(k * 1.3) : 0
    const p0 = [xa, ya, 0]
    const p1 = [xa, top, z]
    const p2 = [xb, top, z]
    const p3 = [xb, yb, 0]
    out.overlay.paths.push({ pts: sample(p0, p1, p2, p3, 32), cls: 'arc', color: fieldColor(t.to_field) })
    out.overlay.dots.push({ x: xa, y: ya, z: 0, r: 3.5, cls: 'end', color: fieldColor(t.from_field) })
    out.overlay.dots.push({ x: xb, y: yb, z: 0, r: 3.5, cls: 'end', color: fieldColor(t.to_field) })
    for (const [e, x, y] of [
      [t.from, xa, ya],
      [t.to, xb, yb],
    ] as const) {
      const i = refs.get(e.num)
      if (i === undefined) continue
      put4(out.target, i * 4, x, y, 0, 1)
      out.size[i] = 2.6
    }
    const apex = bezier(p0, p1, p2, p3, 0.5)
    if (labelled.has(t.id))
      out.anchors.push({
        key: `a${t.id}`,
        label: `${t.from_name} → ${t.to_name} · ${String(t.months)} ${t.months === 1 ? 'month' : 'months'}`,
        x: apex[0],
        y: apex[1] + 0.02,
        z: apex[2],
        count: 0,
        // boxed on the page's ground, so it reads over the bands and arcs it crosses, and placed by
        // the label system around the apex without covering another label (critic p5 item 9)
        kind: 'value',
      })
  })
  fields.forEach((f) => {
    out.anchors.push({
      key: `r${String(f)}`,
      label: nameOf(p, f),
      x: X0 - 0.04,
      y: rowY.get(f) ?? 0,
      z: 0,
      count: perField.get(f) ?? 0,
      kind: 'row',
    })
  })
  // month ticks along the bottom: at most 7
  const m0 = monthOf(meta, lo)
  const m1 = monthOf(meta, hi)
  const step = Math.max(1, Math.ceil((m1 - m0 + 1) / 7))
  for (let m = m0 + 1; m <= m1; m += step) {
    const t = (Date.UTC(Math.floor(m / 12), m % 12, 1) - meta.t0) / DAY
    out.anchors.push({
      key: `t${String(m)}`,
      label: monthLabel(m),
      x: xOf(t),
      y: -0.9,
      z: 0,
      count: 0,
      kind: 'tick',
    })
  }
  const longest = [...ts].sort((a, b) => b.months - a.months || a.from.at - b.from.at)[0]
  const mean = ts.length > 0 ? ts.reduce((a, t) => a + t.months, 0) / ts.length : 0
  out.sentence = {
    n: ts.length,
    from: longest?.from_name ?? '',
    to: longest?.to_name ?? '',
    months: longest?.months ?? 0,
    mean,
  }
  return out
}

// ------------------------------------------------------------------------------------------ Lineage

export const BOX = { w: 0.52, h: 0.2 }

/** Lineage (19 §2): boxes of an idea and its predecessors, right to left by steps back, curved links. */
export function lineageLayout(c: Columns, p: RangeParams, threeD: boolean): RangeOut {
  const out = empty(c.n)
  parkAll(out, c.n)
  const l: LineageData | null = p.lineage
  if (l === null || l.nodes.length === 0) {
    out.sentence = { d: 0, f: 0, root: '', first: '', at: 0 }
    return out
  }
  // a fixed step per generation back; a single box of a generation steps up and down (a chain must not
  // put every label on one line)
  const step = 0.8
  const byDepth = new Map<number, number[]>()
  l.nodes.forEach((n, k) => {
    const list = byDepth.get(n.depth) ?? []
    list.push(k)
    byDepth.set(n.depth, list)
  })
  const pos = new Map<string, [number, number, number]>()
  for (const [d, list] of byDepth) {
    list.forEach((k, j) => {
      const n = l.nodes[k]
      if (n === undefined) return
      const y = list.length === 1 ? (d % 2 === 0 ? 0 : -0.34) : 0.7 - (1.4 * j) / (list.length - 1)
      pos.set(n.key, [0.35 - d * step, y, threeD ? -0.18 * d : 0])
    })
  }
  const refs = byRef(c)
  // conversation of every record particle, for filling a record's box with its conversation
  const convOf = new Map<number, number[]>()
  const wanted = new Set<number>()
  for (const n of l.nodes) {
    if (n.num === null) continue
    const i = refs.get(n.num)
    if (i !== undefined) wanted.add(c.conversation[i] ?? 0)
  }
  for (let i = 0; i < c.n; i++) {
    if (c.layer[i] !== LAYER.record) continue
    const cv = c.conversation[i] ?? 0
    if (!wanted.has(cv)) continue
    const list = convOf.get(cv) ?? []
    list.push(i)
    convOf.set(cv, list)
  }
  const used = new Set<number>()
  l.nodes.forEach((n, k) => {
    const q = pos.get(n.key)
    if (q === undefined) return
    const [x, y, z] = q
    const col = fieldColor(n.field ?? 0)
    const root = n.key === l.root
    out.overlay.rects.push({
      r: [x - BOX.w / 2, y - BOX.h / 2, x + BOX.w / 2, y + BOX.h / 2, z],
      cls: root ? 'root' : 'box',
      color: col,
    })
    out.anchors.push({
      key: `n${n.key}`,
      label: n.label.length > 30 ? `${n.label.slice(0, 29)}…` : n.label,
      x: x - BOX.w / 2 + 0.01,
      y: y + BOX.h / 2 - 0.01,
      z,
      count: n.depth,
      kind: 'box',
    })
    // the entry itself bright in the box's left part, its conversation as fine grain in the rest
    if (n.num !== null) {
      const i = refs.get(n.num)
      if (i !== undefined && !used.has(i)) {
        used.add(i)
        put4(out.target, i * 4, x - BOX.w / 2 + 0.05, y - 0.02, z, 1)
        out.color[i] = col
        out.size[i] = 3
        out.group[i] = k
        const mates = (convOf.get(c.conversation[i] ?? 0) ?? []).filter((m) => !used.has(m)).slice(0, 400)
        mates.forEach((m) => used.add(m))
        fillRect(
          c,
          out,
          mates,
          {
            x0: x - BOX.w / 2 + 0.1,
            y0: y - BOX.h / 2 + 0.015,
            x1: x + BOX.w / 2 - 0.015,
            y1: y + BOX.h / 2 - 0.05,
          },
          0.004,
          col,
          k,
          z,
          0,
        )
        for (const m of mates) out.size[m] = 0.9
      }
    }
    for (const pk of n.parents) {
      const a = pos.get(pk)
      if (a === undefined) continue
      const p0 = [a[0] + BOX.w / 2, a[1], a[2]]
      const p3 = [x - BOX.w / 2, y, z]
      const mid = (p0[0] ?? 0) + ((p3[0] ?? 0) - (p0[0] ?? 0)) / 2
      out.overlay.paths.push({
        pts: sample(p0, [mid, a[1], a[2]], [mid, y, z], p3, 20),
        cls: 'link',
        color: col,
      })
    }
  })
  // the boxes and, on the right, room for the idea column (19 §2: "rechte Spalte zeigt die Note")
  const xs = [...pos.values()].map((q) => q[0])
  frame(c, out, [
    [Math.min(...xs) - BOX.w / 2 - 0.05, 0.8],
    [0.35 + BOX.w / 2 + 1.0, -0.8],
  ])
  const rootNode = l.nodes[0]
  const first = [...l.nodes].sort((a, b) => b.depth - a.depth || a.at - b.at)[0]
  if (rootNode !== undefined)
    out.overlay.idea = {
      label: rootNode.label,
      text: rootNode.text,
      field: rootNode.field === null ? null : nameOf(p, rootNode.field),
      at: rootNode.at,
      kind: rootNode.kind,
    }
  out.sentence = {
    d: l.depth,
    f: l.fields,
    root: rootNode?.label ?? '',
    first: first?.label ?? '',
    at: first?.at ?? 0,
  }
  return out
}

/** The Range view `form` (the worker's entry). */
export function rangeLayout(
  form: RangeName,
  c: Columns,
  meta: VizMeta,
  p: RangeParams,
  fc: FieldColumn,
  dims: 2 | 3,
): RangeOut {
  const threeD = dims === 3
  switch (form) {
    case 'range':
      return rangeTreemap(c, meta, p, fc, threeD)
    case 'bridges':
      return bridgesLayout(c, p, fc, threeD)
    case 'fieldtime':
      return fieldTime(c, meta, p, fc, threeD)
    case 'transfers':
      return transfersLayout(c, meta, p, fc, threeD)
    default:
      return lineageLayout(c, p, threeD)
  }
}

export type { Anchor }
