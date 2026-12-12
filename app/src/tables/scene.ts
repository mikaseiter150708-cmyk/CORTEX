// The table as a plane in space (spec 16 §1.1, 09; 08 §5.15): the six forms are built as 3D primitives
// on the plane z = 0, seen frontally they are the flat, readable chart; tilted they have depth (columns
// become cuboids, lines ribbons, dots rings with a thickness, heatmap and table cells rise as slabs).
// Every cell of the table is one MARK (a solid with a rounded cross-section: 0 = box, 1 = disc); a form
// only says where each mark stands, so a change of form, of axes (swap) or of numbers MORPHS mark by
// mark with the spring of 09 §3 instead of cutting (critic round p5). Axes, lines and labels are DECOR and
// cross-fade. One scene is projected for the screen (Canvas 2D) and for the SVG/PNG exports, so the
// picture saved is the picture shown. Pure: no DOM, no clock; colours are names resolved by the drawer.
import { scaled, smooth, TIME_DIMS, type Form, type Scale, type Table } from './model'

export type V3 = readonly [number, number, number]

/** A colour by role; the drawer resolves it from the theme's tokens (`--data-0` …, `--text`, `--line`). */
export type Paint =
  | { k: 'data'; i: number }
  | { k: 'text' }
  | { k: 'text2' }
  | { k: 'text3' }
  | { k: 'line' }
  | { k: 'lineStrong' }
  /** the speaker colours of D-061: the person white, the AI violet */
  | { k: 'human' }
  | { k: 'machine' }
  /** two colours mixed (a mark changing colour during a morph) */
  | { k: 'mix'; a: Paint; b: Paint; t: number }

export interface Poly {
  pts: V3[]
  paint: Paint
  alpha: number
  /** Drop when it faces away (closed solids); flat plates are seen from both sides. */
  cull: boolean
  /** A 1 px edge round the face (the hairline system of 08 §3: solids are outlined, not shaded). */
  stroke?: Paint
  strokeAlpha?: number
}
export interface Seg {
  a: V3
  b: V3
  paint: Paint
  alpha: number
  width: number
}
export interface Label3 {
  at: V3
  text: string
  align: 'start' | 'middle' | 'end'
  /** label: small caps head; mono: numbers; ui: names */
  size: 'label' | 'mono' | 'ui'
  paint: Paint
  alpha: number
}
export interface Scene {
  polys: Poly[]
  segs: Seg[]
  labels: Label3[]
  /** The plane's size (the viewport it was built for). */
  w: number
  h: number
}

/** One cell of the table as a solid on the plane. */
export interface Mark {
  /** The cell's identity across forms and a swap: both axis values, dimension-qualified, sorted. */
  key: string
  x0: number
  y0: number
  z0: number
  x1: number
  y1: number
  z1: number
  /** Cross-section: 0 a rectangle (box), 1 an ellipse (disc). */
  round: number
  paint: Paint
  alpha: number
  /** Alpha of the 1 px edge of its front face. */
  edge: number
  /** Where it grows from when it first appears: up from its base, right from its start, or its centre. */
  from: 'up' | 'right' | 'center'
}

/** A form's picture split in what moves (marks) and what fades (decor). */
export interface Parts {
  marks: Mark[]
  decor: Scene
}

export interface SceneInput {
  table: Table
  form: Form
  scale: Scale
  /** Waves: smoothing 0…1 (σ up to 4 bins). */
  smoothing: number
  w: number
  h: number
  /** 0…1, how far the values have grown in (a still of the growth); 1 = final. */
  grow: number
  /** 0…1, opacity of the whole scene. */
  fade: number
}

const PAL = 12
const textW = (s: string, px = 5.6): number => s.length * px

/** Where the plot sits on the plane (y up, origin bottom-left). */
interface Frame {
  x0: number
  x1: number
  y0: number
  y1: number
}

function frame(t: Table, w: number, h: number, form: Form): Frame {
  const longest = Math.max(0, ...t.down.values.map((v) => textW(v.label)))
  const line = form === 'columns' || form === 'waves'
  let left = line ? 44 : Math.min(Math.max(longest + 16, 56), w * 0.26)
  let right = w - 20
  if (form === 'waves' && t.across.values.length > 1) {
    // the first and last value labels stand centred on the ends of the line: keep them on the plane
    const first = textW(t.across.values[0]?.label ?? '') / 2 + 8
    const last = textW(t.across.values[t.across.values.length - 1]?.label ?? '') / 2 + 8
    left = Math.max(left, first)
    right = Math.min(right, w - last)
  }
  const legend = line || form === 'bars' || form === 'heatmap' ? 22 : 0
  return { x0: left, x1: right, y0: 36, y1: h - 18 - legend }
}

