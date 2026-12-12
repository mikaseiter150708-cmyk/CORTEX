// Draws the AI's moments over the canvas (09 §9.7, §9.8, §9.10, §9.16, §9.17) from `fx.ts`, once per
// engine frame: the searchlight cone, the sparks running from hit to hit, the faint lines from what is
// read to the quote, the lines from citation chips to their points, the pink lesson flash and ring.
// The big quote and its counter are DOM (crisp text), the rest a 2D canvas that exists only while
// something draws (spec 20 §3.3). Calm and Off follow 09 §8.5.
import { useEffect, useRef, type ReactElement } from 'react'
import { useViz } from '../canvas/vizStore'
import { addKeepOut, type KeepRect } from '../canvas/keepOut'
import { vizIndex } from '../canvas/vizIndex'
import {
  ABORT_FX,
  ABORT_THINK,
  LESSON_LIFE,
  abortFade,
  abortFx,
  leanTowards,
  LINE_LIFE,
  THINK_MAX,
  THINK_MIN,
  bolt,
  rng,
  screenAt,
  screenOf,
  settle,
  useAiFx,
  type Lesson,
  type Think,
} from './fx'
import { Banners } from './Banner'
import { LitMarks } from './LitMarks'
import { scrambledIn } from './scramble'
import s from './ai.module.css'

type Motion = 'full' | 'calm' | 'off'
const clamp = (x: number, a = 0, b = 1): number => Math.min(b, Math.max(a, x))
const smooth = (x: number): number => {
  const t = clamp(x)
  return t * t * (3 - 2 * t)
}

export { scrambled } from './scramble'

/** How many entries the counter says at `t` (it counts up while sparks run, 09 §9.7). */
export function readsAt(th: Think, t: number): number {
  if (th.hitsAt === null) return 0
  return Math.min(th.hits.length, Math.floor(Math.max(0, t - th.hitsAt) * 160))
}

/** When the thinking ends on screen (quote, sparks, cone), seconds after its start. */
export function thinkEnd(th: Think): number {
  const done = th.doneAt === null ? th.t0 + THINK_MAX : th.doneAt
  return clamp(done - th.t0, THINK_MIN, THINK_MAX) + 0.6 + 0.5
}

/** The points within `r` of the point with the most such neighbours (best first wins a tie). */
export function densest(pts: readonly [number, number][], r: number): [number, number][] {
  let best: [number, number][] = []
  for (const p of pts) {
    const near = pts.filter((q) => Math.hypot(q[0] - p[0], q[1] - p[1]) <= r)
    if (near.length > best.length) best = near
  }
  return best
}

/** The order the sparks run in (09 §9.7 "from hit i to hit i+1 along the shortest path"): from the
 *  best hit always on to the nearest one not yet reached, so the pulses run as a chain through
 *  neighbouring points instead of jumping across the canvas (critic round 1: "a handful of dots"). */
export function chainOrder(pts: readonly [number, number][]): number[] {
  const n = pts.length
  if (n === 0) return []
  const used = new Uint8Array(n)
  const out = [0]
  used[0] = 1
  for (let k = 1; k < n; k++) {
    const a = pts[out[k - 1] ?? 0] ?? [0, 0]
    let best = -1
    let bd = Infinity
    for (let j = 0; j < n; j++) {
      if (used[j] === 1) continue
      const b = pts[j] ?? [0, 0]
      const d = (b[0] - a[0]) ** 2 + (b[1] - a[1]) ** 2
      if (d < bd) {
        bd = d
        best = j
      }
    }
    used[best] = 1
    out.push(best)
  }
  return out
}

/** A polyline through the points. */
function trace(g: CanvasRenderingContext2D, pts: readonly [number, number][]): void {
  pts.forEach(([x, y], i) => {
    if (i === 0) g.moveTo(x, y)
    else g.lineTo(x, y)
  })
}

function cssVar(el: Element, name: string): string {
  return getComputedStyle(el).getPropertyValue(name).trim()
}

/** The hits on screen, best first, one per 5-px cell: hits that fall on the same spot would make the
 *  chain hop inside a few pixels (critic round 2: "a hop inside ~30 px"). */
