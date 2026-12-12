#!/usr/bin/env node
// Screenshots and films of the phase-8 views (D-065): Candidates, Hypothesis tree, Scoreboard,
// Session Spectrum, CRT start — in headless Chrome against a Vite dev server whose /api reaches a
// development service with the demo corpus. Film mode (#film): the page runs on the engine clock, which
// this script steps frame by frame, so every picture is frame-exact.
//   node scripts/p8_views.mjs shots <view> --at 0.5,2,4 [--turn 4] [--out dir] [--motion full|calm|off]
//   node scripts/p8_views.mjs film  <view> --record out.mp4 [--seconds 10] [--fps 30] [--turn 5]
//   node scripts/p8_views.mjs fps   <view> [--seconds 6] [--threads N]   13 test 18: frame times in real
//        time (not film mode) while the view arrives and the camera turns; `--threads N` stands the
//        Candidates run's threads up to N (the record's own threads, repeated between its own thoughts)
//   view: candidates | tree | scoreboard | spectrum | multiples | crt-boot
// The times count from the moment the view's picture stands (its overlay arrived). `--turn S` turns
// the camera 35° aside and tilts it at S seconds (spec 16) and brings it home 2.4 s later.
// Base URL from CORTEX_UI_URL (default http://localhost:5214/).
import { spawn, execFileSync } from 'node:child_process'
import { existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync, mkdirSync } from 'node:fs'
import { tmpdir, loadavg } from 'node:os'
import { join, dirname } from 'node:path'
import { settle } from './lib/settle.mjs'

const args = process.argv.slice(2)
const [mode, view] = args
const opt = (k, d) => {
  const i = args.indexOf(`--${k}`)
  return i >= 0 ? args[i + 1] : d
}
if (!['shots', 'film', 'fps'].includes(mode) || !view) {
  console.error('usage: p8_views.mjs shots|film <view> [--at s,s] [--record out.mp4]')
  process.exit(2)
}
const base = process.env.CORTEX_UI_URL ?? 'http://localhost:5214/'
const fps = Number(opt('fps', '30'))
const motion = opt('motion', 'full')
const [W, H] = opt('size', '1440x900').split('x').map(Number)
const at = opt('at', '1')
  .split(',')
  .map(Number)
const turn = Number(opt('turn', 'NaN'))
const seconds = Number(opt('seconds', '10'))
const out = opt('out', `docs/screenshots/phase8/${view === 'multiples' ? 'spectrum' : view}`)
const theme = opt('theme', view === 'crt-boot' ? 'crt' : '')

const sleep = (ms) => new Promise((r) => setTimeout(r, ms))
const profile = mkdtempSync(join(tmpdir(), 'cxp8-'))
const chrome = spawn(
  '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome',
  ['--headless=new', '--use-angle=metal', '--ignore-gpu-blocklist', '--hide-scrollbars', '--remote-debugging-port=0', `--user-data-dir=${profile}`, `--window-size=${W},${H}`, 'about:blank'],
  { stdio: 'ignore' },
)
const quit = (code) => {
  try {
    chrome.kill('SIGKILL')
  } catch {}
  rmSync(profile, { recursive: true, force: true })
  process.exit(code)
}
setTimeout(() => {
  console.error('timeout')
  quit(1)
}, 600_000)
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
const step = (n = 1) => js(`(async () => { for (let i = 0; i < ${n}; i++) await window.__cortexStep(${1 / fps}) })()`)

// the record's own demo profile: signed in before anything is shown (CORTEX_DEMO_HOME names the record)
{
  const home = process.env.CORTEX_DEMO_HOME
  if (home !== undefined && existsSync(join(home, 'demo-password.txt'))) {
    const token = readFileSync(join(home, 'api.token'), 'utf8').trim()
    const apiPort = readFileSync(join(home, 'api.port'), 'utf8').trim()
    await fetch(`http://127.0.0.1:${apiPort}/api/lock/unlock`, {
      method: 'POST',
      headers: { 'x-cortex-token': token, 'content-type': 'application/json' },
      body: JSON.stringify({ username: 'demo', password: readFileSync(join(home, 'demo-password.txt'), 'utf8').trim() }),
    })
  }
}