/** A box (closed solid) from two corners; its front face may carry a 1 px edge. */
function box(a: V3, b: V3, paint: Paint, alpha: number, out: Poly[], edge = 0): void {
  const [x0, y0, z0] = a
  const [x1, y1, z1] = b
  const P = (x: number, y: number, z: number): V3 => [x, y, z]
  const faces: V3[][] = [
    [P(x0, y0, z1), P(x1, y0, z1), P(x1, y1, z1), P(x0, y1, z1)], // front (+z)
    [P(x1, y0, z0), P(x0, y0, z0), P(x0, y1, z0), P(x1, y1, z0)], // back
    [P(x0, y1, z1), P(x1, y1, z1), P(x1, y1, z0), P(x0, y1, z0)], // top
    [P(x0, y0, z0), P(x1, y0, z0), P(x1, y0, z1), P(x0, y0, z1)], // bottom
    [P(x1, y0, z1), P(x1, y0, z0), P(x1, y1, z0), P(x1, y1, z1)], // right
    [P(x0, y0, z0), P(x0, y0, z1), P(x0, y1, z1), P(x0, y1, z0)], // left
  ]
  faces.forEach((pts, i) =>
    out.push(
      i === 0 && edge > 0
        ? { pts, paint, alpha, cull: true, stroke: paint, strokeAlpha: edge }
        : { pts, paint, alpha, cull: true },
    ),
  )
}

/** A prism whose cross-section is a rectangle with rounded corners (`round` 1: an ellipse). */
function prism(m: Mark, n: number, out: Poly[]): void {
  const cx = (m.x0 + m.x1) / 2
  const cy = (m.y0 + m.y1) / 2
  const hw = Math.abs(m.x1 - m.x0) / 2
  const hh = Math.abs(m.y1 - m.y0) / 2
  const r = Math.min(hw, hh) * Math.min(1, Math.max(0, m.round))
  const q = n / 4
  const ring = (z: number): V3[] => {
    const p: V3[] = []
    // four corner arcs, counter-clockwise from the right
    const corners: [number, number][] = [
      [cx + hw - r, cy + hh - r],
      [cx - hw + r, cy + hh - r],
      [cx - hw + r, cy - hh + r],
      [cx + hw - r, cy - hh + r],
    ]
    corners.forEach(([ox, oy], c) => {
      for (let k = 0; k < q; k++) {
        const a = ((c + k / Math.max(1, q - 1)) * Math.PI) / 2
        p.push([ox + Math.cos(a) * r, oy + Math.sin(a) * r, z])
      }
    })
    return p
  }
  const front = ring(m.z1)
  const back = ring(m.z0)
  out.push(
    m.edge > 0
      ? { pts: front, paint: m.paint, alpha: m.alpha, cull: true, stroke: m.paint, strokeAlpha: m.edge }
      : { pts: front, paint: m.paint, alpha: m.alpha, cull: true },
  )
  out.push({ pts: [...back].reverse(), paint: m.paint, alpha: m.alpha, cull: true })
  for (let k = 0; k < n; k++) {
    const k2 = (k + 1) % n
    const a = front[k]
    const b = front[k2]
    const c = back[k2]
    const d = back[k]
    if (a === undefined || b === undefined || c === undefined || d === undefined) continue
    out.push({ pts: [a, d, c, b], paint: m.paint, alpha: m.alpha * 0.8, cull: true })
  }
}

/** The polygons of a mark (nothing for an invisible or empty one). */
export function markPolys(m: Mark, out: Poly[], sides = 16): void {
  if (m.alpha <= 0.002) return
  if (Math.abs(m.x1 - m.x0) < 0.05 && Math.abs(m.y1 - m.y0) < 0.05) return
  if (m.round <= 0.002) box([m.x0, m.y0, m.z0], [m.x1, m.y1, m.z1], m.paint, m.alpha, out, m.edge)
  else prism(m, sides, out)
}

/** Labels of an axis, thinned so neighbours do not overlap (every k-th). */
function every(n: number, room: number, widest: number): number {
  if (n <= 1) return 1
  return Math.max(1, Math.ceil((widest + 8) / Math.max(1, room / n)))
}

/** Series colours in an order that keeps neighbours apart (08 §2.3.2: no two lilacs side by side). */
const SERIES = [0, 1, 2, 4, 5, 3, 6, 11, 7, 9, 8, 10]
const dataPaint = (i: number): Paint => ({ k: 'data', i: ((i % PAL) + PAL) % PAL })
const seriesPaint = (i: number): Paint => dataPaint(SERIES[((i % PAL) + PAL) % PAL] ?? 0)

/** The colour of a series by what it is (D-061: one colour per category in every view): speakers
 *  are the person white, the AI violet, tools a violet tint; "nothing" groups ("Not in a space",
 *  "No project" …) are neutral grey; everything else takes the series order. */
export function paintFor(dim: string | null, key: string, i: number): Paint {
  if (dim === 'speaker') {
    if (key === 'user') return { k: 'human' }
    if (key === 'assistant') return { k: 'machine' }
    if (key === 'machine') return { k: 'mix', a: { k: 'machine' }, b: { k: 'text' }, t: 0.45 }
    return { k: 'text3' }
  }
  if (key === '' && dim !== null && !TIME_DIMS.has(dim as never)) return { k: 'text3' }
  return seriesPaint(i)
}