export function hitPoints(hits: Int32Array): [number, number][] {
  const pts: [number, number][] = []
  const seen = new Set<number>()
  for (const o of hits) {
    const p = screenOf(o)
    if (p === null) continue
    const key = Math.round(p[0] / 5) * 100_003 + Math.round(p[1] / 5)
    if (seen.has(key)) continue
    seen.add(key)
    pts.push(p)
  }
  return pts
}

/** The searchlight (09 §9.17): a wedge from a point 15 % above the canvas, straight over the cluster,
 *  that opens to the cluster's ellipse; a vertical gradient (top 0.6×, at the cluster 1×) and a soft
 *  edge from six nested wedges (no canvas blur filter, which cost frames). */
function drawWedge(
  g: CanvasRenderingContext2D,
  cx: number,
  cy: number,
  rx: number,
  ry: number,
  h: number,
  fade: number,
): void {
  const apex: [number, number] = [cx, -0.15 * h]
  g.save()
  g.globalCompositeOperation = 'lighter'
  // six nested wedges, each a sixth of the light: a soft edge (8 % of the cone) without bands
  const k = 1 / 6
  const grad = g.createLinearGradient(0, apex[1], 0, cy + ry)
  grad.addColorStop(0, `rgba(255,255,255,${String(0.12 * 0.6 * fade * k)})`)
  grad.addColorStop(1, `rgba(255,255,255,${String(0.12 * fade * k)})`)
  g.fillStyle = grad
  for (const grow of [1.0, 0.95, 0.9, 0.85, 0.8, 0.75]) {
    g.beginPath()
    g.moveTo(apex[0], apex[1])
    g.lineTo(cx + rx * grow, cy)
    g.ellipse(cx, cy, rx * grow, ry * grow, 0, 0, Math.PI)
    g.lineTo(apex[0], apex[1])
    g.closePath()
    g.fill()
  }
  g.restore()
}

