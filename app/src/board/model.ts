// The canvas board's geometry without a screen (02 §3.2, §3.4): the camera (0.05×–4×, zoom about a
// point), culling with a grid index so only cards in view are drawn (5,000 cards at 60 fps), the
// level of detail (contents only from 0.4×), where an arrow leaves and enters a card, and the 800 ms
// morph of Arrange.

export interface Camera {
  x: number
  y: number
  zoom: number
}

export interface Rect {
  id: string
  x: number
  y: number
  width: number
  height: number
}

export const ZOOM_MIN = 0.05
export const ZOOM_MAX = 4
/** Below this zoom cards are drawn as plain rectangles (02 §3.4). */
export const DETAIL_ZOOM = 0.4
/** Arrange morphs the cards in this long (02 §3.2). */
export const MORPH_MS = 800

const clamp = (v: number, a: number, b: number): number => Math.min(b, Math.max(a, v))

/** Screen point → board point. */
export function toBoard(c: Camera, sx: number, sy: number): { x: number; y: number } {
  return { x: (sx - c.x) / c.zoom, y: (sy - c.y) / c.zoom }
}

/** Zoom by `factor` keeping the board point under the screen point (sx, sy) in place. */
export function zoomAt(c: Camera, factor: number, sx: number, sy: number): Camera {
  const zoom = clamp(c.zoom * factor, ZOOM_MIN, ZOOM_MAX)
  const p = toBoard(c, sx, sy)
  return { zoom, x: sx - p.x * zoom, y: sy - p.y * zoom }
}

/** A camera that shows every card in a viewport of `w` × `h` (with a margin). */
export function fit(rects: Rect[], w: number, h: number, margin = 48): Camera {
  if (rects.length === 0) return { x: w / 2, y: h / 2, zoom: 1 }
  const x0 = Math.min(...rects.map((r) => r.x))
  const y0 = Math.min(...rects.map((r) => r.y))
  const x1 = Math.max(...rects.map((r) => r.x + r.width))
  const y1 = Math.max(...rects.map((r) => r.y + r.height))
  const zoom = clamp(
    Math.min((w - 2 * margin) / Math.max(1, x1 - x0), (h - 2 * margin) / Math.max(1, y1 - y0)),
    ZOOM_MIN,
    1,
  )
  return { zoom, x: (w - (x1 - x0) * zoom) / 2 - x0 * zoom, y: (h - (y1 - y0) * zoom) / 2 - y0 * zoom }
}

/** Zoom at which a preview opens: its card texts read (critic 8A C3: unreadable at 42 %). */
export const PREVIEW_ZOOM = 0.8

/**
 * Where the camera goes when a fill preview arrives (critic 8A C5: it started half-way down an empty
 * board): at the preview's top left, its first phase heading in view. The whole preview when it fits
 * at a readable zoom; else from its first phase at [`PREVIEW_ZOOM`], the rest a pan to the right.
 */
export function previewCamera(rects: Rect[], w: number, h: number, margin = 48): Camera {
  if (rects.length === 0) return { x: w / 2, y: h / 2, zoom: 1 }
  const x0 = Math.min(...rects.map((r) => r.x))
  const y0 = Math.min(...rects.map((r) => r.y))
  const all = fit(rects, w, h, margin)
  if (all.zoom >= PREVIEW_ZOOM) return all
  const zoom = clamp(Math.min(PREVIEW_ZOOM, (h - 2 * margin) / 300), DETAIL_ZOOM, 1)
  return { zoom, x: margin - x0 * zoom, y: margin - y0 * zoom }
}

/** The board's card count as the picker, the footer and the screen reader say it: cards, never frames
 *  (critic 8A C4: the picker said 0, the footer 4 — the four were group frames), and while a preview
 *  stands, its cards too ("· 60 in the preview", the same number as the preview's own line). */
export function countLine(cards: number, preview: number | null): string {
  const n = `${cards.toLocaleString('en')} card${cards === 1 ? '' : 's'}`
  return preview === null ? n : `${n} · ${preview.toLocaleString('en')} in the preview`
}

/** A grid index of rectangles (cells of `size` board pixels) for fast culling. */
export class Grid {
  private readonly cells = new Map<string, Rect[]>()
  constructor(
    rects: Rect[],
    private readonly size = 1024,
  ) {
    for (const r of rects) {
      for (let i = Math.floor(r.x / size); i <= Math.floor((r.x + r.width) / size); i++)
        for (let j = Math.floor(r.y / size); j <= Math.floor((r.y + r.height) / size); j++) {
          const k = `${String(i)},${String(j)}`
          const list = this.cells.get(k)
          if (list === undefined) this.cells.set(k, [r])
          else list.push(r)
        }
    }
  }

  /** Rectangles that touch the board area [x0, x1] × [y0, y1]. */
  query(x0: number, y0: number, x1: number, y1: number): Rect[] {
    const seen = new Set<string>()
    const out: Rect[] = []
    const s = this.size
    // a view wider than 64 × 64 cells is scanned through all cells instead of cell by cell
    const ci = Math.floor(x1 / s) - Math.floor(x0 / s)
    const cj = Math.floor(y1 / s) - Math.floor(y0 / s)
    const take = (r: Rect): void => {
      if (seen.has(r.id)) return
      if (r.x > x1 || r.y > y1 || r.x + r.width < x0 || r.y + r.height < y0) return
      seen.add(r.id)
      out.push(r)
    }
    if (ci * cj > 4096) {
      for (const list of this.cells.values()) for (const r of list) take(r)
      return out
    }
    for (let i = Math.floor(x0 / s); i <= Math.floor(x1 / s); i++)
      for (let j = Math.floor(y0 / s); j <= Math.floor(y1 / s); j++)
        for (const r of this.cells.get(`${String(i)},${String(j)}`) ?? []) take(r)
    return out
  }
}

