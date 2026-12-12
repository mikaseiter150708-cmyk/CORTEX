#!/usr/bin/env node
// Stills of the phase-5 canvas views (round 2, agent S): the 17 ANSWERS and the five Range views, each
// front and turned (spec 16: columns cuboids, lines bands, circles rings, calendar blocks); the hover
// path under a real mouse; the searchlight on a search; Range's bubbles; one view per theme and per
// palette. Headless Chrome on the real GPU, film mode (the engine clock is stepped, frame-exact), against
// a Vite dev server whose /api reaches a debug service on an invented record (scripts/p5_record.sh).
// Every still waits for settle(): no text caught mid-scramble.
//   CORTEX_UI_URL=http://localhost:5279/ node scripts/p5_shots.mjs views|extras|looks [--only a,b]
//     views   every ANSWERS and Range view, front and turned → docs/screenshots/phase5/<view>/
//     extras  hover path, searchlight, bubbles, watermark, Range zoom → docs/screenshots/phase5/<kind>/
//     looks   one ANSWERS view in Paper, Blueprint, CRT; one view in each palette → .../themes/
import { spawn } from 'node:child_process'
import { existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync, mkdirSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { settle } from './lib/settle.mjs'

const args = process.argv.slice(2)
const job = args[0]
const opt = (k, d) => {
  const i = args.indexOf(`--${k}`)
  return i >= 0 ? args[i + 1] : d
}
if (!['views', 'extras', 'looks'].includes(job)) {
  console.error('usage: p5_shots.mjs views|extras|looks [--only a,b]')
  process.exit(2)
}
const base = process.env.CORTEX_UI_URL ?? 'http://localhost:5279/'
const OUT = opt('out', 'docs/screenshots/phase5')
const only = opt('only', '')
const pick = (xs) => xs.filter((x) => only === '' || only.split(',').includes(Array.isArray(x) ? x[0] : x))
const W = 1440
const H = 900
const ANSWERS = ['stream', 'flow', 'chord', 'clock', 'calendar', 'returns', 'lifelines', 'balance', 'waves']
const ANSWERS_B = ['columns', 'bars', 'ranks', 'quiet', 'strata', 'seals', 'origins', 'directions']
const RANGE = ['range', 'bridges', 'fieldtime', 'transfers', 'lineage']

const sleep = (ms) => new Promise((r) => setTimeout(r, ms))
const profile = mkdtempSync(join(tmpdir(), 'cxp5s-'))
const chrome = spawn(
  '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome',
  ['--headless=new', '--use-angle=metal', '--ignore-gpu-blocklist', '--hide-scrollbars', '--remote-debugging-port=0', `--user-data-dir=${profile}`, `--window-size=${W},${H}`, 'about:blank'],
  { stdio: 'ignore' },
)
const quit = (code) => {
  try {
    chrome.kill('SIGKILL')
  } catch {}
  // let Chrome die before its profile is removed (it writes into it while it exits)
  Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, 600)
  rmSync(profile, { recursive: true, force: true })
  process.exit(code)
}
setTimeout(() => {
  console.error('timeout')
  quit(1)
}, 1_500_000)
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
const js = async (expr) => (await send('Runtime.evaluate', { expression: expr, awaitPromise: true, returnByValue: true })).result?.result?.value
const waitFor = async (expr, ms = 60_000) => {
  const t0 = Date.now()
  while (Date.now() - t0 < ms) {
    if (await js(`(() => { try { return !!(${expr}) } catch { return false } })()`)) return true
    await sleep(100)
  }
  return false
}
const step = async (s) => {
  for (let f = 0; f < Math.round(s * 30); f++) await js('window.__cortexStep(1/30)')
}
const mouse = (type, x, y, extra = {}) => send('Input.dispatchMouseEvent', { type, x, y, button: 'none', ...extra })
const shot = async (file) => {
  await settle(js, { step: () => js('window.__cortexStep(1/30)') })
  mkdirSync(join(file, '..'), { recursive: true })
  const r = await send('Page.captureScreenshot', { format: 'png' })
  writeFileSync(file, Buffer.from(r.result.data, 'base64'))
  console.log(file)
}
let nav = 0
const open = async (extra = '') => {
  await send('Emulation.setDeviceMetricsOverride', { width: W, height: H, deviceScaleFactor: 1, mobile: false })
  await send('Page.navigate', { url: `${base}?r=${++nav}#static&film&startfilm=off&motion=full${extra}` })
  if (!(await waitFor('window.__cortexReady === true'))) {
    console.error('page never became ready')
    quit(1)
  }
  await waitFor('!document.body.innerText.includes("Connecting to the CORTEX")', 20_000)
  await step(6) // the start: boot and the first picture
}
const form = async (v, s = 4) => {
  await js(`window.__cortexViz.getState().setForm('${v}')`)
  await step(s)
}
const turn = async () => {
  await js('(() => { const e = window.__cortexEngine; e.camera.orbitStep(38, -24, e.simTime) })()')
  await step(1.8)
}
const home = async () => {
  await js('window.__cortexEngine.camera.resetToHome()')
  await step(1.6)
}
const dir = (v) => (RANGE.includes(v) ? 'range' : v)