function drawThink(
  g: CanvasRenderingContext2D,
  th: Think,
  t: number,
  w: number,
  h: number,
  motion: Motion,
  ink: string,
): void {
  if (th.waiting === true) return
  const age = t - th.t0
  const end = thinkEnd(th)
  if (age > end) return
  // the searchlight fades in 500 ms at the end; Esc fades everything in 200 ms
  const out = (1 - smooth((age - (end - 0.5)) / 0.5)) * abortFade(th.abortAt, t, ABORT_THINK)
  const pts = hitPoints(th.hits)
  // ---- searchlight (09 §9.17): a wedge from 15 % above the top to the ellipse of the hit cluster —
  // the densest group among the best 40 hits (the cluster with the highest summed score)
  if (motion !== 'off' && pts.length > 0) {
    const cluster = densest(pts.slice(0, 40), 0.16 * Math.min(w, h))
    let x0 = Infinity
    let x1 = -Infinity
    let y0 = Infinity
    let y1 = -Infinity
    for (const [x, y] of cluster) {
      x0 = Math.min(x0, x)
      x1 = Math.max(x1, x)
      y0 = Math.min(y0, y)
      y1 = Math.max(y1, y)
    }
    const cx = (x0 + x1) / 2
    const cy = (y0 + y1) / 2
    // at least a tenth of the canvas wide: a cone over a single point read as a straight column
    const rx = Math.max(0.1 * Math.min(w, h), (x1 - x0) / 2 + 24)
    const ry = Math.max(0.35 * Math.max(0.1 * Math.min(w, h), 24), (y1 - y0) / 2 + 16)
    const fade = (motion === 'calm' ? 1 : smooth((age - 0.2) / 0.5)) * out
    // the camera leans towards the cluster from 200 ms (Full only; 09 §2.4, §9.17 "Calm: no lean")
    if (motion === 'full' && age >= 0.2 && th.abortAt === undefined && th.doneAt === null)
      leanTowards(cx, cy, w, h)
    if (fade > 0) drawWedge(g, cx, cy, rx, ry, h, fade)
  }
  if (th.hitsAt === null) return
  const since = t - th.hitsAt
  const sparksEnd =
    (th.doneAt === null ? th.t0 + THINK_MAX : Math.max(th.doneAt, th.t0 + THINK_MIN)) + 0.6 - th.hitsAt
  const stopSparks = clamp(1 - (since - sparksEnd) / 0.3)
  // ---- reached hits glow (impulse 2.5×, decay 900 ms); Calm: they light one after another, 40 ms apart
  const step = motion === 'full' ? 0.06 : 0.04
  g.save()
  g.globalCompositeOperation = 'lighter'
  pts.forEach(([x, y], i) => {
    const reached = since - i * step
    if (reached < 0) return
    const glow = motion === 'off' ? 0.6 : 0.35 + 1.5 * Math.exp(-reached / 0.9)
    g.fillStyle = `rgba(255,255,255,${String(Math.min(1, 0.22 * glow) * out)})`
    g.beginPath()
    g.arc(x, y, 2 + 2.5 * Math.exp(-reached / 0.9), 0, Math.PI * 2)
    g.fill()
  })
  // ---- faint lines from what is read to the canvas middle under the quote (α 0.15); a question typed
  // in the column has no quote, so nothing to draw them to
  if (motion !== 'off' && th.quote) {
    const mid: [number, number] = [w / 2, h * 0.5 + 40]
    g.strokeStyle = `rgba(255,255,255,${String(0.15 * out)})`
    g.lineWidth = 1
    g.beginPath()
    pts.slice(0, Math.min(pts.length, 1 + Math.floor(since / step))).forEach(([x, y]) => {
      g.moveTo(x, y)
      g.lineTo(mid[0], mid[1])
    })
    g.stroke()
  }
  // ---- sparks: a 12-px light pulse from hit i to hit i+1 on an arc, 2.4 units/s (here in px: the
  // hop takes 0.18–0.6 s); at most 64 at once, count ≈ min(200, 8 · log2(1 + reads)) — Full only
  if (motion === 'full' && stopSparks > 0) {
    const chain = chainOrder(pts).map((k): [number, number] => pts[k] ?? [0, 0])
    const n = Math.min(chain.length - 1, 200, Math.round(8 * Math.log2(1 + chain.length)))
    let live = 0
    for (let i = 0; i < n && live < 64; i++) {
      const a = chain[i]
      const b = chain[i + 1]
      if (a === undefined || b === undefined) continue
      const start = i * step
      const len = Math.hypot(b[0] - a[0], b[1] - a[1])
      const dur = clamp(len / 900, 0.18, 0.6)
      const u = (since - start) / dur
      if (u < 0 || u > 1) continue
      live++
      // a gentle arc: the control point lifts off the straight line by a fifth of its length
      const cxp = (a[0] + b[0]) / 2 - (b[1] - a[1]) * 0.2
      const cyp = (a[1] + b[1]) / 2 + (b[0] - a[0]) * 0.2
      const at = (k: number): [number, number] => {
        const v = clamp(k)
        return [
          (1 - v) * (1 - v) * a[0] + 2 * (1 - v) * v * cxp + v * v * b[0],
          (1 - v) * (1 - v) * a[1] + 2 * (1 - v) * v * cyp + v * v * b[1],
        ]
      }
      const head = at(u)
      const tail = at(u - 12 / Math.max(12, len))
      // bloom-strong (09 §9.7): the pulse carries a halo, so the chain reads from hit to hit — a wide
      // faint disc under the head instead of a canvas shadow (a shadow blur per spark cost frames)
      g.fillStyle = `rgba(255,255,255,${String(0.16 * stopSparks)})`
      g.beginPath()
      g.arc(head[0], head[1], 9, 0, Math.PI * 2)
      g.fill()
      const grad = g.createLinearGradient(tail[0], tail[1], head[0], head[1])
      grad.addColorStop(0, 'rgba(255,255,255,0)')
      grad.addColorStop(1, `rgba(255,255,255,${String(0.95 * stopSparks)})`)
      g.strokeStyle = grad
      g.lineWidth = 2.5
      g.beginPath()
      g.moveTo(tail[0], tail[1])
      g.lineTo(head[0], head[1])
      g.stroke()
      g.fillStyle = ink
      g.beginPath()
      g.arc(head[0], head[1], 2.2, 0, Math.PI * 2)
      g.fill()
      // the hop's faint trail: where the pulse has run since hit i (the chain stays visible)
      g.strokeStyle = `rgba(255,255,255,${String(0.18 * stopSparks * (1 - u))})`
      g.lineWidth = 1
      g.beginPath()
      g.moveTo(a[0], a[1])
      for (let k = 1; k <= 12; k++) {
        const q = at((u * k) / 12)
        g.lineTo(q[0], q[1])
      }
      g.stroke()
    }
  }
  g.restore()
}