function legend(names: string[], paints: Paint[], f: Frame, h: number, out: Scene, fade: number): void {
  let x = f.x0
  const y = h - 12
  for (let i = 0; i < names.length && i < 12; i++) {
    const n = names[i] ?? ''
    if (x + 14 + textW(n) > f.x1) break
    out.polys.push({
      pts: [
        [x, y - 3, 0],
        [x + 6, y - 3, 0],
        [x + 6, y + 3, 0],
        [x, y + 3, 0],
      ],
      paint: paints[i] ?? seriesPaint(i),
      alpha: fade,
      cull: false,
    })
    out.labels.push({
      at: [x + 10, y, 0],
      text: n,
      align: 'start',
      size: 'ui',
      paint: { k: 'text2' },
      alpha: fade,
    })
    x += 22 + textW(n)
  }
}

/** The heatmap's scale (critic 5A item 11): five steps of the cell colour from the faintest to the
 *  fullest, with 0 and the largest count at the ends, under the plot. */
function heatScale(max: number, scale: Scale, f: Frame, h: number, out: Scene, fade: number): void {
  const y = h - 12
  const top = Math.round(max).toLocaleString('en-US')
  const x0 = f.x1 - 5 * 18 - 8 - textW(top)
  out.labels.push({
    at: [x0 - 8, y, 0],
    text: '0',
    align: 'end',
    size: 'mono',
    paint: { k: 'text3' },
    alpha: fade,
  })
  for (let k = 0; k < 5; k++) {
    const x = x0 + k * 18
    out.polys.push({
      pts: [
        [x, y - 4, 0],
        [x + 16, y - 4, 0],
        [x + 16, y + 4, 0],
        [x, y + 4, 0],
      ],
      paint: dataPaint(0),
      alpha: (0.12 + (0.88 * k) / 4) * fade,
      cull: false,
    })
  }
  out.labels.push({
    at: [x0 + 5 * 18 + 4, y, 0],
    text: top,
    align: 'start',
    size: 'mono',
    paint: { k: 'text3' },
    alpha: fade,
  })
  out.labels.push({
    at: [x0 - 22 - textW(String(0)), y, 0],
    text: scale === 'log' ? 'entries per cell, log scale' : 'entries per cell',
    align: 'end',
    size: 'ui',
    paint: { k: 'text3' },
    alpha: fade,
  })
}

/** Grow with a small left-to-right stagger: item `i` of `n` at overall progress `g`. */
function staggered(g: number, i: number, n: number): number {
  if (g >= 1) return 1
  const st = 0.35
  const x = (g * (1 + st) - (st * i) / Math.max(1, n)) / 1
  const c = Math.min(1, Math.max(0, x))
  return 1 - (1 - c) ** 3
}

/** The identity of cell (i, j): the same after a swap of the axes and in every form. */
export function cellKey(t: Table, i: number, j: number): string {
  const a = `${t.across.dim ?? 'all'}=${t.across.values[j]?.key ?? String(j)}`
  const d = `${t.down.dim ?? 'all'}=${t.down.values[i]?.key ?? String(i)}`
  return a < d ? `${a}|${d}` : `${d}|${a}`
}

const mark = (
  key: string,
  a: V3,
  b: V3,
  paint: Paint,
  alpha: number,
  from: Mark['from'],
  round = 0,
  edge = 0,
): Mark => ({
  key,
  x0: Math.min(a[0], b[0]),
  y0: Math.min(a[1], b[1]),
  z0: Math.min(a[2], b[2]),
  x1: Math.max(a[0], b[0]),
  y1: Math.max(a[1], b[1]),
  z1: Math.max(a[2], b[2]),
  round,
  paint,
  alpha,
  edge,
  from,
})

