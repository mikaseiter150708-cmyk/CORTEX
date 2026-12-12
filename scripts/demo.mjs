#!/usr/bin/env node
// `cortex demo <name>` runner for development and acceptance (09 §12, D-024): plays a phase 2 signature
// in headless Chrome on the real GPU against the dev server.
//   node scripts/demo.mjs <name> [--motion full|calm|off] [--json]        real time, frame statistics
//   node scripts/demo.mjs <name> --record out.mp4 [--fps 30] [--size WxH]  film mode, frame-exact video
//     [--skip-boot]  the video starts when the demo starts (no boot section before it)
//   node scripts/demo.mjs startfilm --shots 0.5,2,4.6 --out dir     film mode, single frames (PNG) only
//     [--demo-time]  shot times count from the demo's start (the films' --skip-boot clock)
//   node scripts/demo.mjs film --aspect 9:16|16:9 --record out.mp4 [--fps 60]   the demo film of 09 §11:
//     the app (1440 × 900 at device scale 2) inside the frame of scripts/film/composer.mjs with the cues
//     of demo/film.yaml; 1080 × 1920 or 1920 × 1080, exactly the demo's seconds × fps frames from its start
//   startfilm (spec 21): `--startfilm short|off` sets `start.film`, `--seed N` the film's seed, `--skip S`
//   clicks at S seconds (real time) and reports how long the window took; the report lists every request
//   the page made before the sign-in (21 §0.2: none may touch the record)
import { spawn, execFileSync } from 'node:child_process'
import { existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync, mkdirSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join, dirname } from 'node:path'
import { settle } from './lib/settle.mjs'

const args = process.argv.slice(2)
const name = args[0]
const opt = (k, d) => {
  const i = args.indexOf(`--${k}`)
  return i >= 0 ? args[i + 1] : d
}
const motion = opt('motion', 'full')
const record = opt('record', '')
const fps = Number(opt('fps', '30'))
const aspect = opt('aspect', '')
const base = process.env.CORTEX_UI_URL ?? 'http://localhost:5178/'
const film_ = aspect !== '' ? await import('./film/composer.mjs') : null
if (film_ !== null && film_.SIZES[aspect] === undefined) {
  console.error('--aspect 9:16 or 16:9')
  process.exit(2)
}
const [W, H] = film_ !== null ? film_.SIZES[aspect] : opt('size', '1440x900').split('x').map(Number)
const shots = opt('shots', '')
  .split(',')
  .filter((x) => x !== '')
  .map(Number)
const shotDir = opt('out', '.')
const extra = `${opt('startfilm', '') ? `&startfilm=${opt('startfilm', '')}` : ''}${opt('seed', '') ? `&seed=${opt('seed', '')}` : ''}${opt('hash', '') ? `&${opt('hash', '')}` : ''}`
const skipAt = Number(opt('skip', 'NaN'))
if (!name) {
  console.error('usage: demo.mjs <name> [--motion m] [--record out.mp4] [--json]')
  process.exit(2)
}

