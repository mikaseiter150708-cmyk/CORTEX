#!/usr/bin/env node
// Shots and measurements of the phase-6 views Council and Code (spec 13 §2, 14 §1–2) in headless
// Chrome against a Vite dev server whose /api reaches a development service with the demo record
// (`POST /api/p6b/demo` seeds the views). Full size: 1440 × 900 at device scale 2 (2880 px wide).
//   node scripts/p6v_shots.mjs shot <file.png> --hash page=council [--scroll <css>] [--motion m]
//        [--theme blueprint] [--after <js>] [--wait <js>] [--full]
//   node scripts/p6v_shots.mjs dots [--n 30]        13 test 12: light dot within 100 ms of the call
//   node scripts/p6v_shots.mjs live                 14 tests 4 and 10: new file and STATUS within 1 s
//   node scripts/p6v_shots.mjs fps <view> [--seconds 6]   frame times while the view moves (13 test 18,
//        14 test 17); view: constellation | pipeline | swarm | swarm2000
// Base URL from CORTEX_UI_URL (default http://localhost:5272/).
import { spawn, execFileSync } from 'node:child_process'
import { existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync, mkdirSync } from 'node:fs'
import { tmpdir, loadavg } from 'node:os'
import { join, dirname } from 'node:path'

const args = process.argv.slice(2)
const mode = args[0]
const opt = (k, d) => {
  const i = args.indexOf(`--${k}`)
  return i >= 0 ? args[i + 1] : d
}
const base = process.env.CORTEX_UI_URL ?? 'http://localhost:5272/'
const [W, H] = opt('size', '1440x900').split('x').map(Number)
const scale = Number(opt('scale', '2'))
const sleep = (ms) => new Promise((r) => setTimeout(r, ms))
const profile = mkdtempSync(join(tmpdir(), 'cxp6v-'))
const chrome = spawn(
  '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome',
  ['--headless=new', '--use-angle=metal', '--ignore-gpu-blocklist', '--hide-scrollbars', '--remote-debugging-port=0', `--user-data-dir=${profile}`, `--window-size=${W},${H}`, 'about:blank'],
  { stdio: 'ignore' },
)
const quit = (code) => {
  try {
    chrome.kill('SIGKILL')
  } catch {}
  // Chrome may still write into its profile for a moment after the kill: a leftover temporary
  // folder is no reason to fail a shot
  try {
    rmSync(profile, { recursive: true, force: true })
  } catch {}
  process.exit(code)
}
setTimeout(() => {
  console.error('timeout')
  quit(1)
}, 300_000)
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
/** No text changes between two looks 600 ms apart (no glyph caught mid-scramble). */
const settle = async () => {
  let last = ''
  for (let i = 0; i < 20; i++) {
    const now = await js('document.body.innerText')
    if (now === last) return
    last = now
    await sleep(600)
  }
}
const api = (path, body) =>
  js(`fetch(${JSON.stringify(path)}, { method: 'POST', headers: { 'content-type': 'application/json' }, body: ${JSON.stringify(JSON.stringify(body))} }).then((r) => r.json())`)

const motion = opt('motion', 'full')
const theme = opt('theme', '')
const hash = opt('hash', 'page=council')
await send('Emulation.setDeviceMetricsOverride', { width: W, height: H, deviceScaleFactor: mode === 'shot' ? scale : 1, mobile: false })
await send('Page.navigate', { url: `${base}#static&motion=${motion}${theme ? `&theme=${theme}` : ''}&${hash}` })
if (!(await waitFor('window.__cortexReady === true'))) {
  console.error('page never became ready')
  quit(1)
}
await waitFor('!document.body.innerText.includes("Connecting to the CORTEX")', 20_000)
// the boot has played (sidebar names and the window title are written in by it)
await waitFor('window.__cortexViz?.getState().bootPhase === "done"', 40_000)
// close the lens panel so the view has the window to itself
await js(`window.__cortexViz?.getState().setLens?.({ closed: true })`)

const scrollTo = (sel) =>
  js(`(() => { const el = document.querySelector(${JSON.stringify(sel)}); const body = document.querySelector('[data-page="lab"] [class*="body"]'); if (!el || !body) return false; body.scrollTop = el.getBoundingClientRect().top - body.getBoundingClientRect().top + body.scrollTop - 8; return true })()`)