/** The form's marks (one per cell, in row order) and its decor. */
export function buildParts(inp: SceneInput): Parts {
  const { table: t, form, w, h } = inp
  const decor: Scene = { polys: [], segs: [], labels: [], w, h }
  const marks: Mark[] = []
  const nA = t.across.values.length
  const nD = t.down.values.length
  if (nA === 0 || nD === 0 || w < 40 || h < 40) return { marks, decor }
  const f = frame(t, w, h, form)
  const pw = f.x1 - f.x0
  const ph = f.y1 - f.y0
  const line: Paint = { k: 'line' }
  const across = t.across.values
  const down = t.down.values
  const acrossTime = t.across.dim !== null && TIME_DIMS.has(t.across.dim)
  const grow = Math.min(1, Math.max(0, inp.grow))
  const fade = Math.min(1, Math.max(0, inp.fade))
  const key = (i: number, j: number): string => cellKey(t, i, j)
  // series colours by what the series are (speakers white and violet, D-061)
  const downPaint = (i: number): Paint => paintFor(t.down.dim, down[i]?.key ?? '', i)
  const acrossPaint = (j: number): Paint => paintFor(t.across.dim, across[j]?.key ?? '', j)
  // a solid's 1 px edge only where the solid is large enough to carry one
  const edgeFor = (wd: number, ht: number): number => (Math.min(wd, ht) >= 5 ? fade : 0)

  // across labels under the plot (thinned), down labels left of it (grid forms)
  const acrossLabels = (xAt: (j: number) => number, y: number): void => {
    const k = every(nA, pw, Math.max(...across.map((v) => textW(v.label))))
    for (let j = 0; j < nA; j += k)
      decor.labels.push({
        at: [xAt(j), y, 0],
        text: across[j]?.label ?? '',
        align: 'middle',
        size: 'ui',
        paint: { k: 'text2' },
        alpha: fade,
      })
  }
  const downLabels = (yAt: (i: number) => number, room: number): void => {
    const k = Math.max(1, Math.ceil(14 / Math.max(1, room / nD)))
    for (let i = 0; i < nD; i += k)
      decor.labels.push({
        at: [f.x0 - 8, yAt(i), 0],
        text: down[i]?.label ?? '',
        align: 'end',
        size: 'ui',
        paint: { k: 'text2' },
        alpha: fade,
      })
  }

  if (form === 'table' || form === 'heatmap' || form === 'dots') {
    const cw = pw / nA
    // rows grow to use the page (critic 5A item 11: a few rows filled the top 45 % only), up to a
    // height that still reads as one table; the grid then stands in the middle of the plot
    const rh = Math.min(form === 'table' ? 64 : Math.max(40, Math.min(96, cw * 1.25)), ph / nD)
    const top = f.y1 - (ph - nD * rh) / 2
    const yAt = (i: number): number => top - (i + 0.5) * rh
    const xAt = (j: number): number => f.x0 + (j + 0.5) * cw
    // frame lines of the grid
    decor.segs.push({ a: [f.x0, top, 0], b: [f.x1, top, 0], paint: line, alpha: fade, width: 1 })
    decor.segs.push({
      a: [f.x0, top - nD * rh, 0],
      b: [f.x1, top - nD * rh, 0],
      paint: line,
      alpha: fade,
      width: 1,
    })
    if (form === 'table')
      for (let i = 1; i < nD; i++)
        decor.segs.push({
          a: [f.x0, top - i * rh, 0],
          b: [f.x1, top - i * rh, 0],
          paint: line,
          alpha: 0.5 * fade,
          width: 1,
        })
    const depth = Math.min(cw, rh) * (form === 'heatmap' ? 1.2 : 2.2)
    const showNumbers = form === 'table' && cw >= 6.2 * String(t.max).length + 8 && rh >= 14
    for (let i = 0; i < nD; i++) {
      const row = t.cells[i] ?? []
      for (let j = 0; j < nA; j++) {
        const v = row[j] ?? 0
        const s = scaled(v, t.max, inp.scale)
        const g = staggered(grow, j, nA)
        const cx = xAt(j)
        const cy = yAt(i)
        if (form === 'dots') {
          const r = v > 0 ? Math.sqrt(s) * Math.min(cw, rh) * 0.45 * g : 0
          const th = Math.max(1, r * 0.5)
          marks.push(
            mark(
              key(i, j),
              [cx - r, cy - r, -th / 2],
              [cx + r, cy + r, th / 2],
              dataPaint(0),
              r < 0.4 ? 0 : 0.9 * fade,
              'center',
              1,
            ),
          )
          continue
        }
        const inset = form === 'heatmap' ? 0.5 : 2
        const x0 = cx - cw / 2 + inset
        const x1 = cx + cw / 2 - inset
        const y0 = cy - rh / 2 + inset
        const y1 = cy + rh / 2 - inset
        if (form === 'heatmap') {
          const a = v > 0 ? (0.12 + 0.88 * s) * g : 0.04
          const z = v > 0 ? depth * s * g : 0
          marks.push(mark(key(i, j), [x0, y0, 0], [x1, y1, z], dataPaint(0), a * fade, 'center'))
        } else {
          // table: the number, and a slab under it that rises when the plane is tilted
          const z = depth * 0.6 * s * g
          marks.push(
            mark(
              key(i, j),
              [x0, y0, 0],
              [x1, y1, v > 0 ? z : 0],
              dataPaint(0),
              v > 0 && z > 0.01 ? 0.14 * fade : 0,
              'center',
            ),
          )
          if (showNumbers)
            decor.labels.push({
              at: [cx, cy, z],
              text: v.toLocaleString('en-US'),
              align: 'middle',
              size: 'mono',
              paint: v > 0 ? { k: 'text' } : { k: 'text3' },
              alpha: fade,
            })
        }
      }
    }
    // the across values head the columns of the grid
    acrossLabels(xAt, top + 8)
    downLabels(yAt, nD * rh)
    if (form === 'heatmap') heatScale(t.max, inp.scale, f, h, decor, fade)
    return { marks, decor }
  }

  if (form === 'columns') {
    // one column per across value, stacked by the down values
    const totals = across.map((_, j) => t.cells.reduce((a, r) => a + (r[j] ?? 0), 0))
    const maxT = Math.max(1, ...totals)
    const cw = pw / nA
    const bw = Math.max(1, cw * 0.66)
    const dz = Math.min(bw, 40)
    const xAt = (j: number): number => f.x0 + (j + 0.5) * cw
    axisY(f, maxT, inp.scale, decor, fade)
    const byRow: Mark[][] = Array.from({ length: nD }, () => [])
    for (let j = 0; j < nA; j++) {
      const g = staggered(grow, j, nA)
      const hTot = scaled(totals[j] ?? 0, maxT, inp.scale) * ph * g
      const sum = totals[j] ?? 0
      let y = f.y0
      for (let i = 0; i < nD; i++) {
        const v = t.cells[i]?.[j] ?? 0
        const hh = v > 0 && sum > 0 ? (hTot * v) / sum : 0
        byRow[i]?.push(
          mark(
            key(i, j),
            [xAt(j) - bw / 2, y, -dz / 2],
            [xAt(j) + bw / 2, y + hh, dz / 2],
            downPaint(i),
            hh > 0 ? fade : 0,
            'up',
            0,
            edgeFor(bw, hh),
          ),
        )
        y += hh
      }
    }
    for (const r of byRow) marks.push(...r)
    decor.segs.push({
      a: [f.x0, f.y0, 0],
      b: [f.x1, f.y0, 0],
      paint: { k: 'lineStrong' },
      alpha: fade,
      width: 1,
    })
    acrossLabels(xAt, f.y0 - 14)
    if (t.down.dim !== null)
      legend(
        down.map((d) => d.label),
        down.map((_, i) => downPaint(i)),
        f,
        h,
        decor,
        fade,
      )
    return { marks, decor }
  }

  if (form === 'bars') {
    // one bar per down value, segmented by the across values
    const totals = down.map((_, i) => (t.cells[i] ?? []).reduce((a, b) => a + b, 0))
    const maxT = Math.max(1, ...totals)
    const rh = Math.min(56, ph / nD)
    const bh = Math.max(1, rh * 0.62)
    const dz = Math.min(bh, 30)
    const top = f.y1 - (ph - nD * rh) / 2
    const yAt = (i: number): number => top - (i + 0.5) * rh
    for (let i = 0; i < nD; i++) {
      const g = staggered(grow, i, nD)
      const len = scaled(totals[i] ?? 0, maxT, inp.scale) * (pw - 52) * g
      const sum = totals[i] ?? 0
      let x = f.x0
      for (let j = 0; j < nA; j++) {
        const v = t.cells[i]?.[j] ?? 0
        const ww = v > 0 && sum > 0 ? (len * v) / sum : 0
        // along time the slices alternate between two close colours of the palette, solid either way
        const paint = acrossTime ? dataPaint(j % 2 === 0 ? 0 : 6) : acrossPaint(j)
        marks.push(
          mark(
            key(i, j),
            [x, yAt(i) - bh / 2, -dz / 2],
            [x + ww, yAt(i) + bh / 2, dz / 2],
            paint,
            ww > 0 ? fade : 0,
            'right',
            0,
            acrossTime ? 0 : edgeFor(ww, bh),
          ),
        )
        x += ww
      }
      decor.labels.push({
        at: [x + 6, yAt(i), dz / 2],
        text: (totals[i] ?? 0).toLocaleString('en-US'),
        align: 'start',
        size: 'mono',
        paint: { k: 'text2' },
        alpha: fade * (grow >= 1 ? 1 : 0),
      })
    }
    decor.segs.push({
      a: [f.x0, top, 0],
      b: [f.x0, top - nD * rh, 0],
      paint: { k: 'lineStrong' },
      alpha: fade,
      width: 1,
    })
    downLabels(yAt, nD * rh)
    if (!acrossTime && t.across.dim !== null)
      legend(
        across.map((a) => a.label),
        across.map((_, j) => acrossPaint(j)),
        f,
        h,
        decor,
        fade,
      )
    else if (acrossTime && nA > 0)
      // along time the two alternating colours are slices of time, not two series: the key says so
      legend(
        [
          `one slice per ${(t.across.dim ?? 'month').toLowerCase()}, ${across[0]?.label ?? ''} first`,
          `then ${across[1]?.label ?? ''}, and so on to ${across[nA - 1]?.label ?? ''}`,
        ],
        [dataPaint(0), dataPaint(6)],
        f,
        h,
        decor,
        fade,
      )
    return { marks, decor }
  }

  // waves: one line per down value on a common axis, smoothed; tilted, each is a ribbon at its depth.
  // The marks are the line's points (small discs): they fly in from the last form and the line is drawn
  // through them.
  const sigma = Math.max(0, inp.smoothing) * 4
  const series = down.map((_, i) => smooth(t.cells[i] ?? [], sigma))
  const maxS = Math.max(1e-9, ...series.flat())
  const xAt = (j: number): number => (nA === 1 ? f.x0 + pw / 2 : f.x0 + (j / (nA - 1)) * pw)
  const ribbon = Math.min(26, 220 / Math.max(1, nD))
  const dotR = Math.max(1.2, Math.min(2.6, pw / Math.max(1, nA) / 5))
  axisY(f, maxS, inp.scale, decor, fade)
  decor.segs.push({
    a: [f.x0, f.y0, 0],
    b: [f.x1, f.y0, 0],
    paint: { k: 'lineStrong' },
    alpha: fade,
    width: 1,
  })
  const pointMarks: Mark[][] = Array.from({ length: nD }, () => [])
  for (let i = nD - 1; i >= 0; i--) {
    const s = series[i] ?? []
    const z = -i * ribbon * 1.15
    const pts: V3[] = s.map((v, j) => {
      const g = staggered(grow, j, nA)
      return [xAt(j), f.y0 + scaled(v, maxS, inp.scale) * ph * g, z]
    })
    pts.forEach((p, j) => {
      pointMarks[i]?.push(
        mark(
          key(i, j),
          [p[0] - dotR, p[1] - dotR, z - 0.5],
          [p[0] + dotR, p[1] + dotR, z + 0.5],
          downPaint(i),
          0.95 * fade,
          'up',
          1,
        ),
      )
    })
    for (let j = 0; j + 1 < pts.length; j++) {
      const a = pts[j]
      const b = pts[j + 1]
      if (a === undefined || b === undefined) continue
      // the band under the line (seen frontally a faint wash) and the ribbon going back
      decor.polys.push({
        pts: [a, b, [b[0], f.y0, z], [a[0], f.y0, z]],
        paint: downPaint(i),
        alpha: 0.035 * fade,
        cull: false,
      })
      decor.polys.push({
        pts: [a, b, [b[0], b[1], z - ribbon], [a[0], a[1], z - ribbon]],
        paint: downPaint(i),
        alpha: 0.5 * fade,
        cull: false,
      })
      decor.segs.push({ a, b, paint: downPaint(i), alpha: fade, width: 1.5 })
    }
  }
  for (const r of pointMarks) marks.push(...r)
  acrossLabels(xAt, f.y0 - 14)
  if (t.down.dim !== null)
    legend(
      down.map((d) => d.label),
      down.map((_, i) => downPaint(i)),
      f,
      h,
      decor,
      fade,
    )
  return { marks, decor }
}

