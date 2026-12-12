// Draw a projected table scene on a Canvas 2D or write it as SVG (the export is the picture shown).
// Colours come from the theme's tokens, read once per draw from the page (themes and palettes apply).
import type { Paint, Projected } from './scene'

export interface Palette {
  data: string[]
  text: string
  text2: string
  text3: string
  line: string
  lineStrong: string
  /** the speaker colours of D-061 */
  human: string
  machine: string
  bg: string
  fontUi: string
  fontMono: string
}

/** The tokens of the theme in force (08 §2; palettes 08 §2.3). */
export function readPalette(el: Element = document.documentElement): Palette {
  const cs = getComputedStyle(el)
  const v = (n: string, d: string): string => cs.getPropertyValue(n).trim() || d
  const data: string[] = []
  for (let i = 0; i < 12; i++) data.push(v(`--data-${String(i)}`, 'white'))
  return {
    data,
    text: v('--text', 'white'),
    text2: v('--text-2', 'rgba(255,255,255,0.62)'),
    text3: v('--text-3', 'rgba(255,255,255,0.38)'),
    line: v('--line', 'rgba(255,255,255,0.14)'),
    lineStrong: v('--line-strong', 'rgba(255,255,255,0.35)'),
    human: v('--human', 'white'),
    machine: v('--machine', 'violet'),
    bg: v('--bg', 'black'),
    fontUi: v('--font-ui', 'Inter, sans-serif'),
    fontMono: v('--font-mono', 'monospace'),
  }
}

/** `#rgb`, `#rrggbb`, `rgb()` / `rgba()` as [r, g, b, a]. */
export function parseColor(c: string): [number, number, number, number] {
  const s = c.trim()
  if (s === 'black') return [0, 0, 0, 1]
  if (s.startsWith('#')) {
    const h = s.slice(1)
    const full = h.length === 3 ? h.replace(/./g, '$&$&') : h.slice(0, 6)
    const n = Number.parseInt(full, 16)
    if (Number.isNaN(n)) return [255, 255, 255, 1]
    return [(n >> 16) & 255, (n >> 8) & 255, n & 255, 1]
  }
  const m = /rgba?\(([^)]+)\)/.exec(s)
  if (m !== null) {
    const p = (m[1] ?? '').split(',').map((x) => Number.parseFloat(x))
    return [p[0] ?? 255, p[1] ?? 255, p[2] ?? 255, p[3] ?? 1]
  }
  return [255, 255, 255, 1]
}

function paintOf(p: Paint, pal: Palette): string {
  switch (p.k) {
    case 'mix': {
      const [r1, g1, b1, a1] = parseColor(paintOf(p.a, pal))
      const [r2, g2, b2, a2] = parseColor(paintOf(p.b, pal))
      const t = Math.min(1, Math.max(0, p.t))
      const m = (x: number, y: number): string => String(Math.round(x + (y - x) * t))
      return `rgba(${m(r1, r2)},${m(g1, g2)},${m(b1, b2)},${String(a1 + (a2 - a1) * t)})`
    }
    case 'data':
      return pal.data[p.i] ?? pal.text
    case 'text':
      return pal.text
    case 'text2':
      return pal.text2
    case 'text3':
      return pal.text3
    case 'line':
      return pal.line
    case 'lineStrong':
      return pal.lineStrong
    case 'human':
      return pal.human
    case 'machine':
      return pal.machine
  }
}

/** The colour with light and opacity applied, as `rgba()` (or SVG fill + opacity). */
function rgba(p: Paint, pal: Palette, shade: number, alpha: number): [string, number] {
  const [r, g, b, a] = parseColor(paintOf(p, pal))
  const k = Math.min(1, Math.max(0, shade))
  const rgb = `rgb(${String(Math.round(r * k))},${String(Math.round(g * k))},${String(Math.round(b * k))})`
  return [rgb, Math.min(1, Math.max(0, a * alpha))]
}

const FONT = { label: [9.5, 'ui'], mono: [9.5, 'mono'], ui: [10, 'ui'] } as const