if (mode === 'shot') {
  const file = args[1]
  const wait = opt('wait', '')
  if (wait !== '' && !(await waitFor(wait, 60_000))) console.error('wait condition not met:', wait)
  const after = opt('after', '')
  if (after !== '') await js(after)
  await sleep(Number(opt('pause', '800')))
  const sel = opt('scroll', '')
  if (sel !== '') await scrollTo(sel)
  await settle()
  await sleep(Number(opt('still', '300')))
  const r = await send('Page.captureScreenshot', { format: 'png' })
  mkdirSync(dirname(file), { recursive: true })
  writeFileSync(file, Buffer.from(r.result.data, 'base64'))
  console.log(file, (await js('document.querySelector("header")?.innerText')) ?? '')
  if (opt('print', '') !== '') console.log(await js(opt('print', '')))
  quit(0)
}

if (mode === 'dots') {
  // 13 test 12: real tool calls of the demo agents through the door code; each dot's first frame
  // against the service's time of the call
  const n = Number(opt('n', '30'))
  await waitFor('document.querySelector(\'[aria-label="Constellation"]\') !== null')
  await sleep(1500)
  const load0 = loadavg()[0]
  await api('/api/p6b/demo', { part: 'calls', count: n })
  await waitFor(`window.__cortexDots().length >= ${n}`, 60_000)
  await sleep(800)
  const d = await js('JSON.stringify(window.__cortexDots())')
  const rows = JSON.parse(d).map((x) => ({ ...x, ms: x.drawn - x.at }))
  const ms = rows.map((x) => x.ms).sort((a, b) => a - b)
  const out = {
    test: 'spec 13 test 12',
    calls: rows.length,
    ms_min: ms[0],
    ms_median: ms[Math.floor(ms.length / 2)],
    ms_p95: ms[Math.floor(ms.length * 0.95)],
    ms_max: ms[ms.length - 1],
    within_100ms: rows.filter((x) => x.ms <= 100).length,
    load_average_1min: [load0, loadavg()[0]],
    rows,
  }
  console.log(JSON.stringify(out, null, 1))
  quit(0)
}

if (mode === 'live') {
  // 14 tests 4 and 10: the next part of the live session is stored (live import); the time until the
  // swarm shows its new file and Agent Ops its new STATUS, as the page sees it
  const load0 = loadavg()[0]
  const first = await api('/api/p6b/demo', { part: 'live', step: 0 })
  await js(`window.__cortexAgents.getState().loadCode(${JSON.stringify(first.session)})`)
  await waitFor('document.querySelector(\'[aria-label="Agent Ops"]\') !== null')
  const results = []
  for (let step = 1; step <= 6; step++) {
    const before = await js(`JSON.stringify({ files: [...document.querySelectorAll('[data-path]')].map((e) => e.getAttribute('data-path')), status: window.__cortexAgents.getState().ops?.metrics.status })`)
    const b = JSON.parse(before)
    const t0 = Date.now()
    const r = await api('/api/p6b/demo', { part: 'live', step })
    const stored = Date.now()
    let fileMs = null
    let statusMs = null
    let newFile = null
    let status = null
    while (Date.now() - stored < 5000 && (fileMs === null || statusMs === null)) {
      const now = JSON.parse(await js(`JSON.stringify({ files: [...document.querySelectorAll('[data-path]')].map((e) => e.getAttribute('data-path')), status: window.__cortexAgents.getState().ops?.metrics.status, tools: window.__cortexAgents.getState().ops?.metrics.tool_calls })`))
      const added = now.files.filter((f) => !b.files.includes(f))
      if (fileMs === null && added.length > 0) {
        fileMs = Date.now() - stored
        newFile = added[0]
      }
      if (statusMs === null && (now.status !== b.status || now.tools !== undefined)) {
        const changed = now.status !== b.status
        if (changed) {
          statusMs = Date.now() - stored
          status = `${b.status} → ${now.status}`
        }
      }
      if (Date.now() - stored > 2500) break
      await sleep(20)
    }
    results.push({ step, added_records: r.added, post_ms: stored - t0, new_file: newFile, new_file_ms: fileMs, status, status_ms: statusMs })
  }
  console.log(JSON.stringify({ test: 'spec 14 tests 4 and 10', load_average_1min: [load0, loadavg()[0]], results }, null, 1))
  quit(0)
}