/** The polygons of the marks plus the decor: one scene to project. */
export function compose(p: Parts, sides = 16): Scene {
  const polys: Poly[] = [...p.decor.polys]
  for (const m of p.marks) markPolys(m, polys, sides)
  return { ...p.decor, polys }
}

export function buildScene(inp: SceneInput): Scene {
  const p = buildParts(inp)
  return compose(p, sidesFor(p.marks.length))
}

/** Fewer sides for the discs of a large table (frame time, spec 20). */
export function sidesFor(n: number): number {
  return n > 1500 ? 8 : n > 400 ? 12 : 16
}

/** Gridlines and values of the vertical axis (max and half). */
function axisY(f: Frame, max: number, scale: Scale, out: Scene, fade: number): void {
  const marks = scale === 'log' ? [max, Math.round(Math.sqrt(max))] : [max, Math.round(max / 2)]
  for (const m of marks) {
    if (m <= 0) continue
    const y = f.y0 + scaled(m, max, scale) * (f.y1 - f.y0)
    out.segs.push({ a: [f.x0, y, 0], b: [f.x1, y, 0], paint: { k: 'line' }, alpha: 0.6 * fade, width: 1 })
    out.labels.push({
      at: [f.x0 - 6, y, 0],
      text: Math.round(m).toLocaleString('en-US'),
      align: 'end',
      size: 'mono',
      paint: { k: 'text3' },
      alpha: fade,
    })
  }
}