/** Draw on a 2D context whose transform maps CSS pixels (the caller sets the device pixel ratio). */
export function drawCanvas(
  ctx: CanvasRenderingContext2D,
  pr: Projected,
  pal: Palette,
  opts: { background: boolean; clear?: boolean },
): void {
  if (opts.clear !== false) ctx.clearRect(0, 0, pr.w, pr.h)
  if (opts.background) {
    ctx.fillStyle = pal.bg
    ctx.fillRect(0, 0, pr.w, pr.h)
  }
  // lines behind the faces (grid, axes), then faces back to front, then lines in front, then labels
  const behind = pr.segs.filter((s) => s.depth <= 0.5)
  const front = pr.segs.filter((s) => s.depth > 0.5)
  const seg = (s: (typeof pr.segs)[number]): void => {
    const [c, a] = rgba(s.paint, pal, 1, s.alpha)
    if (a <= 0) return
    ctx.globalAlpha = a
    ctx.strokeStyle = c
    ctx.lineWidth = s.width
    ctx.beginPath()
    ctx.moveTo(s.a[0], s.a[1])
    ctx.lineTo(s.b[0], s.b[1])
    ctx.stroke()
  }
  behind.forEach(seg)
  for (const f of pr.faces) {
    const [c, a] = rgba(f.paint, pal, f.shade, f.alpha)
    if (a <= 0) continue
    ctx.globalAlpha = a
    ctx.fillStyle = c
    ctx.beginPath()
    const p0 = f.pts[0]
    if (p0 === undefined) continue
    ctx.moveTo(p0[0], p0[1])
    for (let i = 1; i < f.pts.length; i++) {
      const p = f.pts[i]
      if (p !== undefined) ctx.lineTo(p[0], p[1])
    }
    ctx.closePath()
    ctx.fill()
    if (f.stroke !== undefined) {
      // the solid's 1 px edge, in its own colour at full light (08 §3: hairlines, not shading)
      const [sc, sa] = rgba(f.stroke, pal, 1, f.strokeAlpha ?? 1)
      if (sa > 0) {
        ctx.globalAlpha = sa
        ctx.strokeStyle = sc
        ctx.lineWidth = 1
        ctx.stroke()
      }
    }
  }
  front.forEach(seg)
  ctx.textBaseline = 'middle'
  for (const l of pr.labels) {
    const [c, a] = rgba(l.paint, pal, 1, l.alpha)
    if (a <= 0) continue
    const [px, fam] = FONT[l.size]
    ctx.globalAlpha = a
    ctx.fillStyle = c
    ctx.font = `${String(px)}px ${fam === 'mono' ? pal.fontMono : pal.fontUi}`
    ctx.textAlign = l.align === 'middle' ? 'center' : l.align === 'end' ? 'right' : 'left'
    ctx.fillText(l.text, l.x, l.y)
  }
  ctx.globalAlpha = 1
}

const esc = (s: string): string =>
  s.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;').replace(/"/g, '&quot;')
const n2 = (x: number): string => (Math.round(x * 100) / 100).toString()

/**
 * The same picture as SVG: polygons, lines and text only (no scripts, no links: the service refuses
 * anything else). `title` and `caption` (the question and the answer) head the picture.
 */
export function toSvg(
  pr: Projected,
  pal: Palette,
  opts: { background: boolean; title?: string; caption?: string },
): string {
  const head = (opts.title !== undefined ? 22 : 0) + (opts.caption !== undefined ? 18 : 0)
  const H = pr.h + head + (head > 0 ? 8 : 0)
  const out: string[] = []
  out.push(
    `<svg xmlns="http://www.w3.org/2000/svg" width="${n2(pr.w)}" height="${n2(H)}" viewBox="0 0 ${n2(pr.w)} ${n2(H)}">`,
  )
  if (opts.background) out.push(`<rect width="100%" height="100%" fill="${esc(pal.bg)}"/>`)
  let y = 0
  if (opts.title !== undefined) {
    y += 22
    out.push(
      `<text x="16" y="${String(y - 6)}" font-family="${esc(pal.fontUi)}" font-size="12" fill="${esc(pal.text2)}">${esc(opts.title)}</text>`,
    )
  }
  if (opts.caption !== undefined) {
    y += 18
    out.push(
      `<text x="16" y="${String(y - 4)}" font-family="${esc(pal.fontUi)}" font-size="13" fill="${esc(pal.text)}">${esc(opts.caption)}</text>`,
    )
  }
  out.push(`<g transform="translate(0 ${String(head > 0 ? head + 8 : 0)})">`)
  const line = (s: (typeof pr.segs)[number]): void => {
    const [c, a] = rgba(s.paint, pal, 1, s.alpha)
    if (a <= 0) return
    out.push(
      `<line x1="${n2(s.a[0])}" y1="${n2(s.a[1])}" x2="${n2(s.b[0])}" y2="${n2(s.b[1])}" stroke="${c}" stroke-opacity="${n2(a)}" stroke-width="${n2(s.width)}"/>`,
    )
  }
  pr.segs.filter((s) => s.depth <= 0.5).forEach(line)
  for (const f of pr.faces) {
    const [c, a] = rgba(f.paint, pal, f.shade, f.alpha)
    if (a <= 0) continue
    const pts = f.pts.map((p) => `${n2(p[0])},${n2(p[1])}`).join(' ')
    const [sc, sa] = f.stroke !== undefined ? rgba(f.stroke, pal, 1, f.strokeAlpha ?? 1) : ['', 0]
    const edge = sa > 0 ? ` stroke="${sc}" stroke-opacity="${n2(sa)}" stroke-width="1"` : ''
    out.push(`<polygon points="${pts}" fill="${c}" fill-opacity="${n2(a)}"${edge}/>`)
  }
  pr.segs.filter((s) => s.depth > 0.5).forEach(line)
  for (const l of pr.labels) {
    const [c, a] = rgba(l.paint, pal, 1, l.alpha)
    if (a <= 0) continue
    const [px, fam] = FONT[l.size]
    const anchor = l.align === 'middle' ? 'middle' : l.align
    out.push(
      `<text x="${n2(l.x)}" y="${n2(l.y)}" dominant-baseline="middle" text-anchor="${anchor}" font-family="${esc(fam === 'mono' ? pal.fontMono : pal.fontUi)}" font-size="${String(px)}" fill="${c}" fill-opacity="${n2(a)}">${esc(l.text)}</text>`,
    )
  }
  out.push('</g></svg>')
  return out.join('\n')
}