/** The board area a camera shows in a `w` × `h` viewport. */
export function viewArea(c: Camera, w: number, h: number): [number, number, number, number] {
  const a = toBoard(c, 0, 0)
  const b = toBoard(c, w, h)
  return [a.x, a.y, b.x, b.y]
}

export type Side = 'top' | 'right' | 'bottom' | 'left'

/** The middle of one side of a card. */
export function anchor(r: Rect, side: Side): { x: number; y: number } {
  switch (side) {
    case 'top':
      return { x: r.x + r.width / 2, y: r.y }
    case 'bottom':
      return { x: r.x + r.width / 2, y: r.y + r.height }
    case 'left':
      return { x: r.x, y: r.y + r.height / 2 }
    default:
      return { x: r.x + r.width, y: r.y + r.height / 2 }
  }
}

/** The sides an arrow from `a` to `b` leaves and enters by (unless the file names them). */
export function sides(a: Rect, b: Rect): [Side, Side] {
  const dx = b.x + b.width / 2 - (a.x + a.width / 2)
  const dy = b.y + b.height / 2 - (a.y + a.height / 2)
  if (Math.abs(dx) >= Math.abs(dy)) return dx >= 0 ? ['right', 'left'] : ['left', 'right']
  return dy >= 0 ? ['bottom', 'top'] : ['top', 'bottom']
}

/** The side of a card nearest to a board point within `edge` pixels, or null inside. */
export function nearSide(r: Rect, x: number, y: number, edge: number): Side | null {
  const d: [Side, number][] = [
    ['left', Math.abs(x - r.x)],
    ['right', Math.abs(r.x + r.width - x)],
    ['top', Math.abs(y - r.y)],
    ['bottom', Math.abs(r.y + r.height - y)],
  ]
  d.sort((p, q) => p[1] - q[1])
  const best = d[0]
  return best !== undefined && best[1] <= edge ? best[0] : null
}

/** Ease in and out (the morph's curve). */
export function ease(t: number): number {
  const x = clamp(t, 0, 1)
  return x < 0.5 ? 4 * x * x * x : 1 - (-2 * x + 2) ** 3 / 2
}

/** Positions `t` of the way from `from` to `to` (cards only in `to` appear at their place). */
export function morph(from: Map<string, Rect>, to: Rect[], t: number): Rect[] {
  const k = ease(t)
  return to.map((r) => {
    const f = from.get(r.id)
    if (f === undefined) return r
    return {
      ...r,
      x: f.x + (r.x - f.x) * k,
      y: f.y + (r.y - f.y) * k,
      width: f.width + (r.width - f.width) * k,
      height: f.height + (r.height - f.height) * k,
    }
  })
}

/** The frame around chosen cards (`⌘G`): 40 px around, 60 px above for the label. */
export function frameOf(rects: Rect[]): { x: number; y: number; width: number; height: number } | null {
  if (rects.length === 0) return null
  const x0 = Math.min(...rects.map((r) => r.x)) - 40
  const y0 = Math.min(...rects.map((r) => r.y)) - 60
  const x1 = Math.max(...rects.map((r) => r.x + r.width)) + 40
  const y1 = Math.max(...rects.map((r) => r.y + r.height)) + 40
  return { x: x0, y: y0, width: x1 - x0, height: y1 - y0 }
}

/** Object ids in dropped text (`rec_…`, `note_…`, `ent_…`, …) as references. */
export function refsInDrop(text: string): { type: string; id: string }[] {
  const kinds: Record<string, string> = {
    rec: 'record',
    note: 'note',
    ent: 'entity',
    les: 'lesson',
    dec: 'decision',
    dir: 'direction',
    dead: 'dead_end',
  }
  const out: { type: string; id: string }[] = []
  for (const m of text.matchAll(/\b(rec|note|ent|les|dec|dir|dead)_[0-9A-Z]{26}\b/g)) {
    const type = kinds[m[1] ?? '']
    if (type !== undefined && !out.some((o) => o.id === m[0])) out.push({ type, id: m[0] })
  }
  return out
}

/** A link type as words: `relates_to` → "relates to" (critic 8A C2: no raw identifiers). */
export function relName(rel: string): string {
  return rel.replace(/_/g, ' ')
}

/** Where an arrow's name stands: on the middle of the arrow when the arrow is long enough to hold
 *  it; else above the two cards (or beside them for an up-down arrow) with a leader to the arrow, so
 *  the name never covers card text (critic 8A C1). */
export function labelSpot(
  p: { x: number; y: number },
  q: { x: number; y: number },
  f: Rect,
  t: Rect,
  text: string,
): { x: number; y: number; leader: boolean } {
  const w = text.length * 7 + 18
  const mid = { x: (p.x + q.x) / 2, y: (p.y + q.y) / 2 }
  const across = Math.abs(q.x - p.x) >= Math.abs(q.y - p.y)
  const room = across ? Math.abs(q.x - p.x) : Math.abs(q.y - p.y)
  if (room >= (across ? w : 22) + 16) return { ...mid, leader: false }
  if (across) return { x: mid.x, y: Math.min(f.y, t.y) - 16, leader: true }
  return { x: Math.max(f.x + f.width, t.x + t.width) + w / 2 + 12, y: mid.y, leader: true }
}