// ------------------------------------------------------------------------------------------------
// morph (09 §3: 1200 ms with stagger, never an empty frame; Calm without overshoot, Off at once)
// ------------------------------------------------------------------------------------------------

/** A planned morph from what stood on screen to a new form or table. */
export interface MorphPlan {
  /** For each target mark, where it starts. */
  from: Mark[]
  to: Mark[]
  /** For each target mark, its start delay as a share of the morph (left to right). */
  delay: number[]
  /** Marks that stood but have no place in the new picture: they shrink and fade where they are. */
  leaving: Mark[]
  oldDecor: Scene | null
  newDecor: Scene
  sides: number
}

/** A mark collapsed to where it grows from (its first appearance). */
function seedOf(m: Mark): Mark {
  if (m.from === 'right') return { ...m, x1: m.x0, z0: 0, z1: 0 }
  if (m.from === 'up') return { ...m, y1: m.y0, z0: 0, z1: 0 }
  const cx = (m.x0 + m.x1) / 2
  const cy = (m.y0 + m.y1) / 2
  return { ...m, x0: cx, x1: cx, y0: cy, y1: cy, z0: 0, z1: 0 }
}
function gone(m: Mark): Mark {
  return { ...seedOf({ ...m, from: 'center' }), alpha: 0 }
}

/**
 * Plan the morph: a target mark whose cell stood before starts from it (a swap of the axes moves every
 * cell to its mirrored place); a new cell starts from the old mark at the same share of the table (a new
 * table is a swarm that re-forms, not a cut); with nothing before, marks grow from their base.
 */