/** How far a source line bows away from the straight chord (share of its length): a clear arc from
 *  the chip to its point, not a straight line across the canvas (critic round 3). */
const LINE_BOW = 0.3

function drawLines(g: CanvasRenderingContext2D, root: DOMRect, t: number, motion: Motion): void {
  for (const l of useAiFx.getState().lines) {
    const age = t - l.t0
    if (age < 0 || age > LINE_LIFE) continue
    const gone = abortFade(l.abortAt, t, ABORT_FX)
    if (gone <= 0) continue
    const p = screenOf(l.oid)
    const chip = document.querySelector<HTMLElement>(`[data-chip="${l.chip}"]`)
    if (p === null) continue
    // the point flashes (impulse 2×)
    const flash = motion === 'off' ? 0.5 : 1 + Math.exp(-age / 0.3)
    g.save()
    g.globalCompositeOperation = 'lighter'
    g.fillStyle = `rgba(255,255,255,${String(0.5 * Math.min(1, flash / 2) * gone)})`
    g.beginPath()
    g.arc(p[0], p[1], 2.5 * flash, 0, Math.PI * 2)
    g.fill()
    g.restore()
    if (motion !== 'full' || chip === null) continue
    const r = chip.getBoundingClientRect()
    const a: [number, number] = [r.left - root.left, r.top - root.top + r.height / 2]
    const draw = clamp(age / 0.26)
    const alpha = 0.6 * (1 - clamp((age - 0.26 - 0.9) / 0.4)) * gone
    // a point outside the canvas: an arrow at the edge shows where it is
    const inside = p[0] >= 0 && p[1] >= 0 && p[0] <= root.width && p[1] <= root.height
    const end: [number, number] = inside
      ? p
      : [clamp(p[0], 8, root.width - 8), clamp(p[1], 8, root.height - 8)]
    // a gentle bow from the chip to the point, bright at both ends and faint in the middle, so it
    // reads as "this chip, that point" and not as a hard diagonal through the brain (critic round 2)
    // the bow leans towards the middle of the canvas, never out of the picture
    const mid: [number, number] = [(a[0] + end[0]) / 2, (a[1] + end[1]) / 2]
    const nx = -(end[1] - a[1])
    const ny = end[0] - a[0]
    const toward = (root.width / 2 - mid[0]) * nx + (root.height / 2 - mid[1]) * ny >= 0 ? 1 : -1
    const ctl: [number, number] = [mid[0] + nx * LINE_BOW * toward, mid[1] + ny * LINE_BOW * toward]
    const at = (k: number): [number, number] => [
      (1 - k) * (1 - k) * a[0] + 2 * (1 - k) * k * ctl[0] + k * k * end[0],
      (1 - k) * (1 - k) * a[1] + 2 * (1 - k) * k * ctl[1] + k * k * end[1],
    ]
    const head = at(draw)
    const grad = g.createLinearGradient(a[0], a[1], end[0], end[1])
    // seen at the chip and at its point; through the middle of the brain only while it is drawn
    const middle = draw < 1 ? alpha * 0.3 : 0
    grad.addColorStop(0, `rgba(255,255,255,${String(alpha)})`)
    grad.addColorStop(0.15, `rgba(255,255,255,${String(alpha * 0.4)})`)
    grad.addColorStop(0.35, `rgba(255,255,255,${String(middle)})`)
    grad.addColorStop(0.65, `rgba(255,255,255,${String(middle)})`)
    grad.addColorStop(0.85, `rgba(255,255,255,${String(alpha * 0.6)})`)
    grad.addColorStop(1, `rgba(255,255,255,${String(alpha)})`)
    g.strokeStyle = grad
    g.lineWidth = 1
    g.beginPath()
    g.moveTo(a[0], a[1])
    for (let k = 1; k <= 24; k++) {
      const q = at((draw * k) / 24)
      g.lineTo(q[0], q[1])
    }
    g.stroke()
    // the drawing tip while it runs
    if (draw < 1) {
      g.fillStyle = `rgba(255,255,255,${String(alpha)})`
      g.beginPath()
      g.arc(head[0], head[1], 1.6, 0, Math.PI * 2)
      g.fill()
    }
    g.strokeStyle = `rgba(255,255,255,${String(alpha)})`
    if (!inside && draw >= 1) {
      const ang = Math.atan2(p[1] - end[1], p[0] - end[0])
      g.beginPath()
      g.moveTo(end[0] + Math.cos(ang) * 6, end[1] + Math.sin(ang) * 6)
      g.lineTo(end[0] + Math.cos(ang + 2.5) * 6, end[1] + Math.sin(ang + 2.5) * 6)
      g.lineTo(end[0] + Math.cos(ang - 2.5) * 6, end[1] + Math.sin(ang - 2.5) * 6)
      g.closePath()
      g.fillStyle = g.strokeStyle
      g.fill()
    }
  }
}

