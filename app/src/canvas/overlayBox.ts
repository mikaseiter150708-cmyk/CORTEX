// The box of an SVG overlay over the canvas (spec 20 §3.3). An element that lies over the composited
// canvas gets a layer of its own, and WebKit keeps one to four backing stores of the layer's size for
// it — 17 MB each for a full-canvas SVG at 2x. An overlay whose drawing covers only part of the canvas
// sits in a box around it: whole CSS px (so it is rasterised exactly as on the full canvas), with slack
// so a moving drawing does not move the box every frame, and with a size in steps of 64 px that
// changes as seldom as it can: a new size is a new backing store, and WebKit keeps the old ones for a
// while (a box that followed the drawing's size made the full-load peak higher, not lower). The box
// may reach past the canvas, whose zone clips it; only the part of the drawing on the canvas counts.

export interface OverlayBox {
  x: number
  y: number
  w: number
  h: number
}

/** room around the drawing before the box has to move, in CSS px */
const SLACK = 40
/** the box's size goes in these steps, in CSS px */
const STEP = 64

const size = (need: number): number => Math.ceil((need + 2 * SLACK) / STEP) * STEP

/** Fits `box` to the drawing's extent [x0, x1] × [y0, y1] (CSS px on a canvas of w × h); true when the
 *  box changed and the element has to be moved. Leaves the box alone when there is nothing on the
 *  canvas. */
export function fitBox(
  box: OverlayBox,
  x0: number,
  y0: number,
  x1: number,
  y1: number,
  w: number,
  h: number,
): boolean {
  const nx = Math.max(0, Math.floor(x0))
  const ny = Math.max(0, Math.floor(y0))
  const nr = Math.min(w, Math.ceil(x1))
  const nb = Math.min(h, Math.ceil(y1))
  if (!(nr > nx && nb > ny)) return false
  const fits = nx >= box.x && ny >= box.y && nr <= box.x + box.w && nb <= box.y + box.h
  const fw = size(nr - nx)
  const fh = size(nb - ny)
  // much larger than the drawing needs: smaller (one step of room, so it does not swing to and fro)
  const loose = fw + STEP < box.w || fh + STEP < box.h
  if (fits && !loose) return false
  // the same size if it still holds the drawing with its slack, so only the position changes
  if (loose || fw > box.w || fh > box.h) {
    box.w = fw
    box.h = fh
  }
  box.x = Math.floor((nx + nr - box.w) / 2)
  box.y = Math.floor((ny + nb - box.h) / 2)
  return true
}

/** Puts an absolutely placed element on its box. */
export function placeBox(el: HTMLElement | SVGElement, box: OverlayBox): void {
  el.style.left = `${String(box.x)}px`
  el.style.top = `${String(box.y)}px`
  el.style.width = `${String(box.w)}px`
  el.style.height = `${String(box.h)}px`
}

/**
 * The left edge of a hover box kept clear of a panel over the canvas's left side (the lens): a box
 * that would slip under the panel goes to the other side of its point, 24 px away (09 §1.11: it never
 * covers the point), or, without room there, stands just right of the panel. `minX` is the panel's
 * right edge in canvas px (0: no panel).
 */
export function clearOfPanel(left: number, bw: number, px: number, minX: number, w: number): number {
  if (left >= minX) return left
  const other = px + 24
  if (other + bw <= w - 8) return other
  return Math.max(minX, Math.min(left, w - bw - 8))
}

/** The right edge (canvas px) of the panels that float over the canvas's left part, 0 when none. */
export function leftPanelEdge(canvas: HTMLElement): number {
  const c = canvas.getBoundingClientRect()
  let edge = 0
  for (const el of document.querySelectorAll('[data-label-block], [data-canvas-inset="left"]')) {
    const r = el.getBoundingClientRect()
    if (r.width <= 0 || r.height <= 0) continue
    // only a panel on the left third, over the canvas's height
    if (r.left - c.left > c.width / 3 || r.right <= c.left) continue
    edge = Math.max(edge, r.right - c.left + 8)
  }
  return edge
}
