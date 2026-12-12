#!/usr/bin/env node
// Spec 16 test 1 for every view of phase 5 (the 17 ANSWERS, the five Range views and the table builder's
// six forms): each one turns by mouse, trackpad and keyboard with real input events, its depth shows when
// tilted (columns cuboids, lines bands, circles rings: the picture has a z extent and the camera lets it
// show), the start view is frontal and flat, and `0` and a double click on empty space bring it back.
// Headless Chrome on the real GPU, film clock (frame-exact), against a dev server with a demo record.
//   CORTEX_UI_URL=http://localhost:5277/ node scripts/p5_turn_test.mjs [--out log.json]
// Prints one line per view and a summary; exits 1 if any check fails.
import { spawn } from 'node:child_process'
import { existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { loadavg, tmpdir } from 'node:os'
import { join } from 'node:path'

const args = process.argv.slice(2)
const opt = (k, d) => {
  const i = args.indexOf(`--${k}`)
  return i >= 0 ? args[i + 1] : d
}
const base = process.env.CORTEX_UI_URL ?? 'http://localhost:5178/'
const W = 1440
const H = 900
const DEG = 180 / Math.PI
const ANSWERS = ['stream', 'flow', 'chord', 'clock', 'calendar', 'returns', 'lifelines', 'balance', 'waves']
const ANSWERS_B = ['columns', 'bars', 'ranks', 'quiet', 'strata', 'seals', 'origins', 'directions']
const RANGE = ['range', 'bridges', 'fieldtime', 'transfers', 'lineage']
const TABLE_FORMS = ['table', 'columns', 'bars', 'heatmap', 'waves', 'dots']

const sleep = (ms) => new Promise((r) => setTimeout(r, ms))
const profile = mkdtempSync(join(tmpdir(), 'cxturn-'))
const chrome = spawn(
  '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome',
  ['--headless=new', '--use-angle=metal', '--ignore-gpu-blocklist', '--hide-scrollbars', '--remote-debugging-port=0', `--user-data-dir=${profile}`, `--window-size=${W},${H}`, 'about:blank'],
  { stdio: 'ignore' },
)
const quit = (code) => {
  try {
    chrome.kill('SIGKILL')
  } catch {}
  try {
    rmSync(profile, { recursive: true, force: true })
  } catch {}
  process.exit(code)
}
setTimeout(() => {
  console.error('timeout')
  quit(1)
}, 900_000)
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
const js = async (expr) =>
  (await send('Runtime.evaluate', { expression: expr, awaitPromise: true, returnByValue: true })).result?.result?.value
const waitFor = async (expr, ms = 60_000) => {
  const t0 = Date.now()
  while (Date.now() - t0 < ms) {
    if (await js(`(() => { try { return !!(${expr}) } catch { return false } })()`)) return true
    await sleep(100)
  }
  return false
}
await send('Emulation.setDeviceMetricsOverride', { width: W, height: H, deviceScaleFactor: 1, mobile: false })

// ---- input with real events (CDP Input domain): the page's own handlers see them ----
const mouse = (type, x, y, extra = {}) => send('Input.dispatchMouseEvent', { type, x, y, button: 'left', ...extra })
const dragBy = async (x, y, dx, step) => {
  await mouse('mousePressed', x, y, { buttons: 1, clickCount: 1 })
  for (let k = 1; k <= 6; k++) {
    await mouse('mouseMoved', x + (dx * k) / 6, y, { buttons: 1 })
    await step(1 / 30)
  }
  await mouse('mouseReleased', x + dx, y, { buttons: 0, clickCount: 1 })
}
const swipe = async (x, y, step) => {
  // a two-finger swipe on a trackpad: sideways pixel deltas without ctrl (16 §1.2)
  for (let k = 0; k < 6; k++) {
    await send('Input.dispatchMouseEvent', { type: 'mouseWheel', x, y, deltaX: -14.5, deltaY: 0 })
    await step(1 / 30)
  }
}
const key = async (k, code, keyCode) => {
  await send('Input.dispatchKeyEvent', { type: 'keyDown', key: k, code, windowsVirtualKeyCode: keyCode })
  await send('Input.dispatchKeyEvent', { type: 'keyUp', key: k, code, windowsVirtualKeyCode: keyCode })
}
const dbl = async (x, y, step) => {
  // the pointer comes to the empty spot first, as a hand would: the hover leaves the picture
  await mouse('mouseMoved', x - 20, y + 10, { buttons: 0 })
  await mouse('mouseMoved', x, y, { buttons: 0 })
  await step(0.3)
  await mouse('mousePressed', x, y, { buttons: 1, clickCount: 1 })
  await mouse('mouseReleased', x, y, { clickCount: 1 })
  await mouse('mousePressed', x, y, { buttons: 1, clickCount: 2 })
  await mouse('mouseReleased', x, y, { clickCount: 2 })
}

const results = []
const record = (view, checks, info) => {
  const ok = Object.values(checks).every(Boolean)
  results.push({ view, ok, checks, info })
  console.log(`${ok ? 'PASS' : 'FAIL'} ${view} ${JSON.stringify(info)}${ok ? '' : ` ${JSON.stringify(checks)}`}`)
}

// ---- the canvas views: ANSWERS and Range ----
await send('Page.navigate', { url: `${base}?r=1#static&film&motion=full` })
if (!(await waitFor('window.__cortexReady === true'))) {
  console.error('page never became ready')
  quit(1)
}
await waitFor('!document.body.innerText.includes("Connecting to the CORTEX")', 20_000)
const cstep = async (s) => {
  for (let f = 0; f < Math.round(s * 30); f++) await js('window.__cortexStep(1/30)')
}
const cam = async () =>
  JSON.parse(
    await js(
      `JSON.stringify({ ...window.__cortexEngine.camera.state, depthScale: window.__cortexEngine.camera.depthScale, depth: window.__cortexDepth(), form: window.__cortexViz.getState().form })`,
    ),
  )
await cstep(6) // the start: boot and the first picture
const centre = { x: 900, y: 470 } // the middle of the canvas beside the lens
const empty = { x: W - 90, y: 150 } // a corner of the canvas no view draws into
const front = (c) => Math.abs(c.yaw * DEG) < 0.5 && Math.abs(c.pitch * DEG) < 0.5 && c.depthScale < 0.01
const only = opt('only', '')
for (const v of [...ANSWERS, ...ANSWERS_B, ...RANGE].filter((x) => only === '' || only.split(',').includes(x))) {
  await js(`window.__cortexViz.getState().setForm('${v}')`)
  await cstep(4)
  const c0 = await cam()
  // mouse: drag 140 px to the right
  await dragBy(centre.x, centre.y, 140, cstep)
  await cstep(1.6)
  const c1 = await cam()
  // 0: back to the start view
  await key('0', 'Digit0', 48)
  await cstep(1.6)
  const c2 = await cam()
  // trackpad: a two-finger swipe
  await swipe(centre.x, centre.y, cstep)
  await cstep(1.6)
  const c3 = await cam()
  // double click on empty space: back to the start view
  // empty space: the first of a few spots with no particle under the pointer (a turned plane may reach
  // into a corner)
  let spot = empty
  let spotHover = -2
  for (const p of [empty, { x: W - 90, y: H - 260 }, { x: 420, y: 150 }, { x: 420, y: H - 120 }]) {
    await mouse('mouseMoved', p.x, p.y, { buttons: 0 })
    await cstep(0.2)
    spotHover = await js('window.__cortexEngine.hover')
    // the spot must be the canvas itself, not a panel over it (Lineage shows its idea card top right)
    const onCanvas = await js(`document.elementFromPoint(${String(p.x)}, ${String(p.y)})?.tagName === 'CANVAS'`)
    if (spotHover === -1 && onCanvas === true) {
      spot = p
      break
    }
  }
  await dbl(spot.x, spot.y, cstep)
  await cstep(2.2)
  const c4 = await cam()
  // keyboard: → turns 15°, ↑ tilts 15°
  await key('ArrowRight', 'ArrowRight', 39)
  await key('ArrowUp', 'ArrowUp', 38)
  await cstep(1.6)
  const c5 = await cam()
  await key('0', 'Digit0', 48)
  await cstep(1.6)
  const c6 = await cam()
  record(
    v,
    {
      'form shown': c0.form === v,
      'starts frontal and flat': front(c0),
      'has depth to show (z extent > 0.02)': c0.depth > 0.02,
      'mouse turns it (> 5°)': Math.abs((c1.yaw - c0.yaw) * DEG) > 5,
      'tilted: the depth shows (depthScale > 0.3)': c1.depthScale > 0.3,
      '0 brings back the start view': front(c2),
      'trackpad swipe turns it (> 2°)': Math.abs((c3.yaw - c2.yaw) * DEG) > 2,
      'double click on empty space: start view': front(c4),
      'arrow keys turn 15° and tilt 15° (±1°)':
        Math.abs(Math.abs((c5.yaw - c4.yaw) * DEG) - 15) < 1 && Math.abs(Math.abs((c5.pitch - c4.pitch) * DEG) - 15) < 1,
      'keys: the depth shows': c5.depthScale > 0.3,
      '0 after the keys: start view': front(c6),
    },
    {
      depth: +c0.depth.toFixed(3),
      mouseDeg: +((c1.yaw - c0.yaw) * DEG).toFixed(1),
      swipeDeg: +((c3.yaw - c2.yaw) * DEG).toFixed(1),
      afterDouble: [+(c4.yaw * DEG).toFixed(2), +(c4.pitch * DEG).toFixed(2), +c4.depthScale.toFixed(2)],
      spot: [spot.x, spot.y, spotHover],
      keys: [+((c5.yaw - c4.yaw) * DEG).toFixed(1), +((c5.pitch - c4.pitch) * DEG).toFixed(1)],
    },
  )
}

// ---- the table builder (its own plane and camera, tables/orbit.ts) ----
const ready = '!!window.__cortexTables && !window.__cortexTables.busy() && !!window.__cortexTables.store.getState().table'
let nav = 1
for (const form of only === '' ? TABLE_FORMS : []) {
  const axes = form === 'waves' ? 'across=week&down=source' : form === 'table' ? 'across=kind&down=project' : 'across=month&down=speaker'
  await send('Page.navigate', { url: `${base}?r=${String(++nav)}#static&film&page=numbers&motion=full&${axes}&form=${form}` })
  const t0 = Date.now()
  while (!(await js(`(() => { try { return ${ready} } catch { return false } })()`))) {
    if (Date.now() - t0 > 60_000) break
    await js('(window.__cortexTables?.step ?? window.__cortexStep)?.(1 / 30)')
    await sleep(30)
  }
  const tstep = async (s) => {
    for (let f = 0; f < Math.round(s * 30); f++) await js('window.__cortexTables.step(1/30)')
  }
  await tstep(2)
  const tc = async () => JSON.parse(await js('JSON.stringify(window.__cortexTables.cam())'))
  // the stage's canvas: the page right of the panel
  const box = JSON.parse(
    await js(`JSON.stringify((() => { const c = document.querySelector('[data-page="numbers"] canvas'); const r = c.getBoundingClientRect(); return { x: r.left + r.width / 2, y: r.top + r.height / 2, ex: r.right - 30, ey: r.top + 30 } })())`),
  )
  const c0 = await tc()
  await dragBy(box.x, box.y, 140, tstep)
  await tstep(1.6)
  const c1 = await tc()
  await key('0', 'Digit0', 48)
  await tstep(1.6)
  const c2 = await tc()
  await swipe(box.x, box.y, tstep)
  await tstep(1.6)
  const c3 = await tc()
  await dbl(box.ex, box.ey, tstep)
  await tstep(1.6)
  const c4 = await tc()
  await key('ArrowRight', 'ArrowRight', 39)
  await key('ArrowUp', 'ArrowUp', 38)
  await tstep(1.6)
  const c5 = await tc()
  await key('0', 'Digit0', 48)
  await tstep(1.6)
  const c6 = await tc()
  // the table camera counts in degrees (tables/orbit.ts)
  const tfront = (c) => Math.abs(c.yaw) < 0.5 && Math.abs(c.pitch) < 0.5
  record(
    `table builder: ${form}`,
    {
      'starts frontal': tfront(c0),
      'mouse turns it (> 5°)': Math.abs(c1.yaw - c0.yaw) > 5,
      '0 brings back the start view': tfront(c2),
      'trackpad swipe turns it (> 2°)': Math.abs(c3.yaw - c2.yaw) > 2,
      'double click on empty space: start view': tfront(c4),
      'arrow keys turn 15° and tilt 15° (±1°)':
        Math.abs(Math.abs(c5.yaw - c4.yaw) - 15) < 1 && Math.abs(Math.abs(c5.pitch - c4.pitch) - 15) < 1,
      '0 after the keys: start view': tfront(c6),
    },
    {
      mouseDeg: +(c1.yaw - c0.yaw).toFixed(1),
      swipeDeg: +(c3.yaw - c2.yaw).toFixed(1),
      keys: [+(c5.yaw - c4.yaw).toFixed(1), +(c5.pitch - c4.pitch).toFixed(1)],
    },
  )
}

const failed = results.filter((r) => !r.ok)
const summary = { views: results.length, passed: results.length - failed.length, failed: failed.map((r) => r.view), load: loadavg().map((x) => +x.toFixed(2)) }
console.log(JSON.stringify(summary))
const out = opt('out', '')
if (out !== '') writeFileSync(out, JSON.stringify({ summary, results }, null, 2))
quit(failed.length === 0 ? 0 : 1)