/** Where an off-screen point meets the canvas edge (8 px in), on the line from the middle to it. */
export function edgeOf(p: [number, number], w: number, h: number): [number, number] {
  const cx = w / 2
  const cy = h / 2
  const dx = p[0] - cx
  const dy = p[1] - cy
  const sx = dx === 0 ? Infinity : (w / 2 - 8) / Math.abs(dx)
  const sy = dy === 0 ? Infinity : (h / 2 - 8) / Math.abs(dy)
  const k = Math.min(1, sx, sy)
  return [cx + dx * k, cy + dy * k]
}

const inside = (p: [number, number], w: number, h: number): boolean =>
  p[0] >= 0 && p[1] >= 0 && p[0] <= w && p[1] <= h

/** The two ends of the lesson flash on screen (09 §9.10): from the record to the node; an end outside
 *  the view moves to the canvas edge (the flash strikes in from there) and `arrow` points at the node. */
export function lessonEnds(
  from: [number, number] | null,
  to: [number, number] | null,
  w: number,
  h: number,
): { a: [number, number]; b: [number, number]; arrow: number | null } | null {
  if (to === null) return null
  const b = inside(to, w, h) ? to : edgeOf(to, w, h)
  const arrow = inside(to, w, h) ? null : Math.atan2(to[1] - b[1], to[0] - b[0])
  // the record is off screen (or behind the eye): the flash comes from the top edge above the node
  const a = from === null ? ([b[0], 8] as [number, number]) : inside(from, w, h) ? from : edgeOf(from, w, h)
  return { a, b, arrow }
}