const sleep = (ms) => new Promise((r) => setTimeout(r, ms))
const profile = mkdtempSync(join(tmpdir(), 'cxdemo-'))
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
  // Chrome may still write into its profile as it dies: a failed cleanup must not fail a finished film
  try {
    rmSync(profile, { recursive: true, force: true, maxRetries: 5, retryDelay: 200 })
  } catch {}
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
// the port file can stand before Chrome listens (a refused or impossible connect): ask again
let page = null
for (let i = 0; i < 50 && page === null; i++) {
  try {
    if (port > 0) page = (await (await fetch(`http://127.0.0.1:${port}/json/list`)).json()).find((t) => t.type === 'page') ?? null
  } catch {}
  if (page === null) {
    await sleep(200)
    const f = join(profile, 'DevToolsActivePort')
    if (existsSync(f)) port = Number(readFileSync(f, 'utf8').split('\n')[0])
  }
}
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
const send = (method, params = {}) => new Promise((r) => {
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

const film = record !== '' || shots.length > 0
// every request of the page before the sign-in (21 §0.2: none may touch the record): the page's own
// resource timing against the film's mark of act D (the sign-in), both on the page's clock
const RECORD_ROUTES = /^\/api\/(viz|records|search|status|ledger|hub|memory|anatomy|views|bookmarks)/
const requestsBeforeSignin = async () =>
  JSON.parse(
    (await js(`JSON.stringify((() => {
      const d = performance.getEntriesByName('cx:startfilm:D')[0]
      const at = d ? d.startTime : Infinity
      return performance.getEntriesByType('resource')
        .filter((r) => new URL(r.name).pathname.startsWith('/api/') && r.startTime < at)
        .map((r) => new URL(r.name).pathname)
    })())`)) ?? '[]',
  )
let act = 'loading'
const pollAct = async () => {
  if (name !== 'startfilm') return
  const a = await js('window.__cortexFilm?.().act')
  if (typeof a === 'string') act = a
}
await send('Emulation.setDeviceMetricsOverride', { width: W, height: H, deviceScaleFactor: film && film_ === null ? 1 : 2, mobile: false })
const appUrl = `${base}#static&demo=${name}&motion=${motion}${film ? '&film' : ''}${extra}`
if (film_ !== null) {
  // the frame page is written into a plain page of the same server (same origin as the app it holds)
  const here = dirname((await import('node:url')).fileURLToPath(import.meta.url))
  const html = film_.composerHtml({
    aspect,
    appUrl,
    cues: film_.readCues(join(here, '..', 'demo', 'film.yaml')),
    font: `${base}node_modules/@fontsource/inter/files/inter-latin-700-normal.woff2`,
  })
  await send('Page.navigate', { url: `${base}src/main.tsx` })
  await sleep(800)
  await js(`(() => { document.open(); document.write(${JSON.stringify(html)}); document.close(); return true })()`)
} else await send('Page.navigate', { url: appUrl })
if (!(await waitFor('window.__cortexReady === true'))) {
  console.error('page never became ready')
  quit(1)
}
// the service's status arrives in real time while a film steps a virtual clock: wait for it, so no
// frame shows "Connecting to the CORTEX service…" in the sidebar (critic round 3 calm film, frame 0)
if (name !== 'startfilm')
  await waitFor(`!${film_ !== null ? 'window.__appText()' : 'document.body.innerText'}.includes("Connecting to the CORTEX")`, 20_000)

if (film && shots.length > 0) {
  mkdirSync(shotDir, { recursive: true })
  const last = Math.max(...shots)
  const want = new Set(shots.map((t) => Math.round(t * fps)))
  // --demo-time: the shot times count from the demo's start (as the films of --skip-boot), not the page's
  if (args.includes('--demo-time')) {
    for (let g = 0; g < fps * 60 && !(await js('window.__cortexDemo !== undefined')); g++)
      await js(`window.__cortexStep(${1 / fps})`)
  }
  for (let f = 0; f <= Math.round(last * fps); f++) {
    await js(`window.__cortexStep(${1 / fps})`)
    await pollAct()
    if (!want.has(f + 1)) continue
    // a still never shows a text mid-scramble (the start film's own frames are the exception: it
    // scrambles on purpose)
    if (name !== 'startfilm') await settle(js, { step: () => js(`window.__cortexStep(${1 / fps})`) })
    const r = await send('Page.captureScreenshot', { format: 'png' })
    const file = join(shotDir, `${name}-${motion}-${((f + 1) / fps).toFixed(2)}.png`)
    writeFileSync(file, Buffer.from(r.result.data, 'base64'))
    const info = await js('JSON.stringify(window.__cortexFilm?.() ?? null)')
    // --probe <expr>: a debugging look at the page at each shot (printed beside the file)
    const probe = opt('probe', '')
    console.log(file, info, probe === '' ? '' : await js(`JSON.stringify((() => { try { return ${probe} } catch (e) { return String(e) } })())`))
  }
  const before = await requestsBeforeSignin()
  console.log(JSON.stringify({ beforeSignin: before, record: before.filter((p) => RECORD_ROUTES.test(p)) }))
  quit(0)
}

if (film) {
  const dir = mkdtempSync(join(tmpdir(), 'cxframes-'))
  let f = 0
  let after = -1
  const acts = []
  // --skip-boot: frames before the demo started (the boot) are stepped but not written
  const skipBoot = args.includes('--skip-boot')
  let skipped = 0
  for (; f < fps * 60; f++) {
    await js(`window.__cortexStep(${1 / fps})`)
    await pollAct()
    if (process.env.CORTEX_FILM_DEBUG && f % 10 === 0)
      console.error(f, await js(`JSON.stringify({ t: window.__filmTime?.(), waits: window.__filmWaits, v: (() => { const st = window.__cortexViz?.getState(); return st ? [st.form, st.sentenceForm, st.morphing, st.bootPhase] : null })() })`))
    if (acts.length === 0 || acts[acts.length - 1][0] !== act) acts.push([act, +(f / fps).toFixed(2)])
    if (skipBoot && skipped === f && !(await js('window.__cortexDemo !== undefined'))) {
      skipped++
      continue
    }
    // the demo film: JPEG frames (q 95) keep the disk free; the encode below is the only loss that counts
    const r = await send('Page.captureScreenshot', film_ !== null ? { format: 'jpeg', quality: 95 } : { format: 'png' })
    writeFileSync(join(dir, `f-${String(f - skipped).padStart(5, '0')}.${film_ !== null ? 'jpg' : 'png'}`), Buffer.from(r.result.data, 'base64'))
    if (film_ !== null) {
      // exactly the demo's seconds × fps frames (09 test 49: 1,440 frames for 24 s at 60 fps)
      const total = Math.round(((await js('window.__cortexDemo?.seconds')) ?? 24) * fps)
      if (f + 1 - skipped >= total) {
        f++
        break
      }
      continue
    }
    if (after < 0 && (await js('window.__cortexDemo?.done === true'))) after = f
    if (after >= 0 && f - after > fps * 0.5) break // half a second of rest after the demo
  }
  if (name === 'startfilm') {
    const mem = await js('JSON.stringify(window.__cortexMemory?.().film)')
    const before = await requestsBeforeSignin()
    console.error(JSON.stringify({ acts, filmMemoryAfter: JSON.parse(mem ?? 'null'), beforeSignin: before, recordBeforeSignin: before.filter((p) => RECORD_ROUTES.test(p)), source: await js('window.__cortexViz?.getState().particleSource') }))
  }
  mkdirSync(dirname(record), { recursive: true })
  execFileSync('ffmpeg', ['-loglevel', 'error', '-y', '-framerate', String(fps), '-i', join(dir, `f-%05d.${film_ !== null ? 'jpg' : 'png'}`), '-c:v', 'libx264', '-pix_fmt', 'yuv420p', '-crf', '18', record])
  rmSync(dir, { recursive: true, force: true })
  console.log(JSON.stringify({ name, motion, video: record, frames: film_ !== null ? f - skipped : f + 1 - skipped, skippedBoot: skipped, fps, ...(film_ !== null ? { aspect, load: (await import('node:os')).loadavg() } : {}) }))
  quit(0)
}

// real time: wait for the demo, then report its frame statistics and timeline marks
let skip = null
if (name === 'startfilm' && Number.isFinite(skipAt)) {
  // a click during acts A–C (21 test 6): the window has to stand within 180 ms
  await sleep(skipAt * 1000)
  const r = await js(`new Promise((res) => {
    const t0 = performance.now()
    window.dispatchEvent(new PointerEvent('pointerdown', { bubbles: true }))
    const check = () => {
      const f = window.__cortexFilm?.()
      if (f && f.act === 'idle') res({ ms: performance.now() - t0, act: f.act })
      else if (performance.now() - t0 > 2000) res({ ms: null, act: f?.act })
      else requestAnimationFrame(check)
    }
    check()
  })`)
  skip = r
}
if (!(await waitFor('window.__cortexDemo?.done === true', 120_000))) {
  console.error('demo did not finish')
  quit(1)
}
const stats = await js('JSON.stringify(window.__cortexStats())')
const marks = await js(`JSON.stringify(performance.getEntriesByType('mark').filter((m) => m.name.startsWith('cx:')).map((m) => [m.name, Math.round(m.startTime)]))`)
const filmInfo =
  name === 'startfilm'
    ? { skip, film: JSON.parse((await js('JSON.stringify(window.__cortexMemory?.().film)')) ?? 'null'), load: (await import('node:os')).loadavg()[0] }
    : {}
console.log(JSON.stringify({ name, motion, stats: JSON.parse(stats), marks: JSON.parse(marks), ...filmInfo }, null, args.includes('--json') ? 0 : 2))
quit(0)