if (mode === 'fps') {
  const seconds = Number(opt('seconds', '6'))
  const threads = Number(opt('threads', '0'))
  await send('Emulation.setDeviceMetricsOverride', { width: W, height: H, deviceScaleFactor: 2, mobile: false })
  if (threads > 0)
    await send('Page.addScriptToEvaluateOnNewDocument', {
      source: `(() => { const f0 = window.fetch; window.fetch = async (u, o) => { const r = await f0(u, o); if (!String(u).includes('/api/lab/run')) return r;
        const v = await r.clone().json(); const t = v.threads; const n = v.items.length; let k = 0;
        while (t.length < ${threads} && n > 1) { const a = (k * 7919) % n, c = (k * 104729 + 13) % n; k++; if (a !== c) t.push({ a, c, anchor: null, cos: 0.2 + (k % 50) / 100, stage: 'band', score: null, rank: null, idea: null }) }
        v.examined = t.length; return new Response(JSON.stringify(v), { status: 200, headers: { 'content-type': 'application/json' } }) } })()`,
    })
  await send('Page.navigate', { url: `${base}#static&startfilm=off&motion=full${theme ? `&theme=${theme}` : ''}` })
  for (let i = 0; i < 600 && !(await js('window.__cortexReady === true')); i++) await sleep(100)
  await sleep(4000)
  await js(`window.__cortexViz.getState().setLens?.({ closed: true })`)
  const form = view === 'multiples' ? 'spectrum' : view
  if (form === 'scoreboard') await js(`fetch('/api/lab/demo-council', { method: 'POST', headers: { 'content-type': 'application/json' }, body: '{}' }).then((r) => r.status)`)
  await js(`window.__cortexLab.getState().setMultiples(${view === 'multiples'})`)
  const load0 = loadavg()[0]
  // measured from the moment the view is asked for: the morph, the arrival and then the camera turning
  const r = await js(`new Promise((res) => {
    const e = window.__cortexEngine
    const t0 = performance.now()
    const times = []
    let last = t0
    let turned = false
    if (${JSON.stringify(view)} === 'crt-boot') window.__cortexCrt()
    else window.__cortexViz.getState().setForm(${JSON.stringify(form)})
    const frame = (now) => {
      times.push(now - last)
      last = now
      const u = (now - t0) / (${seconds} * 1000)
      if (!turned && u > 0.5) { turned = true; e.camera.orbitStep(35, -20, e.simTime) }
      if (u < 1) requestAnimationFrame(frame)
      else res(times.slice(2))
    }
    requestAnimationFrame(frame)
  })`)
  const t = [...r].sort((a, b) => a - b)
  const mean = r.reduce((a, b) => a + b, 0) / r.length
  const q = (x) => +t[Math.min(t.length - 1, Math.floor(x * t.length))].toFixed(2)
  console.log(
    JSON.stringify({
      test: 'spec 13 test 18',
      view,
      threads: await js(`window.__cortexLab.getState().overlay?.threads?.length ?? window.__cortexLab.getState().overlay?.curves?.length ?? null`),
      particles: await js(`window.__cortexViz.getState().meta?.count ?? null`),
      gpu: await js(`window.__cortexEngine?.backend ?? window.__cortexEngine?.kind ?? (navigator.gpu ? 'webgpu available' : 'webgl2')`),
      frames: r.length,
      mean_ms: +mean.toFixed(2),
      fps: +(1000 / mean).toFixed(1),
      p50_ms: q(0.5),
      p95_ms: q(0.95),
      p99_ms: q(0.99),
      max_ms: +t[t.length - 1].toFixed(2),
      over_20ms: r.filter((x) => x > 20).length,
      load_average_1min: [load0, loadavg()[0]],
    }),
  )
  quit(0)
}

