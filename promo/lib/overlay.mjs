// The kinetic type layer of a promo (spec 18 §4): big, bold, white words over the app, rendered by
// Chrome into transparent PNGs at the output size, one per distinct state, then laid out as a frame
// sequence (symlinks) that ffmpeg puts over the recorded app frames.
//
// A card comes in hard (no fade) with a scale punch 103 % → 100 % in 120 ms (critically damped) and
// goes out hard. Glitch frames (≤ 4) add scanlines and torn bars. Nothing here draws app content.
import { createHash } from 'node:crypto'
import { mkdirSync, symlinkSync, writeFileSync, existsSync } from 'node:fs'
import { join, resolve } from 'node:path'
import { pathToFileURL } from 'node:url'
import { launch } from './cdp.mjs'
import { rng } from './music.mjs'

const FONTS = resolve(import.meta.dirname, '../../app/node_modules/@fontsource/inter/files')

/** Platform safe zones (spec 18 §2.5, §4): fractions of the height kept free of text. */
export const PROFILES = {
  '9x16': { tiktok: { top: 0.14, bottom: 0.2, side: 0.06 }, reels: { top: 0.14, bottom: 0.2, side: 0.06 } },
  '16x9': { youtube: { top: 0.08, bottom: 0.14, side: 0.05 } },
  '1x1': { feed: { top: 0.1, bottom: 0.14, side: 0.06 } },
  // the landscape cut of the window + quote template (ref6, ref8: 1664 × 1080)
  wide: { landscape: { top: 0.08, bottom: 0.14, side: 0.05 } },
}
export const SIZES = { '9x16': [1080, 1920], '16x9': [1920, 1080], '1x1': [1080, 1080] }

/** Font size of a card as a fraction of the frame height (spec 18 §4: 7–11 %). */
export const TYPE = { '9x16': 0.072, '16x9': 0.092, '1x1': 0.085 }

/** The scale of a card `k` frames after it came in (60 fps): 1.03 → 1.00 in 120 ms, no overshoot. */
export function punch(k, fps = 60) {
  const t = k / fps
  const w = 50 // 1/s: (1 + w t) e^(-w t) is below 2 % of the start at 120 ms
  const s = 1 + 0.03 * (1 + w * t) * Math.exp(-w * t)
  return t >= 0.12 ? 1 : +s.toFixed(5)
}

function page(W, H) {
  const ff = (w) => pathToFileURL(join(FONTS, `inter-latin-${w}-normal.woff2`)).href
  return `<!doctype html><html><head><meta charset="utf-8"><style>
@font-face{font-family:I;font-weight:400;src:url(${ff(400)})}
@font-face{font-family:I;font-weight:600;src:url(${ff(600)})}
@font-face{font-family:I;font-weight:700;src:url(${ff(700)})}
@font-face{font-family:I;font-weight:800;src:url(${ff(800)})}
@font-face{font-family:I;font-weight:900;src:url(${ff(900)})}
html,body{margin:0;width:${W}px;height:${H}px;background:transparent;overflow:hidden}
#dim{position:absolute;inset:0}
#box{position:absolute;left:0;right:0;display:flex;flex-direction:column;align-items:center;transform-origin:50% 50%}
.t{font-family:I;color:#fff;text-align:center;letter-spacing:-0.035em;line-height:1.02;text-wrap:balance;
  text-shadow:0 0 ${Math.round(H * 0.03)}px rgba(0,0,0,.55),0 ${Math.round(H * 0.002)}px ${Math.round(H * 0.006)}px rgba(0,0,0,.5)}
.t span{display:inline}
.word{font-weight:800}
.quote{font-weight:700;font-style:normal}
.accent{font-weight:900;color:#FF3B6B}
.line{font-weight:600}
.mark{font-weight:400;letter-spacing:-0.02em}
.mark b{font-weight:700}
#scan{position:absolute;inset:0}
</style></head><body><div id="dim"></div><div id="box"></div><div id="scan"></div>
<script>
window.show = async (st) => {
  await document.fonts.ready
  const box = document.getElementById('box'), dim = document.getElementById('dim'), scan = document.getElementById('scan')
  box.innerHTML = ''; dim.style.background = 'none'; scan.innerHTML = ''
  if (st.dim > 0) dim.style.background = 'radial-gradient(ellipse at 50% 47%, rgba(0,0,0,' + (st.dim * 0.75) + ') 0%, rgba(0,0,0,' + st.dim + ') 70%)'
  for (const l of st.lines ?? []) {
    const d = document.createElement('div'); d.className = 't ' + l.cls
    d.style.fontSize = l.px + 'px'; if (l.color) d.style.color = l.color; d.style.maxWidth = l.maxW + 'px'; d.style.marginTop = (l.gap ?? 0) + 'px'
    const sp = document.createElement('span'); if (l.html) sp.innerHTML = l.html; else sp.textContent = l.text
    d.appendChild(sp); box.appendChild(d)
  }
  box.style.top = '0px'
  const h = box.getBoundingClientRect().height
  box.style.top = (st.cy * ${H} - h / 2) + 'px'
  box.style.transform = 'scale(' + (st.scale ?? 1) + ')'
  for (const g of st.glitch ?? []) {
    const e = document.createElement('div'); e.style.position = 'absolute'; e.style.left = g.x + 'px'; e.style.top = g.y + 'px'
    e.style.width = g.w + 'px'; e.style.height = g.h + 'px'; e.style.background = g.c; scan.appendChild(e)
  }
  if ((st.glitch ?? []).length > 0) scan.style.background = 'repeating-linear-gradient(0deg, rgba(0,0,0,.28) 0px, rgba(0,0,0,.28) 2px, transparent 2px, transparent 5px)'
  else scan.style.background = 'none'
  // the tight box of the text, unscaled (the safe-zone check uses the held state)
  const spans = [...box.querySelectorAll('span')].map((s) => s.getBoundingClientRect())
  if (spans.length === 0) return null
  return { x0: Math.min(...spans.map((r) => r.left)), y0: Math.min(...spans.map((r) => r.top)), x1: Math.max(...spans.map((r) => r.right)), y1: Math.max(...spans.map((r) => r.bottom)) }
}
</script></body></html>`
}

