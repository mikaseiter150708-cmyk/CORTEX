#!/usr/bin/env node
// Glyph atlas of the start film (spec 21 §6): JetBrains Mono as a signed distance field, one RGB PNG of
// 512 × 512 → one RGBA8 texture (1 MB on the GPU), three glyphs per cell (one in each colour channel).
//
//   node scripts/build_glyphs.mjs   →   app/src/boot/glyphs.png, app/src/boot/glyphs.json
//
// Why a single-channel SDF and how it is made: msdf-atlas-gen is not installed and nothing may be
// downloaded, so the glyphs are rasterised by the bundled font itself (the @fontsource woff2 files of
// the app, loaded into headless Chrome as FontFace objects — the same rasteriser the page's text uses),
// at 4× the atlas size, thresholded and turned into an exact Euclidean distance field (Felzenszwalb &
// Huttenlocher, separable, in node), then sampled down to the cell. One channel per glyph keeps three
// glyphs per cell; a mono font has no hairline serifs, so the single channel holds its corners well:
// at the film's 7–11 px the field is read from mip levels (smooth minification), at the welcome's 88 px
// it is magnified 2.2× from a 40 px em with a ±6 px field — corners round by well under a pixel.
// Channels instead of alpha: a PNG with alpha is premultiplied by the browser on decode, RGB is not.
//
// Set: printable ASCII, λ, ▌ (the block cursor; drawn as the exact left half block, so it does not
// depend on the font having it), and the Latin-1 and Latin Extended-A letters for display names.
import { spawn } from 'node:child_process'
import { existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { dirname, join, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'
import { deflateSync, crc32 } from 'node:zlib'

const root = resolve(dirname(fileURLToPath(import.meta.url)), '..')
const fonts = join(root, 'app/node_modules/@fontsource/jetbrains-mono/files')

export const ATLAS = 512
export const F = 40 // em size in atlas pixels
export const SPREAD = 6 // distance range ± in atlas pixels
export const CELL_W = 36
export const CELL_H = 64
export const BASELINE = SPREAD + F // from the cell's top
const COLS = Math.floor(ATLAS / CELL_W) // 14
const ROWS = Math.floor(ATLAS / CELL_H) // 8
const SS = 4 // supersampling for the distance transform

const chars = []
for (let c = 0x21; c <= 0x7e; c++) chars.push(c)
chars.push(0x3bb, 0x258c)
for (let c = 0xc0; c <= 0xff; c++) if (c !== 0xd7 && c !== 0xf7) chars.push(c)
for (let c = 0x100; c <= 0x17f; c++) chars.push(c)
if (chars.length > COLS * ROWS * 3) throw new Error('too many glyphs for the atlas')

// ---------- rasterise in headless Chrome ----------
const sleep = (ms) => new Promise((r) => setTimeout(r, ms))
const profile = mkdtempSync(join(tmpdir(), 'cxglyph-'))
const chrome = spawn(
  '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome',
  ['--headless=new', '--remote-debugging-port=0', `--user-data-dir=${profile}`, 'about:blank'],
  { stdio: 'ignore' },
)
const done = (code) => {
  try {
    chrome.kill('SIGKILL')
  } catch {}
  rmSync(profile, { recursive: true, force: true })
  if (code !== 0) process.exit(code)
}
let port = 0
for (let i = 0; i < 100 && !port; i++) {
  const f = join(profile, 'DevToolsActivePort')
  if (existsSync(f)) port = Number(readFileSync(f, 'utf8').split('\n')[0])
  else await sleep(100)
}
const page = (await (await fetch(`http://127.0.0.1:${port}/json/list`)).json()).find((t) => t.type === 'page')
const ws = new WebSocket(page.webSocketDebuggerUrl)
await new Promise((r) => ws.addEventListener('open', r, { once: true }))
let id = 1
const pend = new Map()
ws.addEventListener('message', (e) => {
  const m = JSON.parse(e.data)
  if (m.id && pend.has(m.id)) {
    pend.get(m.id)(m)
    pend.delete(m.id)
  }
})
const send = (method, params = {}) =>
  new Promise((r) => {
    const i = id++
    pend.set(i, r)
    ws.send(JSON.stringify({ id: i, method, params }))
  })
const js = async (expr) => {
  const r = await send('Runtime.evaluate', { expression: expr, awaitPromise: true, returnByValue: true })
  if (r.result?.exceptionDetails) throw new Error(JSON.stringify(r.result.exceptionDetails))
  return r.result?.result?.value
}

const subsets = ['latin', 'latin-ext', 'greek'].map((s) => ({
  s,
  b64: readFileSync(join(fonts, `jetbrains-mono-${s}-400-normal.woff2`)).toString('base64'),
}))
await js(`(async () => {
  for (const { b64 } of ${JSON.stringify(subsets)}) {
    const bin = Uint8Array.from(atob(b64), (c) => c.charCodeAt(0))
    const f = new FontFace('JBM', bin.buffer)
    await f.load()
    document.fonts.add(f)
  }
  return true
})()`)

const W = CELL_W * SS
const H = CELL_H * SS
const masks = []
for (let k = 0; k < chars.length; k += 32) {
  const batch = chars.slice(k, k + 32)
  const b64 = await js(`(() => {
    const W = ${W}, H = ${H}
    const c = document.createElement('canvas'); c.width = W; c.height = H
    const g = c.getContext('2d', { willReadFrequently: true })
    const out = []
    for (const code of ${JSON.stringify(batch)}) {
      g.clearRect(0, 0, W, H)
      g.fillStyle = '#fff'
      if (code === 0x258c) {
        // ▌ left half block: half the advance, the full line height
        g.fillRect(${SPREAD * SS}, ${(BASELINE - 0.98 * F) * SS}, ${0.3 * F * SS}, ${1.24 * F * SS})
      } else {
        g.font = '${F * SS}px JBM'
        g.textBaseline = 'alphabetic'
        const adv = g.measureText(String.fromCodePoint(code)).width
        g.fillText(String.fromCodePoint(code), ${(CELL_W * SS) / 2} - adv / 2, ${BASELINE * SS})
      }
      const a = g.getImageData(0, 0, W, H).data
      const m = new Uint8Array(W * H)
      for (let i = 0; i < W * H; i++) m[i] = a[i * 4 + 3] >= 128 ? 1 : 0
      out.push(m)
    }
    let s = ''
    for (const m of out) for (let i = 0; i < m.length; i += 8192) s += String.fromCharCode(...m.subarray(i, i + 8192))
    return btoa(s)
  })()`)
  const bytes = Buffer.from(b64, 'base64')
  for (let j = 0; j < batch.length; j++) masks.push(bytes.subarray(j * W * H, (j + 1) * W * H))
}
const advance = await js(`(() => { const g = document.createElement('canvas').getContext('2d'); g.font = '${F}px JBM'; return g.measureText('M').width / ${F} })()`)
done(0)

// ---------- exact Euclidean distance transform ----------
const INF = 1e20
function edt1d(f, n, d, v, z) {
  let k = 0
  v[0] = 0
  z[0] = -INF
  z[1] = INF
  for (let q = 1; q < n; q++) {
    let s = (f[q] + q * q - (f[v[k]] + v[k] * v[k])) / (2 * q - 2 * v[k])
    while (s <= z[k]) {
      k--
      s = (f[q] + q * q - (f[v[k]] + v[k] * v[k])) / (2 * q - 2 * v[k])
    }
    k++
    v[k] = q
    z[k] = s
    z[k + 1] = INF
  }
  k = 0
  for (let q = 0; q < n; q++) {
    while (z[k + 1] < q) k++
    d[q] = (q - v[k]) * (q - v[k]) + f[v[k]]
  }
}
/** Squared distance of every pixel to the nearest pixel where `on(i)` holds. */
function edt(w, h, on) {
  const g = new Float64Array(w * h)
  for (let i = 0; i < w * h; i++) g[i] = on(i) ? 0 : INF
  const n = Math.max(w, h)
  const f = new Float64Array(n)
  const d = new Float64Array(n)
  const v = new Int32Array(n)
  const z = new Float64Array(n + 1)
  for (let x = 0; x < w; x++) {
    for (let y = 0; y < h; y++) f[y] = g[y * w + x]
    edt1d(f, h, d, v, z)
    for (let y = 0; y < h; y++) g[y * w + x] = d[y]
  }
  for (let y = 0; y < h; y++) {
    for (let x = 0; x < w; x++) f[x] = g[y * w + x]
    edt1d(f, w, d, v, z)
    for (let x = 0; x < w; x++) g[y * w + x] = d[x]
  }
  return g
}

const atlas = Buffer.alloc(ATLAS * ATLAS * 3)
chars.forEach((code, gi) => {
  const m = masks[gi]
  const out = edt(W, H, (i) => m[i] === 0) // inside pixels: distance to the outside
  const inn = edt(W, H, (i) => m[i] === 1) // outside pixels: distance to the inside
  const cell = gi % (COLS * ROWS)
  const ch = Math.floor(gi / (COLS * ROWS))
  const cx0 = (cell % COLS) * CELL_W
  const cy0 = Math.floor(cell / COLS) * CELL_H
  for (let y = 0; y < CELL_H; y++)
    for (let x = 0; x < CELL_W; x++) {
      // the cell pixel's centre in the supersampled grid
      const sx = Math.min(W - 1, x * SS + SS / 2)
      const sy = Math.min(H - 1, y * SS + SS / 2)
      const i = sy * W + sx
      const sd = m[i] === 1 ? Math.sqrt(out[i]) - 0.5 : -(Math.sqrt(inn[i]) - 0.5)
      const vv = Math.max(0, Math.min(1, 0.5 + sd / SS / (2 * SPREAD)))
      atlas[((cy0 + y) * ATLAS + cx0 + x) * 3 + ch] = Math.round(vv * 255)
    }
})

// ---------- PNG (RGB, 8 bit, no colour chunks: decoded without any conversion) ----------
function chunk(type, data) {
  const len = Buffer.alloc(4)
  len.writeUInt32BE(data.length)
  const td = Buffer.concat([Buffer.from(type, 'ascii'), data])
  const crc = Buffer.alloc(4)
  crc.writeUInt32BE(crc32(td) >>> 0)
  return Buffer.concat([len, td, crc])
}
const ihdr = Buffer.alloc(13)
ihdr.writeUInt32BE(ATLAS, 0)
ihdr.writeUInt32BE(ATLAS, 4)
ihdr[8] = 8
ihdr[9] = 2 // RGB
const raw = Buffer.alloc(ATLAS * (ATLAS * 3 + 1))
for (let y = 0; y < ATLAS; y++) atlas.copy(raw, y * (ATLAS * 3 + 1) + 1, y * ATLAS * 3, (y + 1) * ATLAS * 3)
const png = Buffer.concat([
  Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]),
  chunk('IHDR', ihdr),
  chunk('IDAT', deflateSync(raw, { level: 9 })),
  chunk('IEND', Buffer.alloc(0)),
])
writeFileSync(join(root, 'app/src/boot/glyphs.png'), png)
writeFileSync(
  join(root, 'app/src/boot/glyphs.json'),
  `${JSON.stringify({ atlas: ATLAS, em: F, spread: SPREAD, cellW: CELL_W, cellH: CELL_H, baseline: BASELINE, cols: COLS, cells: COLS * ROWS, advance: Math.round(advance * 1000) / 1000, chars: chars.map((c) => String.fromCodePoint(c)).join('') })}\n`,
)
console.log(JSON.stringify({ glyphs: chars.length, png: png.length, advance }))