if (job === 'views') {
  await open()
  await js('window.__cortexViz.getState().setSpec({ dims: 3 })')
  for (const v of pick([...ANSWERS, ...ANSWERS_B, ...RANGE])) {
    await form(v)
    await shot(join(OUT, dir(v), `${v}-front.png`))
    await turn()
    await shot(join(OUT, dir(v), `${v}-turned.png`))
    await home()
  }
  quit(0)
}

if (job === 'extras') {
  await open()
  // the hover path: a real mouse comes to rest on a mark of the view (the page's own pointer handlers)
  for (const v of pick(['columns', 'stream', 'chord', 'calendar', 'range'])) {
    await form(v)
    let hit = null
    for (let gy = 0.3; gy <= 0.75 && hit === null; gy += 0.05)
      for (let gx = 0.35; gx <= 0.8 && hit === null; gx += 0.03) {
        const x = Math.round(W * gx)
        const y = Math.round(H * gy)
        await mouse('mouseMoved', x, y)
        await step(0.1)
        if ((await js('window.__cortexEngine.hover')) >= 0) hit = [x, y]
      }
    if (hit === null) {
      console.error(`no mark under the mouse in ${v}`)
      continue
    }
    // the box shows once the entry's text arrived from the service (real time), then follows the camera
    for (let k = 0; k < 100 && !(await js(`!!document.querySelector('[role=tooltip]')`)); k++) {
      await sleep(50)
      await step(1 / 30)
    }
    await step(0.5)
    if (!(await js(`!!document.querySelector('[role=tooltip]')`))) {
      console.error(`no hover box in ${v}`)
      continue
    }
    await shot(join(OUT, 'hover', `hover-${v}.png`))
    await mouse('mouseMoved', W - 40, 120)
    await step(0.5)
  }
  // the searchlight: a search lights its hits in the view, the light falls on the densest group
  const q = opt('query', 'sync')
  for (const v of pick(['strata', 'columns', 'stream', 'calendar', 'range'])) {
    await form(v)
    await js(`(async () => { const s = window.__cortexStore.getState(); s.setQuery(${JSON.stringify(q)}); await s.search(${JSON.stringify(q)}) })()`)
    await step(2.4)
    await shot(join(OUT, 'searchlight', `searchlight-${v}.png`))
    await js(`(async () => { const s = window.__cortexStore.getState(); s.setQuery(''); await s.search('') })()`)
    await step(1)
  }
  // the watermark behind the circle views (09 §9.18): Wheel as well as Chord and Clock
  if (only === '' || only.split(',').includes('wheel')) {
    await form('wheel')
    await shot(join(OUT, 'watermark', 'watermark-wheel.png'))
  }
  // Clusters as filled bubbles with the field as colour (19 §5), flat and in space
  if (only === '' || only.split(',').includes('bubbles')) {
    await js(`window.__cortexViz.getState().setSpec({ groupBy: 'field', colorBy: 'field', dims: 2 })`)
    await form('clusters', 5)
    await shot(join(OUT, 'range', 'bubbles-2d.png'))
    await js(`window.__cortexViz.getState().setSpec({ dims: 3 })`)
    await step(3)
    await turn()
    await shot(join(OUT, 'range', 'bubbles-3d-turned.png'))
    await home()
    await js(`window.__cortexViz.getState().setSpec({ groupBy: 'space', colorBy: 'space' })`)
  }
  quit(0)
}

if (job === 'looks') {
  // one ANSWERS view in each theme the critic asked for; the theme is forced by the URL (no saved setting)
  for (const [theme, v] of pick([
    ['paper', 'stream'],
    ['blueprint', 'stream'],
    ['crt', 'stream'],
  ])) {
    await open(`&theme=${theme}`)
    if (theme === 'crt') {
      // CRT opens with the letter of the day (phase 8): a key goes on, as the letter says
      for (let k = 0; k < 100 && !(await js(`!!document.querySelector('[aria-label="Letter of the day"]')`)); k++) await step(0.1)
      await send('Input.dispatchKeyEvent', { type: 'keyDown', key: 'Enter', code: 'Enter', windowsVirtualKeyCode: 13 })
      await send('Input.dispatchKeyEvent', { type: 'keyUp', key: 'Enter', code: 'Enter', windowsVirtualKeyCode: 13 })
      await step(2)
    }
    await form(v)
    await shot(join(OUT, 'themes', `${theme}-${v}.png`))
  }
  // one view in each of the seven palettes
  for (const [palette, v] of pick([
    ['violet-nebula', 'columns'],
    ['lava', 'flow'],
    ['ocean', 'waves'],
    ['forest', 'lifelines'],
    ['aurora', 'chord'],
    ['mono', 'clock'],
    ['sunset', 'range'],
  ])) {
    await open(`&palette=${palette}`)
    await form(v)
    await shot(join(OUT, 'palettes', `${palette}-${v}.png`))
  }
  quit(0)
}