/** The lines of a card for a format: text, style, size. */
function linesOf(card, format) {
  const [W, H] = SIZES[format]
  const px = Math.round(H * TYPE[format] * (card.size ?? 1))
  const maxW = Math.round(W * (format === '9x16' ? 0.84 : 0.7))
  const style = card.style ?? 'word'
  if (style === 'end') {
    return [
      { cls: 'mark', html: '<b>cor</b>tex', px: Math.round(px * 1.25), maxW },
      ...(card.line ? [{ cls: 'line', text: card.line, px: Math.round(px * 0.42), maxW, gap: Math.round(px * 0.35) }] : []),
    ]
  }
  const text = style === 'quote' ? `“${card.text}”` : card.text
  return [{ cls: style === 'line' ? 'line' : style, text, px, maxW, ...(card.color ? { color: card.color } : {}) }]
}

/** Glitch bars of one glitch frame, from a seed (deterministic). */
function glitchBars(seed, W, H) {
  const r = rng(seed)
  const bars = []
  for (let i = 0; i < 7; i++) {
    const y = Math.round(r() * H)
    const h = Math.round(2 + r() * H * 0.012)
    const x = Math.round(r() * W * 0.4)
    const w = Math.round(W * (0.3 + r() * 0.7))
    const c = r() < 0.5 ? `rgba(255,59,107,${(0.25 + r() * 0.35).toFixed(2)})` : `rgba(255,255,255,${(0.12 + r() * 0.3).toFixed(2)})`
    bars.push({ x, y, w, h, c })
  }
  return bars
}

/**
 * Render the overlay sequence of a timeline for one format into `dir` (o-00000.png …, symlinks to the
 * distinct states). `cards`: [{ from, to, text, style, dim, size, line }] in frames (to exclusive);
 * `glitches`: [{ from, frames, seed }]. Returns the measured text boxes per card (held state).
 */
export async function renderOverlay({ format, frames, cards, glitches, dir, cy = 0.47 }) {
  const [W, H] = SIZES[format]
  mkdirSync(join(dir, 'states'), { recursive: true })
  const b = await launch({ width: W, height: H })
  try {
    await b.send('Emulation.setDeviceMetricsOverride', { width: W, height: H, deviceScaleFactor: 1, mobile: false })
    await b.send('Emulation.setDefaultBackgroundColorOverride', { color: { r: 0, g: 0, b: 0, a: 0 } })
    const html = join(dir, 'overlay.html')
    writeFileSync(html, page(W, H))
    await b.send('Page.navigate', { url: pathToFileURL(html).href })
    await b.waitFor('typeof window.show === "function"')
    // every weight loaded before the first state is measured (a card measured in the fallback font
    // stood lower for its first frames)
    await b.js("Promise.all(['400', '600', '700', '800', '900'].map((w) => document.fonts.load(w + ' 100px I'))).then(() => true)")
    const files = new Map()
    const boxes = cards.map(() => null)
    const stateFile = async (st) => {
      const key = createHash('sha1').update(JSON.stringify(st)).digest('hex').slice(0, 16)
      if (files.has(key)) return files.get(key)
      const box = await b.js(`window.show(${JSON.stringify(st)})`)
      const f = join(dir, 'states', `${key}.png`)
      writeFileSync(f, await b.screenshot('png'))
      files.set(key, { file: f, box })
      return files.get(key)
    }
    for (let f = 0; f < frames; f++) {
      const ci = cards.findIndex((c) => f >= c.from && f < c.to)
      const g = glitches.find((x) => f >= x.from && f < x.from + x.frames)
      const st = { cy, dim: 0, lines: [], scale: 1, glitch: [] }
      if (ci >= 0) {
        const c = cards[ci]
        st.lines = linesOf(c, format)
        st.dim = c.dim ?? 0.35
        st.scale = punch(f - c.from)
        st.cy = c.cy ?? cy
      }
      if (g) st.glitch = glitchBars(g.seed + (f - g.from) * 7919, W, H)
      const s = await stateFile(st)
      if (ci >= 0 && st.scale === 1 && boxes[ci] === null) boxes[ci] = s.box
      const link = join(dir, `o-${String(f).padStart(5, '0')}.png`)
      if (!existsSync(link)) symlinkSync(s.file, link)
    }
    return { boxes, states: files.size }
  } finally {
    b.close()
  }
}