function drawLesson(
  g: CanvasRenderingContext2D,
  ls: Lesson,
  t: number,
  w: number,
  h: number,
  motion: Motion,
  pink: string,
  ink: string,
): void {
  const age0 = t - ls.t0
  if (age0 < 0 || age0 > LESSON_LIFE) return
  const gone = abortFade(ls.abortAt, t, ABORT_FX)
  if (gone <= 0) return
  const ends = lessonEnds(screenOf(ls.from), screenAt(ls.to), w, h)
  if (ends === null) return
  const [a, b] = ls.reverse ? [ends.b, ends.a] : [ends.a, ends.b]
  const age = age0
  g.save()
  g.globalCompositeOperation = 'lighter'
  g.strokeStyle = pink
  g.fillStyle = pink
  if (ends.arrow !== null) {
    // the node lies outside the view: an arrow at the edge shows where
    const ang = ends.arrow
    const e = ends.b
    g.globalAlpha = 0.9 * gone
    g.beginPath()
    g.moveTo(e[0] + Math.cos(ang) * 7, e[1] + Math.sin(ang) * 7)
    g.lineTo(e[0] + Math.cos(ang + 2.5) * 7, e[1] + Math.sin(ang + 2.5) * 7)
    g.lineTo(e[0] + Math.cos(ang - 2.5) * 7, e[1] + Math.sin(ang - 2.5) * 7)
    g.closePath()
    g.fill()
  }
  // Esc: what is drawn fades in 150 ms (the banner stays): every alpha below is scaled by `gone`
  if (motion === 'full' && age < 0.25) {
    // drawn in 40 ms, a new seed every 50 ms (flicker) until 250 ms; two side branches
    const r = rng(ls.seed + Math.floor(age / 0.05) * 977)
    const path = bolt(a, b, r)
    const shown = Math.max(2, Math.ceil(path.length * clamp(age / 0.04)))
    // soft glow 0–120 ms (α 0.04)
    if (age < 0.12) {
      g.globalAlpha = 0.04 * gone
      g.lineWidth = 18
      g.beginPath()
      trace(g, path.slice(0, shown))
      g.stroke()
    }
    // bloom strong (09 §9.10): a wide halo under a bright core — two wide faint strokes instead of a
    // canvas shadow (its first use cost a 514 ms frame, critic round 2)
    const strength = 0.95 - 0.35 * (age / 0.25)
    for (const [wid, al] of [
      [9, 0.12],
      [5, 0.25],
    ] as const) {
      g.globalAlpha = al * strength * gone
      g.lineWidth = wid
      g.beginPath()
      trace(g, path.slice(0, shown))
      g.stroke()
    }
    g.globalAlpha = strength * gone
    g.lineWidth = 2.5
    g.beginPath()
    trace(g, path.slice(0, shown))
    g.stroke()
    g.globalAlpha = 0.8 * (1 - age / 0.25) * gone
    g.lineWidth = 1
    g.strokeStyle = ink
    g.beginPath()
    trace(g, path.slice(0, shown))
    g.stroke()
    g.strokeStyle = pink
    for (const k of [0.35, 0.62]) {
      const at = path[Math.floor(path.length * k)]
      if (at === undefined || shown < path.length * k) continue
      const end: [number, number] = [
        at[0] + (b[0] - a[0]) * 0.18 + (r() - 0.5) * 40,
        at[1] + (b[1] - a[1]) * 0.12 + (r() - 0.5) * 40,
      ]
      const side = bolt(at, end, r, 4)
      g.globalAlpha = 0.75 * gone
      g.lineWidth = 1.5
      g.beginPath()
      trace(g, side)
      g.stroke()
    }
  } else if (motion === 'calm' && age < 0.6) {
    // Calm: a pink line fading in over 300 ms instead of the flash
    g.globalAlpha = 0.8 * clamp(age / 0.3) * (1 - clamp((age - 0.45) / 0.15)) * gone
    g.lineWidth = 1
    g.beginPath()
    g.moveTo(a[0], a[1])
    g.lineTo(b[0], b[1])
    g.stroke()
  }
  // the node ignites: size 0 → 1.8 → 1 (60–400 ms), brightness 3× → lesson pulse
  const node = clamp((age - 0.06) / 0.34)
  if (node > 0) {
    const pop = motion === 'off' ? 1 : node < 0.5 ? 1.8 * (node / 0.5) : 1.8 - 0.8 * ((node - 0.5) / 0.5)
    const lit = (motion === 'off' ? 1 : 1 - 0.4 * node) * gone
    if (motion !== 'off') {
      // the node's glow: a wider faint disc under it
      g.globalAlpha = 0.25 * lit
      g.beginPath()
      g.arc(b[0], b[1], 11 * pop, 0, Math.PI * 2)
      g.fill()
    }
    g.globalAlpha = lit
    g.beginPath()
    g.arc(b[0], b[1], 5 * pop, 0, Math.PI * 2)
    g.fill()
  }
  // ring 0 → 160 px, 1 px, opacity 0.7 → 0 (60–760 ms)
  const ring = clamp((age - 0.06) / 0.7)
  if (ring > 0 && ring < 1 && motion !== 'off') {
    g.globalAlpha = 0.7 * (1 - ring) * gone
    g.lineWidth = 1
    g.beginPath()
    g.arc(b[0], b[1], 160 * (1 - (1 - ring) * (1 - ring)), 0, Math.PI * 2)
    g.stroke()
  }
  g.restore()
}

