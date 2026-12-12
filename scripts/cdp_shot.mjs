#!/usr/bin/env node
// Screenshots and frame sequences of the particle canvas on the real GPU (headless Chrome, ANGLE Metal),
// driven over the DevTools protocol so the shot waits for the page instead of a virtual clock.
//
//   node scripts/cdp_shot.mjs <url> <out.png> [--size 1440x900] [--wait "expr"] [--delay 1500]
//                             [--frames N --fps 30]   (writes out-0000.png … for video)
//                             [--eval "js before the shot"]
import { spawn } from 'node:child_process'
import { mkdtempSync, readFileSync, rmSync, writeFileSync, existsSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

const args = process.argv.slice(2)
const url = args[0]
const out = args[1]
const opt = (name, def) => {
  const i = args.indexOf(`--${name}`)
  return i >= 0 ? args[i + 1] : def
}
const [w, h] = opt('size', '1440x900').split('x').map(Number)
const waitExpr = opt('wait', 'window.__cortexReady === true')
const delay = Number(opt('delay', '1500'))
const frames = Number(opt('frames', '0'))
const fps = Number(opt('fps', '30'))
const pre = opt('eval', '')
// --probe: an expression printed as JSON right before the shot (debugging)
const probe = opt('probe', '')
// --virtual: advance the engine's virtual clock by 1/fps before every frame (film mode)
const virtual = args.includes('--virtual')
if (!url || !out) {
  console.error('usage: cdp_shot.mjs <url> <out.png> [options]')
  process.exit(2)
}

const chrome = '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome'
const profile = mkdtempSync(join(tmpdir(), 'cxshot-'))
const proc = spawn(
  chrome,
  [
    '--headless=new',
    '--use-angle=metal',
    '--ignore-gpu-blocklist',
    '--enable-unsafe-webgpu',
    '--hide-scrollbars',
    '--remote-debugging-port=0',
    `--user-data-dir=${profile}`,
    `--window-size=${w},${h}`,
    'about:blank',
  ],
  { stdio: 'ignore' },
)
const sleep = (ms) => new Promise((r) => setTimeout(r, ms))
const done = (code) => {
  try {
    proc.kill('SIGKILL')
  } catch {}
  try {
    rmSync(profile, { recursive: true, force: true })
  } catch {}
  process.exit(code)
}
setTimeout(() => {
  console.error('timeout')
  done(1)
}, 120_000)

let port = 0
for (let i = 0; i < 100 && port === 0; i++) {
  const f = join(profile, 'DevToolsActivePort')
  if (existsSync(f)) port = Number(readFileSync(f, 'utf8').split('\n')[0])
  else await sleep(100)
}
if (!port) {
  console.error('chrome did not start')
  done(1)
}
const list = await (await fetch(`http://127.0.0.1:${port}/json/list`)).json()
const page = list.find((t) => t.type === 'page')
const ws = new WebSocket(page.webSocketDebuggerUrl)
await new Promise((r) => ws.addEventListener('open', r, { once: true }))
let next = 1
const pending = new Map()
ws.addEventListener('message', (ev) => {
  const m = JSON.parse(ev.data)
  if (m.id && pending.has(m.id)) {
    pending.get(m.id)(m)
    pending.delete(m.id)
  }
})
const send = (method, params = {}) =>
  new Promise((resolve) => {
    const id = next++
    pending.set(id, resolve)
    ws.send(JSON.stringify({ id, method, params }))
  })
const evalJs = async (expr) => (await send('Runtime.evaluate', { expression: expr, awaitPromise: true, returnByValue: true })).result?.result?.value

await send('Emulation.setDeviceMetricsOverride', { width: w, height: h, deviceScaleFactor: 2, mobile: false })
await send('Page.enable')
await send('Page.navigate', { url })
let ok = false
for (let i = 0; i < 300; i++) {
  if (await evalJs(`(() => { try { return !!(${waitExpr}) } catch { return false } })()`)) {
    ok = true
    break
  }
  await sleep(100)
}
if (!ok) {
  console.error(`wait condition never true: ${waitExpr}`)
  done(1)
}
await sleep(delay)
if (virtual) await evalJs(`window.__cortexStep(${1 / fps})`)
if (pre) await evalJs(pre)
// --after: wait after the scripted action, so the page reacts before the shot
await sleep(Number(opt('after', '0')))
if (probe) console.log(`probe ${JSON.stringify(await evalJs(`(() => { try { return ${probe} } catch (e) { return String(e) } })()`))}`)
const shot = async (file) => {
  const r = await send('Page.captureScreenshot', { format: 'png' })
  writeFileSync(file, Buffer.from(r.result.data, 'base64'))
}
if (frames > 0) {
  const base = out.replace(/\.png$/, '')
  const t0 = Date.now()
  for (let f = 0; f < frames; f++) {
    if (virtual) {
      await evalJs(`window.__cortexStep(${1 / fps})`)
    } else {
      const due = t0 + (f * 1000) / fps
      const wait = due - Date.now()
      if (wait > 0) await sleep(wait)
    }
    await shot(`${base}-${String(f).padStart(4, '0')}.png`)
  }
  console.log(`${frames} frames → ${base}-NNNN.png in ${((Date.now() - t0) / 1000).toFixed(1)} s`)
} else {
  await shot(out)
  console.log(out)
}
const stats = await evalJs('JSON.stringify(window.__cortexStats ? window.__cortexStats() : null)')
if (stats) console.log(`stats ${stats}`)
done(0)
