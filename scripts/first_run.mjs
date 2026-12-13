// The first run on a fresh invented home, timed (phase 7, D-100): a new record, the onboarding of
// 08 §5.34 clicked through in a headless Chrome (Sources: "Bring it in" on the agents found in the
// invented home · AI mode: No AI · Start), then the Brain until it grows: the canvas reads the record
// again while the first import runs and shows more points. The acceptance: a growing brain in under
// 5 minutes. Nothing touches the real record, the real home or the network; the service, Vite and
// Chrome are started here and ended by their PIDs, the record and the profile are deleted afterwards.
//
//   cargo build -p cortex --features cortex/test-unlock,cortex/dev-identity
//   node scripts/first_run.mjs [--log docs/logs/phase7/first_run_growing_brain.log]
//     [--film out.mp4]   the whole run as a film (real time, a frame every ~100 ms, 30 fps)
//     [--stills dir]     a still at each step (sign-in, recovery key, sources, AI mode, birth, grown)
// CORTEX_FR_DIR moves the record, the invented home and the profile into a neutral folder (pictures
// must not show a checkout path); CARGO_TARGET_DIR is where the debug build is.
import { spawn, execFileSync } from 'node:child_process'
import { cpSync, existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { join, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'

const ROOT = resolve(fileURLToPath(new URL('..', import.meta.url)))
const PORT = Number(process.env.CORTEX_API_PORT ?? 7880)
const VITE = Number(process.env.CORTEX_VITE_PORT ?? 5280)
const DIR = process.env.CORTEX_FR_DIR ?? join(ROOT, 'target')
const HOME = join(DIR, 'fr-home')
// the invented home is not inside the record: the hub would list the record's own folder
const FAKE = process.env.CORTEX_FR_DIR ? join(DIR, 'home') : join(HOME, 'fake-home')
const PROFILE = join(DIR, 'fr-chrome')
const BIN = join(process.env.CARGO_TARGET_DIR ?? join(ROOT, 'target'), 'debug/cortex')
const argAt = (k) => (process.argv.includes(k) ? process.argv[process.argv.indexOf(k) + 1] : null)
const filmOut = argAt('--film')
const stillDir = argAt('--stills')
const LIMIT_S = 300
const logAt = process.argv.includes('--log') ? process.argv[process.argv.indexOf('--log') + 1] : null
const lines = []
const t0 = Date.now()
const secs = () => (Date.now() - t0) / 1000
const log = (s) => {
  const l = `${secs().toFixed(1).padStart(6)} s  ${s}`
  lines.push(l)
  console.log(l)
}
const sleep = (ms) => new Promise((r) => setTimeout(r, ms))
const load = () => {
  try {
    return execFileSync('/usr/sbin/sysctl', ['-n', 'vm.loadavg']).toString().trim()
  } catch {
    return '?'
  }
}

// ------------------------------------------------------------------ a fresh invented home
rmSync(HOME, { recursive: true, force: true })
rmSync(FAKE, { recursive: true, force: true })
const F = join(ROOT, 'crates/cortex-core/tests/fixtures/ingest')
mkdirSync(join(FAKE, '.claude'), { recursive: true })
mkdirSync(join(FAKE, 'Downloads'), { recursive: true })
cpSync(join(F, 'claude_code/projects'), join(FAKE, '.claude/projects'), { recursive: true })
cpSync(join(F, 'codex_cli'), join(FAKE, '.codex'), { recursive: true })
log(`fresh invented home: Claude Code and Codex sessions from the fixtures · load ${load()}`)

const procs = []
const stop = () => {
  for (const p of procs.reverse()) if (p.exitCode === null) p.kill(p.name === 'chrome' ? 'SIGKILL' : 'SIGTERM')
}
process.on('exit', () => {
  stop()
  // Chrome may still write into its profile as it dies
  Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, 600)
  try {
    rmSync(PROFILE, { recursive: true, force: true, maxRetries: 5, retryDelay: 200 })
  } catch {}
  rmSync(HOME, { recursive: true, force: true })
  rmSync(FAKE, { recursive: true, force: true })
  if (frameDir !== null) rmSync(frameDir, { recursive: true, force: true })
})
process.on('SIGINT', () => process.exit(1))

const svc = spawn(BIN, ['daemon', '--port', String(PORT)], {
  env: { ...process.env, CORTEX_HOME: HOME, CORTEX_KEY_SOURCE: 'file', CORTEX_DEV: '1', CORTEX_DISCOVERY_HOME: FAKE },
  stdio: ['ignore', 'ignore', 'ignore'],
})
svc.name = 'service'
procs.push(svc)
// the page server reads the port and the token when it starts: both first, and the service answers
for (let i = 0; i < 300 && !(existsSync(join(HOME, 'api.token')) && existsSync(join(HOME, 'api.port'))); i++) await sleep(100)
for (let i = 0; i < 100; i++) {
  const ok = await fetch(`http://127.0.0.1:${String(PORT)}/api/health`).then((r) => r.ok).catch(() => false)
  if (ok) break
  await sleep(100)
}
log(`service: pid ${String(svc.pid)}, new record on 127.0.0.1:${String(PORT)}`)

// vite.shots.config.ts: the app on its own port, the proxy drops the page's Origin (the service
// checks the token the proxy adds)
const vite = spawn(join(ROOT, 'app/node_modules/.bin/vite'), ['--config', 'vite.shots.config.ts'], {
  cwd: join(ROOT, 'app'),
  env: { ...process.env, CORTEX_DEV_HOME: HOME, CORTEX_SHOTS_PORT: String(VITE) },
  stdio: ['ignore', 'ignore', 'ignore'],
})
vite.name = 'vite'
procs.push(vite)
for (let i = 0; i < 300; i++) {
  const ok = await fetch(`http://localhost:${String(VITE)}/`).then((r) => r.ok).catch(() => false)
  if (ok) break
  await sleep(100)
}
log(`page server: pid ${String(vite.pid)} on localhost:${String(VITE)}`)

// ------------------------------------------------------------------ Chrome
rmSync(PROFILE, { recursive: true, force: true })
mkdirSync(PROFILE, { recursive: true })
const chrome = spawn(
  '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome',
  ['--headless=new', '--use-angle=metal', '--ignore-gpu-blocklist', '--hide-scrollbars', '--remote-debugging-port=0',
    `--user-data-dir=${PROFILE}`, '--window-size=1440,900', '--no-first-run', '--disable-background-networking', 'about:blank'],
  { stdio: 'ignore' },
)
chrome.name = 'chrome'
procs.push(chrome)
let cdpPort = 0
for (let i = 0; i < 100 && !cdpPort; i++) {
  const f = join(PROFILE, 'DevToolsActivePort')
  if (existsSync(f)) cdpPort = Number(readFileSync(f, 'utf8').split('\n')[0])
  else await sleep(100)
}
const target = (await (await fetch(`http://127.0.0.1:${String(cdpPort)}/json/list`)).json()).find((t) => t.type === 'page')
const ws = new WebSocket(target.webSocketDebuggerUrl)
await new Promise((r) => ws.addEventListener('open', r, { once: true }))
let id = 1
const pend = new Map()
const errors = []
ws.addEventListener('message', (e) => {
  const m = JSON.parse(e.data)
  if (m.id && pend.has(m.id)) {
    pend.get(m.id)(m)
    pend.delete(m.id)
  } else if (m.method === 'Runtime.exceptionThrown') errors.push(m.params.exceptionDetails.text)
})
const send = (method, params = {}) =>
  new Promise((r) => {
    const i = id++
    pend.set(i, r)
    ws.send(JSON.stringify({ id: i, method, params }))
  })
const js = async (expr) =>
  (await send('Runtime.evaluate', { expression: expr, awaitPromise: true, returnByValue: true })).result?.result?.value
const waitFor = async (expr, ms) => {
  const start = Date.now()
  while (Date.now() - start < ms) {
    if (await js(`(() => { try { return !!(${expr}) } catch { return false } })()`)) return true
    await sleep(250)
  }
  return false
}
const click = (text) =>
  js(`(() => { const b = [...document.querySelectorAll('button')].find((x) => x.textContent.trim() === ${JSON.stringify(text)} && !x.disabled); if (!b) return false; b.click(); return true })()`)
const clickAll = (text) =>
  js(`(() => { const bs = [...document.querySelectorAll('button')].filter((x) => x.textContent.trim() === ${JSON.stringify(text)} && !x.disabled); bs.forEach((b) => b.click()); return bs.length })()`)
await send('Runtime.enable')
await send('Emulation.setDeviceMetricsOverride', { width: 1440, height: 900, deviceScaleFactor: 1, mobile: false })
await send('Page.navigate', { url: `http://localhost:${String(VITE)}/#startfilm=off&page=onboarding` })
log(`chrome: pid ${String(chrome.pid)}, invented profile, window 1440 × 900`)

// ------------------------------------------------------------------ film and stills (agent S)
let frameDir = null
const frames = []
let filming = filmOut !== null
if (filming) {
  frameDir = join(DIR, 'fr-frames')
  rmSync(frameDir, { recursive: true, force: true })
  mkdirSync(frameDir, { recursive: true })
  void (async () => {
    while (filming) {
      const at = Date.now()
      const r = await send('Page.captureScreenshot', { format: 'jpeg', quality: 90 })
      if (r.result?.data) {
        const f = join(frameDir, `f-${String(frames.length).padStart(5, '0')}.jpg`)
        writeFileSync(f, Buffer.from(r.result.data, 'base64'))
        frames.push({ f, at })
      }
      const rest = 100 - (Date.now() - at)
      if (rest > 0) await sleep(rest)
    }
  })()
}
const still = async (name) => {
  if (stillDir === null) return
  mkdirSync(stillDir, { recursive: true })
  const { settle } = await import('./lib/settle.mjs')
  await settle(js, { timeoutMs: 15_000 }).catch((e) => log(`still ${name}: ${String(e)}`))
  const r = await send('Page.captureScreenshot', { format: 'png' })
  writeFileSync(join(stillDir, `${name}.png`), Buffer.from(r.result.data, 'base64'))
  log(`still: ${name}.png`)
}
const endFilm = async () => {
  if (!filming) return
  filming = false
  await sleep(300)
  // real time: each frame stands as long as it stood on the screen
  const list = frames.map((x, i) => `file '${x.f}'\nduration ${(((frames[i + 1]?.at ?? x.at + 100) - x.at) / 1000).toFixed(3)}`).join('\n')
  writeFileSync(join(frameDir, 'list.txt'), `${list}\nfile '${frames[frames.length - 1].f}'\n`)
  mkdirSync(join(filmOut, '..'), { recursive: true })
  execFileSync('ffmpeg', ['-loglevel', 'error', '-y', '-f', 'concat', '-safe', '0', '-i', join(frameDir, 'list.txt'),
    '-vf', 'fps=30,format=yuv420p', '-c:v', 'libx264', '-crf', '20', filmOut])
  log(`film: ${String(frames.length)} frames over ${((frames[frames.length - 1].at - frames[0].at) / 1000).toFixed(1)} s → ${filmOut.split('/').pop()}`)
}

// ------------------------------------------------------------------ the sign-in a new record asks for
// (spec 21 §5): an invented name and a password made up for this run only, never shown
const fill = (expr) => js(`(() => {
  const set = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set
  const ins = [...document.querySelectorAll('input')].filter((i) => i.offsetParent !== null)
  const vals = ${expr}
  ins.forEach((i, k) => { if (vals[k] === undefined) return; set.call(i, vals[k]); i.dispatchEvent(new Event('input', { bubbles: true })) })
  return ins.length
})()`)
if (await waitFor("document.body.innerText.includes('Create your cortex')", 60_000)) {
  const pass = `fr-${Math.random().toString(36).slice(2)}-${String(Date.now())}`
  await fill(JSON.stringify(['invented-user', pass, pass]))
  await still('1-sign-in')
  await click('Create')
  log('sign-in created: an invented name, a password made up for this run')
  for (let i = 0; i < 20; i++) {
    if (await js("document.body.innerText.includes('The earlier your record runs')")) break
    // further first-start screens (a recovery key to note, Touch ID later): go on
    if (await js("/recovery key/i.test(document.body.innerText)")) await still('2-recovery-key')
    for (const t of ['I saved it', 'I have noted it', 'Continue', 'Not now', 'Later', 'Skip', 'Done', 'Open cortex']) {
      if (await click(t)) {
        log(`first start: “${t}”`)
        break
      }
    }
    await sleep(1500)
  }
}

// ------------------------------------------------------------------ the onboarding
if (!(await waitFor("document.body.innerText.includes('The earlier your record runs')", 90_000))) {
  log(`the onboarding did not open; the page says: ${String(await js('document.body.innerText.slice(0, 400)'))}`)
  process.exit(1)
}
log('onboarding open: “The earlier your record runs, the more you can prove.”')
await waitFor("[...document.querySelectorAll('button')].some((b) => b.textContent.trim() === 'Bring it in')", 30_000)
await still('3-onboarding-sources')
const brought = await clickAll('Bring it in')
log(`step 1 Sources: “Bring it in” on ${String(brought)} found source(s)`)
if (brought === 0) {
  log(`nothing to bring in; the step says: ${String(await js("document.querySelector('main, body').innerText.slice(0, 600)"))}`)
  process.exit(1)
}
await sleep(800)
await click('Next')
await waitFor("document.body.innerText.includes('No AI')", 10_000)
await js(`(() => { const r = [...document.querySelectorAll('[role=radio], button, label')].find((x) => x.textContent.trim().startsWith('No AI')); r?.click(); return !!r })()`)
await sleep(400)
await still('4-onboarding-ai-mode')
await click('Next')
await waitFor("[...document.querySelectorAll('button')].some((b) => b.textContent.trim() === 'Start')", 15_000)
await still('5-onboarding-start')
log('step 2 AI mode: No AI')
await waitFor("[...document.querySelectorAll('button')].some((b) => b.textContent.trim() === 'Start')", 15_000)
await click('Start')
const started = secs()
log('step 3: Start → the Brain')
// --shots <dir>: throwaway frames of the birth for a quick look (not proofs)
const shotDir = process.argv.includes('--shots') ? process.argv[process.argv.indexOf('--shots') + 1] : stillDir
if (shotDir !== null) {
  mkdirSync(shotDir, { recursive: true })
  for (const at of [1.5, 4, 7, 11]) {
    while (secs() - started < at) await sleep(50)
    if (stillDir !== null) await still(`6-birth-${String(at)}s`)
    else {
      const shot = await send('Page.captureScreenshot', { format: 'png' })
      writeFileSync(join(shotDir, `6-birth-${String(at)}s.png`), Buffer.from(shot.result.data, 'base64'))
    }
  }
}

// ------------------------------------------------------------------ the brain grows
let firstPoints = null
let grown = null
while (secs() - started < LIMIT_S) {
  const g = await js('JSON.stringify(window.__cortexOnboarding?.getState().growth ?? [])')
  const growth = JSON.parse(g ?? '[]')
  const withPoints = growth.filter((x) => x.points > 0)
  if (firstPoints === null && withPoints.length > 0) {
    firstPoints = withPoints[0]
    log(`first points on the canvas: ${String(firstPoints.points)} points (anatomy nodes and entries) for ${String(firstPoints.records)} entries (${String(firstPoints.s)} s after Start) · birth plays · load ${load()}`)
  }
  const more = withPoints.find((x) => firstPoints !== null && x.points > firstPoints.points)
  if (more) {
    grown = more
    log(`the brain grew: ${String(more.points)} points for ${String(more.records)} entries (${String(more.s)} s after Start) · load ${load()}`)
    break
  }
  const st = await fetch(`http://127.0.0.1:${String(PORT)}/api/status`, {
    headers: { 'x-cortex-token': readFileSync(join(HOME, 'api.token'), 'utf8').trim() },
  })
    .then((r) => r.json())
    .catch(() => null)
  if (st !== null && (st.jobs ?? []).length === 0 && firstPoints !== null && secs() - started > 20) {
    // the import ended within one reading: the whole record arrived at once
    grown = firstPoints
    log(`the import ended before a second reading: the brain was born whole (${String(firstPoints.points)} points)`)
    break
  }
  await sleep(1000)
}
if (stillDir !== null) {
  // the brain as it stands once it grew, then the hub with what came in
  await sleep(2500)
  await waitFor("!document.body.innerText.includes('Connecting to the CORTEX')", 20_000)
  await still('7-brain-grown')
  if (process.env.CORTEX_FR_PROBE)
    log(`probe: ${String(await js(`(async () => { const t0 = performance.now(); const raf = await Promise.race([new Promise((r) => requestAnimationFrame(() => r('raf ok'))), new Promise((r) => setTimeout(() => r('raf stalled'), 1000))]); const nav = [...document.querySelectorAll('[data-boot-scramble]')].map((e) => e.getAttribute('data-boot-scramble') + ':' + JSON.stringify(e.innerText.slice(0, 60))); return JSON.stringify({ vis: document.visibilityState, raf, settle: window.__cortexSettle?.(), nav, dt: performance.now() - t0 }) })()`))}`)
}
const total = secs()
const birth = await js("document.body.innerText.includes('Living files are loading.')")
log(`canvas line “Living files are loading.”: ${birth ? 'shown' : 'gone (the import ended)'}`)
await endFilm()
if (errors.length > 0) log(`console errors: ${errors.slice(0, 5).join(' | ')}`)
else log('console errors: none')
const ok = grown !== null && total < LIMIT_S
log(`${ok ? 'PASS' : 'FAIL'}: from a fresh home to the brain on screen (born whole or growing, as logged above) in ${total.toFixed(1)} s (limit ${String(LIMIT_S)} s) · load ${load()}`)
if (logAt !== null) {
  mkdirSync(join(ROOT, logAt, '..'), { recursive: true })
  writeFileSync(join(ROOT, logAt), `# node scripts/first_run.mjs (${new Date().toISOString()})\n${lines.join('\n')}\n`)
}
process.exit(ok ? 0 : 1)