if (mode === 'fps') {
  const view = args[1]
  const seconds = Number(opt('seconds', '6'))
  const load0 = loadavg()[0]
  if (view === 'swarm2000') {
    // the tab's own session has landed first, so it does not replace the invented one
    await waitFor('window.__cortexAgents.getState().swarm !== null && window.__cortexAgents.getState().ops !== null')
    await sleep(1000)
    // 14 test 17: an invented session of 2,000 files and 20,000 lines, scrubbed from start to end
    await js(`(() => {
      const A = window.__cortexAgents
      const files = [], timeline = [], edges = []
      for (let i = 0; i < 2000; i++) {
        const p = 'src/m' + Math.floor(i / 40) + '/f' + i + '.ts'
        const n = 1 + (i * 7919) % 9
        files.push({ path: p, reads: n, edits: i % 3, creates: 0, deletes: 0, lines_read: n * 4, lines_changed: i % 3, first_at: i * 10, last_at: i * 10 + 5, accesses: n + (i % 3), in_context: i > 1990, marks: [] })
        timeline.push({ at: i * 10, path: p, op: 'read' })
      }
      for (let k = 0; k < 20000; k++) {
        const a = (k * 7919) % 2000, b = (k * 104729 + 13) % 2000
        if (a !== b) edges.push({ from: files[a].path, to: files[b].path, kind: k % 4 === 0 ? 'import' : 'sequence', weight: 2 + (k % 3) })
      }
      A.setState({ swarm: { session: 'stress', agent: 'Stress', project: 'stress', header: 'STRESS / FILE SWARM · 2,000 FILES · 20,000 LINES', started_at: 0, ended_at: 20000, totals: { files: 2000, lines_read: 0, lines_changed: 0, tokens: 0 }, files, edges, timeline, accesses: {} }, until: null })
      return edges.length
    })()`)
  }
  if (view === 'constellation') await api('/api/p6b/demo', { part: 'calls', count: 200 })
  if (view === 'pipeline') {
    await waitFor('window.__cortexAgents.getState().run !== null')
    await js('window.__cortexAgents.getState().playRun(window.__cortexAgents.getState().run.id)')
  }
  await sleep(1500)
  const r = await js(`new Promise((res) => {
    const A = window.__cortexAgents
    const view = ${JSON.stringify(view)}
    const t0 = performance.now()
    const times = []
    let last = t0
    const sw = A.getState().swarm
    const frame = () => {
      const now = performance.now()
      times.push(now - last)
      last = now
      const u = (now - t0) / (${seconds} * 1000)
      if ((view === 'swarm' || view === 'swarm2000') && sw) A.getState().setUntil(sw.started_at + (sw.ended_at - sw.started_at) * Math.min(1, u))
      if (u < 1) requestAnimationFrame(frame)
      else res(times.slice(2))
    }
    requestAnimationFrame(frame)
  })`)
  const t = [...r].sort((a, b) => a - b)
  const mean = r.reduce((a, b) => a + b, 0) / r.length
  console.log(
    JSON.stringify({
      view,
      frames: r.length,
      mean_ms: +mean.toFixed(2),
      fps: +(1000 / mean).toFixed(1),
      p95_ms: +t[Math.floor(t.length * 0.95)].toFixed(2),
      max_ms: +t[t.length - 1].toFixed(2),
      over_20ms: r.filter((x) => x > 20).length,
      cards: await js('document.querySelectorAll("[data-path]").length || Number(document.querySelector("canvas[data-cards]")?.dataset.cards ?? 0)'),
      canvas_draw_ms_mean: await js('(() => { const d = window.__cortexSwarmDrawMs?.() ?? []; return d.length ? +(d.reduce((a, b) => a + b, 0) / d.length).toFixed(1) : null })()'),
      load_average_1min: [load0, loadavg()[0]],
    }),
  )
  quit(0)
}
console.error('usage: p6v_shots.mjs shot|dots|live|fps …')
quit(2)