await send('Emulation.setDeviceMetricsOverride', { width: W, height: H, deviceScaleFactor: 1, mobile: false })
await send('Page.navigate', {
  url: `${base}#static&film&startfilm=off&motion=${motion}${theme ? `&theme=${theme}` : ''}`,
})
for (let i = 0; i < 600 && !(await js('window.__cortexReady === true')); i++) await sleep(100)
// let the boot settle on the engine clock
await step(Math.round(fps * 6))
// close the lens panel so the view has the canvas to itself (the drawer button stays)
await js(`window.__cortexViz.getState().setLens?.({ closed: true })`)

if (view === 'crt-boot') {
  await js(`window.__cortexCrt()`)
  // the letter's clock starts on its first frame: wait for the words in real time, without stepping
  for (let i = 0; i < 100 && !(await js(`!!document.querySelector('[aria-label="Letter of the day"]')`)); i++)
    await sleep(50)
} else {
  const form = view === 'multiples' ? 'spectrum' : view
  if (form === 'scoreboard' && opt('demo', 'yes') === 'yes')
    await js(`fetch('/api/lab/demo-council', { method: 'POST', headers: { 'content-type': 'application/json' }, body: '{}' }).then((r) => r.status)`)
  await js(`window.__cortexLab.getState().setMultiples(${view === 'multiples'})`)
  await js(`window.__cortexViz.getState().setForm('${form}')`)
  // the view stands once its overlay arrived and the morph landed (the service is read in real time)
  for (let i = 0; i < 600; i++) {
    const ok = await js(`!!document.querySelector('header[data-form="${form}"]') && !window.__cortexViz.getState().morphing`)
    if (ok) break
    await step(1)
    await sleep(30)
  }
}

let t = 0
const turnAt = (s) => {
  if (Number.isFinite(turn) && Math.abs(s - turn) < 0.5 / fps)
    return js(`(() => { const e = window.__cortexEngine; e.camera.orbitStep(35, -20, e.simTime) })()`)
  if (Number.isFinite(turn) && Math.abs(s - (turn + 2.4)) < 0.5 / fps)
    return js(`window.__cortexEngine.camera.resetToHome()`)
  return null
}

if (mode === 'shots') {
  mkdirSync(out, { recursive: true })
  const last = Math.max(...at)
  const want = new Map(at.map((s) => [Math.round(s * fps), s]))
  let shift = 0
  for (let f = 0; f <= Math.round(last * fps); f++) {
    t = f / fps
    await turnAt(t)
    if (want.has(f)) {
      // never a text caught mid-scramble (critic 8A X1): the clock is stepped while a text settles, and
      // the file is named by the time it really shows
      const before = shift
      await settle(js, { step: async () => { shift++; await step(1) } })
      const r = await send('Page.captureScreenshot', { format: 'png' })
      const file = join(out, `${view}-${motion}-${(want.get(f) + shift / fps).toFixed(1)}s.png`)
      if (shift > before) console.log(`settled ${shift - before} frames later`)
      writeFileSync(file, Buffer.from(r.result.data, 'base64'))
      console.log(file, process.env.P8_DEBUG ? await js(process.env.P8_DEBUG) : '')
    }
    await step(1)
  }
  quit(0)
}

const record = opt('record', `docs/videos/phase8/${view}.mp4`)
const dir = mkdtempSync(join(tmpdir(), 'cxp8frames-'))
const total = Math.round(seconds * fps)
for (let f = 0; f < total; f++) {
  t = f / fps
  await turnAt(t)
  const r = await send('Page.captureScreenshot', { format: 'png' })
  writeFileSync(join(dir, `f-${String(f).padStart(5, '0')}.png`), Buffer.from(r.result.data, 'base64'))
  await step(1)
}
mkdirSync(dirname(record), { recursive: true })
execFileSync('ffmpeg', ['-loglevel', 'error', '-y', '-framerate', String(fps), '-i', join(dir, 'f-%05d.png'), '-c:v', 'libx264', '-pix_fmt', 'yuv420p', '-crf', '18', record])
rmSync(dir, { recursive: true, force: true })
console.log(JSON.stringify({ view, motion, video: record, frames: total, fps }))
quit(0)
