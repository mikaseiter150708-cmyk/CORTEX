// The demo film's frame (09 §11.2, §11.3) for `scripts/demo.mjs film --aspect 9:16|16:9`: a page of
// the output's size (CSS pixels at device scale 2) that holds the real app in an iframe of 1440 × 900
// and lays the cues of demo/film.yaml over it — the window on black, or a punch-in on the canvas, and
// the big white words. The page passes the film hooks through to the app (`__cortexStep`,
// `__cortexReady`, `__cortexDemo`, `__cortexSettle`), so demo.mjs steps it frame by frame as it steps
// the app. Same origin as the app (it is written into a page of the Vite server), so it reaches the
// iframe's window.
import { readFileSync } from 'node:fs'

/** The cues of demo/film.yaml (a small subset of YAML: `bpm:` and one `- at: … key: value …` per line). */
export function readCues(file) {
  const text = readFileSync(file, 'utf8')
  const bpm = Number((/^bpm:\s*([\d.]+)/m.exec(text) ?? [])[1] ?? '0')
  const eighth = bpm > 0 ? 60 / bpm / 2 : 0
  const cues = []
  for (const line of text.split('\n')) {
    if (!line.startsWith('- ')) continue
    const cue = {}
    for (const m of line.slice(2).matchAll(/(\w+):\s*("([^"]*)"|\S+)/g)) cue[m[1]] = m[3] ?? m[2]
    const at = Number(cue.at)
    cues.push({
      at: eighth > 0 ? Math.round(at / eighth) * eighth : at,
      text: cue.text ?? '',
      for: Number(cue.for ?? '0'),
      frame: ['punch', 'answer', 'end'].includes(cue.frame) ? cue.frame : 'window',
      wordmark: cue.wordmark === 'true',
    })
  }
  return cues.sort((a, b) => a.at - b.at)
}

/** Output size in CSS pixels (device scale 2 makes 1080 × 1920 and 1920 × 1080). */
export const SIZES = { '9:16': [540, 960], '16:9': [960, 540] }

/** The app's own window size inside the frame: 16:9 the usual window; 9:16 a tall window at the app's
 *  narrowest width, so the canvas itself is portrait and frames the brain for a phone (critic 7A
 *  finding 5: "the wide window shrunk into a tall box"). */
export const APP_SIZES = { '9:16': [900, 1600], '16:9': [1440, 900] }

export function composerHtml({ aspect, appUrl, cues, font }) {
  const [W, H] = SIZES[aspect]
  const [AW, AH] = APP_SIZES[aspect]
  const portrait = aspect === '9:16'
  // the punch-in: at most 1.07 × the 2x source (09 §11.2)
  const punch = portrait ? 1.0 : Math.max(W, H) / 900
  // 09 §11.3: Inter 700, 120 px at 9:16, 96 px at 16:9 (output pixels = 2 × CSS pixels)
  const size = portrait ? 60 : 48
  // words stay inside the safe zone of short-video apps: the middle band, away from the right rail
  const maxWidth = portrait ? 380 : 760
  return `<!doctype html><html><head><meta charset="utf-8"><style>
@font-face { font-family: 'FilmInter'; font-weight: 700; src: url('${font}') format('woff2'); }
html, body { margin: 0; width: ${W}px; height: ${H}px; overflow: hidden; background: #000; }
#app { position: absolute; left: 0; top: 0; width: ${AW}px; height: ${AH}px; border: 0; transform-origin: 0 0; }
#words { position: absolute; left: 50%; top: 50%; width: ${maxWidth}px; margin-left: -${maxWidth / 2}px;
  font: 700 ${size}px/1.04 'FilmInter', sans-serif; letter-spacing: -0.02em; color: #fff; text-align: center;
  text-shadow: 0 0 18px rgba(0,0,0,0.55), 0 2px 4px rgba(0,0,0,0.5); transform-origin: 50% 50%; display: none; }
#end { position: absolute; inset: 0; display: none; flex-direction: column; align-items: center; justify-content: center;
  gap: ${portrait ? 22 : 16}px; color: #fff; font-family: 'FilmInter', sans-serif; text-align: center; background: #000; }
#end .mark { font: 700 ${portrait ? 84 : 72}px/1 'FilmInter', sans-serif; letter-spacing: -0.035em; }
#end .line { font: 700 ${portrait ? 30 : 26}px/1.2 'FilmInter', sans-serif; letter-spacing: -0.01em; max-width: ${portrait ? 420 : 720}px; }
#end .act { margin-top: ${portrait ? 26 : 18}px; font: 700 ${portrait ? 19 : 17}px/1.3 'FilmInter', sans-serif; color: #000; background: #fff;
  padding: ${portrait ? '12px 22px' : '10px 20px'}; letter-spacing: 0; }
#end .small { font: 700 ${portrait ? 14 : 13}px/1.3 'FilmInter', sans-serif; color: rgba(255,255,255,0.62); letter-spacing: 0.02em; }
</style></head><body>
<iframe id="app" src="${appUrl}"></iframe><div id="words"></div>
<div id="end"><div class="mark">cortex</div><div class="line">The memory your AI keeps. Sealed on your Mac.</div>
<div class="act">Try the test build for your Mac</div><div class="small">Apple silicon · macOS 13 or later</div></div>
<script>
const CUES = ${JSON.stringify(cues)}
const W = ${W}, H = ${H}, AW = ${AW}, AH = ${AH}, PUNCH = ${punch}, PORTRAIT = ${portrait}
const app = document.getElementById('app')
const words = document.getElementById('words')
const end = document.getElementById('end')
const inner = () => app.contentWindow
let t = -1
// the canvas, the sidebar and Your AI in the app window
function rects() {
  const d = inner()?.document
  const cs = [...(d?.querySelectorAll('canvas') ?? [])]
  const big = cs.map((c) => c.getBoundingClientRect()).sort((a, b) => b.width * b.height - a.width * a.height)[0]
  const nav = d?.querySelector('nav, [aria-label="Sidebar"], aside:not([aria-label="Your AI"])')?.getBoundingClientRect()
  const ai = d?.querySelector('aside[aria-label="Your AI"]')?.getBoundingClientRect()
  return {
    canvas: big && big.width > 0 ? big : { left: 0, top: 0, width: AW, height: AH },
    left: nav && nav.left < 10 && nav.width < AW / 3 ? nav.right : 200,
    ai: ai && ai.width > 0 ? ai : null,
  }
}
function place(left, top, s) {
  app.style.clipPath = 'none'
  app.style.transform = 'translate(' + left + 'px,' + top + 'px) scale(' + s + ')'
}
/** Show the app region from x0 to x1 (app pixels), never cutting the app's height: what is cut off at
 *  the top or bottom would cut the labels (critic 7A finding 5); the app's black sides stand beside it. */
function region(x0, x1, cy) {
  const s = Math.min(W / (x1 - x0), H / AH)
  const h = H / s
  const y0 = Math.min(Math.max(0, cy - h / 2), Math.max(0, AH - h))
  place(-x0 * s + (W - (x1 - x0) * s) / 2, -y0 * s + Math.max(0, (H - AH * s) / 2), s)
  // nothing left of x0 shows (the sidebar's navigation is not part of the frame)
  app.style.clipPath = 'inset(0 0 0 ' + x0 + 'px)'
}
let labels = null
function setLabels(want) {
  const viz = inner()?.__cortexViz
  if (!viz) return
  const now = viz.getState().view.labels
  if (want === 'none' && now !== 'none') {
    labels = now
    viz.getState().setView({ labels: 'none' })
  } else if (want === 'back' && labels !== null) {
    viz.getState().setView({ labels })
    labels = null
  }
}
function cueAt(time) {
  let c = CUES[0]
  for (const x of CUES) if (x.at <= time + 1e-6) c = x
  return c
}
function layout() {
  const time = Math.max(0, t)
  const c = cueAt(time)
  const r = rects()
  // the anatomy's brain stands in the upper part of the canvas: a close look aims there
  const form = inner()?.__cortexViz?.getState().form
  const cy = r.canvas.top + r.canvas.height * (form === 'anatomy' && c.frame === 'punch' ? 0.38 : 0.5)
  end.style.display = c.frame === 'end' ? 'flex' : 'none'
  app.style.visibility = c.frame === 'end' ? 'hidden' : 'visible'
  if (c.frame === 'end') end.style.opacity = String(Math.min(1, (time - c.at) / 0.4))
  setLabels(c.frame === 'punch' ? 'none' : 'back')
  if (c.frame === 'punch') {
    // a closer look at the canvas's middle; the labels are hidden so none is cut at the frame's edge
    const cx = r.canvas.left + r.canvas.width / 2
    const left = Math.min(0, Math.max(W - AW * PUNCH, W / 2 - cx * PUNCH))
    const top = Math.min(0, Math.max(H - AH * PUNCH, H / 2 - cy * PUNCH))
    place(left, top, PUNCH)
  } else if (c.frame === 'answer' && r.ai !== null) {
    // Your AI with the answer and its sources, large enough to read; on 16:9 the canvas beside it
    const x1 = Math.min(AW, r.ai.right)
    const x0 = PORTRAIT ? Math.max(0, x1 - Math.max(r.ai.width, W / 1.07)) : Math.max(r.left, x1 - r.ai.width * 2.6)
    const s = Math.min(W / (x1 - x0), 1.07)
    place(-x0 * s + (W - (x1 - x0) * s) / 2, -Math.max(0, r.ai.top - 8) * s, s)
  } else {
    // the app's canvas and panels; the sidebar (navigation) is left out of the frame
    region(Math.max(r.left, r.canvas.left), AW, cy)
  }
  const shown = c.text !== '' && time < c.at + c.for
  words.style.display = shown ? 'block' : 'none'
  if (shown) {
    words.textContent = c.text
    // hard in, a scale punch 103 % → 100 % in 120 ms, critically damped
    const u = Math.min(1, (time - c.at) / 0.12)
    const s = 1 + 0.03 * (1 + 6 * u) * Math.exp(-6 * u) * (1 - u)
    words.style.transform = 'translateY(-50%) scale(' + s.toFixed(4) + ')'
  }
}
// the app's step may wait (its start film holds frames until the record has arrived): so does this one
// a new form is laid out by the app's worker in real time: the frames wait for it, so the morph starts
// on its cue however long the record takes to lay out (frame-exact; at most 30 s real time)
let asked = 'anatomy'
window.__filmWaits = 0
window.__cortexStep = async (dt) => {
  const viz = inner()?.__cortexViz
  const form = viz?.getState().form
  if (viz && form !== undefined && form !== asked) {
    for (let i = 0; i < 600; i++) {
      const st = viz.getState()
      if (st.morphing || st.sentenceForm === st.form) break
      await new Promise((r) => setTimeout(r, 50))
      window.__filmWaits++
    }
    asked = form
  }
  await inner()?.__cortexStep?.(dt)
  if (inner()?.__cortexDemo !== undefined) t = t < 0 ? 0 : t + dt
  layout()
}
for (const k of ['__cortexReady', '__cortexDemo', '__cortexSettle', '__cortexFilm', '__cortexViz'])
  Object.defineProperty(window, k, { get: () => inner()?.[k] })
window.__filmTime = () => t
window.__appText = () => inner()?.document.body?.innerText ?? ''
layout()
</script></body></html>`
}