/** How long the quote's scramble takes (09 §9.16). */
export const QUOTE_SCRAMBLE = 0.42

/** The quote's opacity at engine time `t` (09 §9.16): it appears with a 420 ms scramble (Full) or a
 *  200 ms fade (Calm), holds ≥ 2 s, fades in 400 ms; Off: it stands still for 2 s and goes. It waits
 *  while a morph runs; Esc fades it in 200 ms. */
export function quoteOpacity(th: Think, t: number, motion: Motion): number {
  if (th.waiting === true || !th.quote) return 0
  const age = t - th.t0
  if (age < 0) return 0
  const hold = 2.0
  const fadeIn = motion === 'full' ? 1 : motion === 'calm' ? clamp(age / 0.2) : 1
  const fadeOut = motion === 'off' ? (age < hold ? 1 : 0) : 1 - clamp((age - 0.42 - hold) / 0.4)
  return Math.min(fadeIn, fadeOut) * abortFade(th.abortAt, t, ABORT_THINK)
}

/** The quote over the canvas (09 §9.16) and the counter under it. */
function Quote(): ReactElement | null {
  const th = useAiFx((st) => st.think)
  const box = useRef<HTMLDivElement>(null)
  const text = useRef<HTMLSpanElement>(null)
  const count = useRef<HTMLSpanElement>(null)
  useEffect(() => {
    if (th === null || !th.quote) return undefined
    // labels step back from the quote and its counter while they show (critic round 1: the counter and
    // the second line stood on "CLAUDE CODE 10,429")
    return addKeepOut(() => {
      const b = box.current
      const c = vizIndex.engine?.canvas
      if (b === null || c === undefined || Number(b.style.opacity || '0') < 0.02) return []
      const cr = c.getBoundingClientRect()
      const out: KeepRect[] = []
      for (const el of [text.current, count.current]) {
        if (el === null) continue
        const r = el.getBoundingClientRect()
        if (r.width > 0)
          out.push({ x: r.left - cr.left - 12, y: r.top - cr.top - 8, w: r.width + 24, h: r.height + 16 })
      }
      return out
    })
  }, [th])
  useEffect(() => {
    const e = vizIndex.engine
    if (e === null || th === null) return undefined
    if (!th.quote) return undefined
    const q = th.query.length > 110 ? `${th.query.slice(0, 109)}…` : th.query
    const update = (): void => {
      const cur = useAiFx.getState().think
      const b = box.current
      if (cur === null || b === null) return
      const motion = useViz.getState().motion
      const age = e.simTime - cur.t0
      b.style.opacity = String(quoteOpacity(cur, e.simTime, motion))
      const tr = motion === 'full' ? 0.02 + 0.1 * (1 - smooth(age / 0.42)) : 0.02
      if (text.current !== null) {
        text.current.style.letterSpacing = `${tr.toFixed(3)}em`
        // the scramble resolves within 420 ms whatever the quote's length (09 §9.16; critic round 2:
        // a long quote was still scrambled after a second)
        text.current.textContent = `“${motion === 'full' ? scrambledIn(q, age, QUOTE_SCRAMBLE) : q}”`
      }
      const n = readsAt(cur, e.simTime)
      if (count.current !== null)
        count.current.textContent = `reading ${n.toLocaleString('en')} ${n === 1 ? 'entry' : 'entries'}`
    }
    update()
    e.frameListeners.add(update)
    return () => {
      e.frameListeners.delete(update)
    }
  }, [th])
  if (th === null || !th.quote) return null
  return (
    <div ref={box} className={s.quote} role="status" aria-live="polite" aria-label={`Recall: ${th.query}`}>
      <span ref={text} className={s.quoteText} dir="auto" />
      <span ref={count} className={s.quoteCount} />
    </div>
  )
}

/** The keep-out of a lesson's node while it ignites and its ring runs (09 §9.10): no label hides it. */
function lessonKeepOut(): KeepRect[] {
  const ls = useAiFx.getState().lesson
  const e = vizIndex.engine
  if (ls === null || e === null) return []
  const p = screenAt(ls.to)
  if (p === null) return []
  return [{ x: p[0] - 70, y: p[1] - 40, w: 140, h: 80 }]
}