export function planMorph(before: readonly Mark[], oldDecor: Scene | null, next: Parts): MorphPlan {
  const byKey = new Map<string, number>()
  before.forEach((m, i) => byKey.set(m.key, i))
  const used = new Set<number>()
  const from: Mark[] = next.marks.map((m, k) => {
    const hit = byKey.get(m.key)
    if (hit !== undefined) {
      used.add(hit)
      const b = before[hit]
      // an invisible mark of the old form starts where the new one grows from
      return b === undefined || b.alpha <= 0.002 ? { ...seedOf(m), alpha: 0 } : b
    }
    if (before.length === 0) return seedOf(m)
    const idx = Math.min(before.length - 1, Math.floor((k * before.length) / Math.max(1, next.marks.length)))
    const b = before[idx]
    if (b === undefined || b.alpha <= 0.002) return { ...seedOf(m), alpha: 0 }
    used.add(idx)
    return { ...b, key: m.key }
  })
  let minX = Infinity
  let maxX = -Infinity
  for (const m of next.marks) {
    const c = (m.x0 + m.x1) / 2
    minX = Math.min(minX, c)
    maxX = Math.max(maxX, c)
  }
  const span = Math.max(1, maxX - minX)
  const delay = next.marks.map((m, k) => {
    const xn = ((m.x0 + m.x1) / 2 - minX) / span
    // a breath of variation between rows, so a column does not move as one block
    const jitter = ((k * 2654435761) >>> 0) / 4294967296
    return 0.26 * xn + 0.06 * jitter
  })
  const leaving = before.filter((m, i) => !used.has(i) && m.alpha > 0.002)
  return {
    from,
    to: next.marks,
    delay,
    leaving,
    oldDecor,
    newDecor: next.decor,
    sides: sidesFor(next.marks.length),
  }
}

/** Spring response 0→1 over unit time: slightly underdamped in Full (09 §3), critically damped in Calm. */
export function spring(t: number, calm: boolean): number {
  if (t <= 0) return 0
  if (t >= 1) return 1
  if (calm) {
    const w = 8
    return Math.min(1, (1 - (1 + w * t) * Math.exp(-w * t)) / (1 - 9 * Math.exp(-8)))
  }
  const w = 10
  const z = 0.72
  const wd = w * Math.sqrt(1 - z * z)
  return 1 - Math.exp(-z * w * t) * (Math.cos(wd * t) + (z / Math.sqrt(1 - z * z)) * Math.sin(wd * t))
}

const lerp = (a: number, b: number, t: number): number => a + (b - a) * t
const clamp01 = (x: number): number => Math.min(1, Math.max(0, x))

function samePaint(a: Paint, b: Paint): boolean {
  return a.k === b.k && (a.k !== 'data' || (b.k === 'data' && a.i === b.i))
}

export function lerpMark(a: Mark, b: Mark, t: number): Mark {
  const x0 = lerp(a.x0, b.x0, t)
  const x1 = lerp(a.x1, b.x1, t)
  const y0 = lerp(a.y0, b.y0, t)
  const y1 = lerp(a.y1, b.y1, t)
  const ct = clamp01(t)
  return {
    key: b.key,
    x0: Math.min(x0, x1),
    x1: Math.max(x0, x1),
    y0: Math.min(y0, y1),
    y1: Math.max(y0, y1),
    z0: Math.min(lerp(a.z0, b.z0, t), lerp(a.z1, b.z1, t)),
    z1: Math.max(lerp(a.z0, b.z0, t), lerp(a.z1, b.z1, t)),
    round: clamp01(lerp(a.round, b.round, ct)),
    paint: samePaint(a.paint, b.paint) || ct >= 1 ? b.paint : { k: 'mix', a: a.paint, b: b.paint, t: ct },
    alpha: clamp01(lerp(a.alpha, b.alpha, ct)),
    edge: clamp01(lerp(a.edge, b.edge, ct)),
    from: b.from,
  }
}

function faded(sc: Scene, k: number): Scene {
  return {
    ...sc,
    polys: sc.polys.map((p) => ({
      ...p,
      alpha: p.alpha * k,
      ...(p.strokeAlpha !== undefined ? { strokeAlpha: p.strokeAlpha * k } : {}),
    })),
    segs: sc.segs.map((s) => ({ ...s, alpha: s.alpha * k })),
    labels: sc.labels.map((l) => ({ ...l, alpha: l.alpha * k })),
  }
}

/**
 * The picture at progress `u` (0…1) of a morph: every mark on its own staggered spring, the old decor
 * fading out in the first third, the new one fading in over the second half. Returns the scene and the
 * marks as they stand (the start of a morph that interrupts this one).
 */
export function morphAt(p: MorphPlan, u: number, calm: boolean): { scene: Scene; marks: Mark[] } {
  const stag = calm ? 0.5 : 1
  const now: Mark[] = p.to.map((m, k) => {
    const d = (p.delay[k] ?? 0) * stag
    const t = spring(clamp01((u - d) / Math.max(0.05, 1 - 0.32 * stag)), calm)
    const a = p.from[k] ?? m
    return u >= 1 ? m : lerpMark(a, m, t)
  })
  const polys: Poly[] = []
  const oldK = 1 - clamp01(u / 0.32)
  const newK = clamp01((u - 0.45) / 0.55)
  const old = p.oldDecor !== null && oldK > 0 ? faded(p.oldDecor, oldK) : null
  const nu = newK >= 1 ? p.newDecor : faded(p.newDecor, newK)
  if (old !== null) polys.push(...old.polys)
  polys.push(...nu.polys)
  if (u < 1)
    for (const m of p.leaving) markPolys(lerpMark(m, gone(m), spring(clamp01(u / 0.7), true)), polys, p.sides)
  for (const m of now) markPolys(m, polys, p.sides)
  return {
    scene: {
      polys,
      segs: [...(old?.segs ?? []), ...nu.segs],
      labels: [...(old?.labels ?? []), ...nu.labels],
      w: p.newDecor.w,
      h: p.newDecor.h,
    },
    marks: now,
  }
}