/** Draw every kind of stroke and fill the overlay uses once on a small canvas, so the browser has
 *  its 2D drawing programs ready before the first flash (critic round 2: the first frame of the
 *  lesson flash took 514 ms). Runs once, when the page is idle; the canvas is dropped at once. */
let warmed = false
export function prewarm2d(): void {
  if (warmed || typeof document === 'undefined') return
  warmed = true
  const c = document.createElement('canvas')
  c.width = 64
  c.height = 64
  const g = c.getContext('2d')
  if (g === null) return
  g.globalCompositeOperation = 'lighter'
  const grad = g.createLinearGradient(0, 0, 0, 64)
  grad.addColorStop(0, 'rgba(255,255,255,0.1)')
  grad.addColorStop(1, 'rgba(255,255,255,0.2)')
  g.fillStyle = grad
  g.beginPath()
  g.moveTo(32, 0)
  g.lineTo(60, 40)
  g.ellipse(32, 40, 28, 10, 0, 0, Math.PI)
  g.closePath()
  g.fill()
  g.strokeStyle = grad
  for (const wid of [1, 1.5, 2.5, 5, 9, 18]) {
    g.lineWidth = wid
    g.beginPath()
    g.moveTo(2, 2)
    g.lineTo(30, 50)
    g.lineTo(60, 10)
    g.stroke()
  }
  g.fillStyle = 'rgba(255,120,200,0.5)'
  g.beginPath()
  g.arc(32, 32, 9, 0, Math.PI * 2)
  g.fill()
  g.getImageData(0, 0, 1, 1)
}

export function AiLayer(): ReactElement {
  const active = useAiFx((st) => st.active)
  const ref = useRef<HTMLCanvasElement>(null)
  useEffect(() => addKeepOut(lessonKeepOut), [])
  useEffect(() => {
    const t = window.setTimeout(prewarm2d, 1500)
    return () => {
      window.clearTimeout(t)
    }
  }, [])
  // Esc ends the AI's overlays (09 §9.7, §9.8, §9.10 "Abbruch"); a field with focus keeps its own Esc
  useEffect(() => {
    if (!active) return undefined
    const onKey = (ev: KeyboardEvent): void => {
      if (ev.key !== 'Escape') return
      const el = document.activeElement
      if (el instanceof HTMLInputElement || el instanceof HTMLTextAreaElement) return
      abortFx()
    }
    window.addEventListener('keydown', onKey)
    return () => {
      window.removeEventListener('keydown', onKey)
    }
  }, [active])
  useEffect(() => {
    const e = vizIndex.engine
    const c = ref.current
    if (!active || e === null || c === null) return undefined
    const g = c.getContext('2d')
    if (g === null) return undefined
    const pink = cssVar(c, '--lesson')
    const ink = cssVar(c, '--text')
    const draw = (): void => {
      const w = c.clientWidth
      const h = c.clientHeight
      const dpr = window.devicePixelRatio || 1
      if (c.width !== Math.round(w * dpr)) c.width = Math.round(w * dpr)
      if (c.height !== Math.round(h * dpr)) c.height = Math.round(h * dpr)
      g.setTransform(dpr, 0, 0, dpr, 0, 0)
      g.clearRect(0, 0, w, h)
      const st = useAiFx.getState()
      const motion = useViz.getState().motion
      const t = e.simTime
      if (st.think !== null) drawThink(g, st.think, t, w, h, motion, ink)
      if (st.lines.length > 0) drawLines(g, c.getBoundingClientRect(), t, motion)
      if (st.lesson !== null) drawLesson(g, st.lesson, t, w, h, motion, pink, ink)
      settle()
    }
    e.frameListeners.add(draw)
    return () => {
      e.frameListeners.delete(draw)
    }
  }, [active])
  return (
    <>
      {active ? <canvas ref={ref} className={s.fx} aria-hidden="true" /> : null}
      <LitMarks />
      <Quote />
      <Banners />
    </>
  )
}