// ------------------------------------------------------------------------------------------------
// projection
// ------------------------------------------------------------------------------------------------

/** The camera of the plane (degrees; zoom 1 = the plane fills the view as built; pan in px). */
export interface Cam {
  yaw: number
  pitch: number
  zoom: number
  panX: number
  panY: number
}
export const FRONT: Cam = { yaw: 0, pitch: 0, zoom: 1, panX: 0, panY: 0 }

export interface Face2 {
  pts: [number, number][]
  paint: Paint
  alpha: number
  stroke?: Paint
  strokeAlpha?: number
  /** 0.4…1, light on the face (1 = facing the viewer). */
  shade: number
  depth: number
}
export interface Seg2 {
  a: [number, number]
  b: [number, number]
  paint: Paint
  alpha: number
  width: number
  depth: number
}
export interface Label2 {
  x: number
  y: number
  text: string
  align: 'start' | 'middle' | 'end'
  size: 'label' | 'mono' | 'ui'
  paint: Paint
  alpha: number
}
export interface Projected {
  faces: Face2[]
  segs: Seg2[]
  labels: Label2[]
  w: number
  h: number
}

const RAD = Math.PI / 180

/**
 * Turn the plane by the camera and project it. Seen frontally the projection is exact (orthographic):
 * the picture is the flat chart. Perspective fades in with the tilt (full at 30°), so depth reads as
 * depth while the front view stays pixel-true.
 */
export function project(sc: Scene, cam: Cam, vw: number, vh: number): Projected {
  const cx = sc.w / 2
  const cy = sc.h / 2
  const cyw = Math.cos(cam.yaw * RAD)
  const syw = Math.sin(cam.yaw * RAD)
  const cp = Math.cos(cam.pitch * RAD)
  const sp = Math.sin(cam.pitch * RAD)
  const tilt = Math.max(Math.abs(cam.yaw), Math.abs(cam.pitch))
  const p = Math.min(1, tilt / 30)
  const F = 3.2 * Math.max(sc.w, sc.h)
  const f = p > 1e-4 ? F / p : Infinity
  // a turned plane takes a little less room, so its near corner stays in view
  const zoom = cam.zoom * (1 - 0.16 * p)
  const rot = (v: V3): [number, number, number] => {
    const x = v[0] - cx
    const y = v[1] - cy
    const z = v[2]
    const x1 = x * cyw + z * syw
    const z1 = -x * syw + z * cyw
    const y2 = y * cp - z1 * sp
    const z2 = y * sp + z1 * cp
    return [x1, y2, z2]
  }
  const toScreen = (r: [number, number, number]): [number, number] => {
    const s = Number.isFinite(f) ? f / Math.max(1, f - r[2]) : 1
    return [vw / 2 + cam.panX + r[0] * s * zoom, vh / 2 + cam.panY - r[1] * s * zoom]
  }
  const faces: Face2[] = []
  for (const q of sc.polys) {
    if (q.alpha <= 0.001 || q.pts.length < 3) continue
    const r = q.pts.map(rot)
    // normal of the turned face (counter-clockwise seen from outside = facing +z)
    const a = r[0]
    const b = r[1]
    const c = r[2]
    if (a === undefined || b === undefined || c === undefined) continue
    const ux = b[0] - a[0]
    const uy = b[1] - a[1]
    const uz = b[2] - a[2]
    const vx = c[0] - a[0]
    const vy = c[1] - a[1]
    const vz = c[2] - a[2]
    let nx = uy * vz - uz * vy
    let ny = uz * vx - ux * vz
    let nz = ux * vy - uy * vx
    const len = Math.hypot(nx, ny, nz) || 1
    nx /= len
    ny /= len
    nz /= len
    // facing away (closed solids), or seen edge-on: no area on screen
    if ((q.cull && nz <= 1e-6) || Math.abs(nz) <= 1e-6) continue
    const facing = q.cull ? nz : Math.abs(nz)
    // light from the viewer and a little from above: tops brighter than sides
    const shade = Math.min(1, Math.max(0.4, 0.62 + 0.38 * facing + 0.12 * ny * Math.sign(nz || 1)))
    let depth = 0
    for (const v of r) depth += v[2]
    faces.push({
      pts: r.map(toScreen),
      paint: q.paint,
      alpha: q.alpha,
      ...(q.stroke !== undefined ? { stroke: q.stroke, strokeAlpha: q.strokeAlpha ?? 1 } : {}),
      shade: facing > 0.9999 ? 1 : shade,
      depth: depth / r.length,
    })
  }
  faces.sort((x, y) => x.depth - y.depth)
  const segs: Seg2[] = sc.segs.map((s) => {
    const a = rot(s.a)
    const b = rot(s.b)
    return {
      a: toScreen(a),
      b: toScreen(b),
      paint: s.paint,
      alpha: s.alpha,
      width: s.width,
      depth: (a[2] + b[2]) / 2,
    }
  })
  const labels: Label2[] = sc.labels.map((l) => {
    const [x, y] = toScreen(rot(l.at))
    return { x, y, text: l.text, align: l.align, size: l.size, paint: l.paint, alpha: l.alpha }
  })
  return { faces, segs, labels, w: vw, h: vh }
}
