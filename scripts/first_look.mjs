// What a first-time buyer sees in the first minutes (D-119, D-120): a fresh invented home with an
// invented Claude Code (the fixtures, as the release DoD run uses), a new record, the onboarding
// clicked through in a headless Chrome (Bring it in · No AI · Start), then a still of each place the
// release polish touched: the brain while it is born and once it stands (lens put away, then open),
// Numbers, Files → Sources, Settings → Advanced (read from outside the app window), Pulse on the wall.
// `--empty` instead starts without a source: the app on a record with 0 entries.
// The front end is a production build of this checkout, as the release window holds it.
// Nothing touches the real record, the real home or the network; the service, Vite and Chrome are
// started here and ended by their PIDs; the folder is deleted afterwards.
//
//   cargo build -p cortex --features cortex/test-unlock,cortex/dev-identity
//   node scripts/first_look.mjs --out <dir> [--empty] [--log file]
// CORTEX_FL_DIR: the neutral folder (default /tmp/cxfl); CORTEX_API_PORT / CORTEX_VITE_PORT: ports.
import { spawn, execFileSync } from 'node:child_process'
import { cpSync, existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { join, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'
import { settle } from './lib/settle.mjs'

const ROOT = resolve(fileURLToPath(new URL('..', import.meta.url)))
const PORT = Number(process.env.CORTEX_API_PORT ?? 7892)
const VITE = Number(process.env.CORTEX_VITE_PORT ?? 5292)
const DIR = process.env.CORTEX_FL_DIR ?? '/tmp/cxfl'
const HOME = join(DIR, 'rec')
const FAKE = join(DIR, 'home')
const PROFILE = join(DIR, 'chrome')
// CORTEX_FL_APP: another front end folder to build (an earlier commit's `app`, for a before/after pair)
const APP = process.env.CORTEX_FL_APP ?? join(ROOT, 'app')
const BIN = join(process.env.CARGO_TARGET_DIR ?? join(ROOT, 'target'), 'debug/cortex')
const argAt = (k) => (process.argv.includes(k) ? process.argv[process.argv.indexOf(k) + 1] : null)
const OUT = argAt('--out')
const EMPTY = process.argv.includes('--empty')
const LOG = argAt('--log')
if (OUT === null) {
  console.error('usage: first_look.mjs --out <dir> [--empty] [--log file]')
  process.exit(2)
}
const lines = []
const t0 = Date.now()
const load = () => {
  try {
    return execFileSync('/usr/sbin/sysctl', ['-n', 'vm.loadavg']).toString().trim()
  } catch {
    return '?'
  }
}
const log = (s) => {
  const l = `${((Date.now() - t0) / 1000).toFixed(1).padStart(6)} s  ${s}`
  lines.push(l)
  console.log(l)
}
const sleep = (ms) => new Promise((r) => setTimeout(r, ms))

rmSync(DIR, { recursive: true, force: true })
mkdirSync(join(FAKE, '.claude'), { recursive: true })
mkdirSync(HOME, { recursive: true })
if (!EMPTY)
  cpSync(join(ROOT, 'crates/cortex-core/tests/fixtures/ingest/claude_code/projects'), join(FAKE, '.claude/projects'), {
    recursive: true,
  })
log(`fresh invented home (${EMPTY ? 'no source' : 'an invented Claude Code, the fixtures'}) · load ${load()}`)

const procs = []
const stop = () => {
  for (const p of procs.reverse()) if (p.exitCode === null) p.kill(p.name === 'chrome' ? 'SIGKILL' : 'SIGTERM')
}
process.on('exit', () => {
  stop()
  Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, 600)
  try {
    rmSync(DIR, { recursive: true, force: true, maxRetries: 5, retryDelay: 200 })
  } catch {}
})
process.on('SIGINT', () => process.exit(1))
process.on('SIGTERM', () => process.exit(1))

const svc = spawn(BIN, ['daemon', '--port', String(PORT)], {
  env: { ...process.env, CORTEX_HOME: HOME, CORTEX_KEY_SOURCE: 'file', CORTEX_DEV: '1', CORTEX_DISCOVERY_HOME: FAKE },
  stdio: ['ignore', 'ignore', 'ignore'],
})
svc.name = 'service'
procs.push(svc)
for (let i = 0; i < 300 && !(existsSync(join(HOME, 'api.token')) && existsSync(join(HOME, 'api.port'))); i++) await sleep(100)
for (let i = 0; i < 100; i++) {
  if (await fetch(`http://127.0.0.1:${String(PORT)}/api/health`).then((r) => r.ok).catch(() => false)) break
  await sleep(100)
}
log(`service: new record on 127.0.0.1:${String(PORT)}`)
// the front end as the release window holds it: a production build (no development-only words), served
// by Vite's preview server with the shots proxy (the service checks the token the proxy adds)
execFileSync(join(ROOT, 'app/node_modules/.bin/vite'), ['build', '--outDir', join(DIR, 'dist'), '--emptyOutDir', '--logLevel', 'error'], {
  cwd: APP,
  stdio: ['ignore', 'ignore', 'inherit'],
})
log('front end: a production build')
const vite = spawn(join(ROOT, 'app/node_modules/.bin/vite'), ['preview', '--config', 'vite.shots.config.ts', '--outDir', join(DIR, 'dist'), '--port', String(VITE), '--strictPort'], {
  cwd: APP,
  env: { ...process.env, CORTEX_DEV_HOME: HOME, CORTEX_SHOTS_PORT: String(VITE) },
  stdio: ['ignore', 'ignore', 'ignore'],
})
vite.name = 'vite'
procs.push(vite)
for (let i = 0; i < 300; i++) {
  if (await fetch(`http://localhost:${String(VITE)}/`).then((r) => r.ok).catch(() => false)) break
  await sleep(100)
}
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
    await sleep(200)
  }
  return false
}
const click = (text) =>
  js(`(() => { const b = [...document.querySelectorAll('button')].find((x) => x.textContent.trim() === ${JSON.stringify(text)} && !x.disabled); if (!b) return false; b.click(); return true })()`)
const clickAll = (text) =>
  js(`(() => { const bs = [...document.querySelectorAll('button')].filter((x) => x.textContent.trim() === ${JSON.stringify(text)} && !x.disabled); bs.forEach((b) => b.click()); return bs.length })()`)
const fill = (vals) =>
  js(`(() => {
  const set = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set
  const ins = [...document.querySelectorAll('input')].filter((i) => i.offsetParent !== null)
  const vals = ${JSON.stringify(vals)}
  ins.forEach((i, k) => { if (vals[k] === undefined) return; set.call(i, vals[k]); i.dispatchEvent(new Event('input', { bubbles: true })) })
  return ins.length
})()`)
const head = () => js("document.querySelector('[class*=canvasStatus]')?.innerText.replace(/\\s+/g, ' ').trim() ?? ''")
mkdirSync(OUT, { recursive: true })
const still = async (name, { quiet = false } = {}) => {
  if (!quiet) await settle(js, { timeoutMs: 15_000 }).catch((e) => log(`still ${name}: ${String(e)}`))
  const r = await send('Page.captureScreenshot', { format: 'png' })
  writeFileSync(join(OUT, `${name}.png`), Buffer.from(r.result.data, 'base64'))
  log(`still ${name}.png · head: “${String(await head())}”`)
}
await send('Runtime.enable')
await send('Emulation.setDeviceMetricsOverride', { width: 1440, height: 900, deviceScaleFactor: 2, mobile: false })
await send('Page.navigate', { url: `http://localhost:${String(VITE)}/#startfilm=off&page=onboarding` })

// the sign-in a new record asks for: an invented name, a password made up for this run only
const pass = `fl-${Math.random().toString(36).slice(2)}-${String(Date.now())}`
if (!(await waitFor("document.body.innerText.includes('Create your cortex')", 60_000))) {
  log(`no sign-in: ${String(await js('document.body.innerText.slice(0, 300)'))}`)
  process.exit(1)
}
await fill(['invented-user', pass, pass])
await click('Create')
for (let i = 0; i < 20; i++) {
  if (await js("document.body.innerText.includes('The earlier your record runs')")) break
  for (const t of ['I saved it', 'Continue', 'Not now', 'Skip', 'Done']) if (await click(t)) break
  await sleep(1500)
}
await waitFor("document.body.innerText.includes('The earlier your record runs')", 90_000)
if (!EMPTY) {
  await waitFor("[...document.querySelectorAll('button')].some((b) => b.textContent.trim() === 'Bring it in')", 30_000)
  log(`onboarding: “Bring it in” on ${String(await clickAll('Bring it in'))} source(s)`)
  await sleep(800)
}
await click('Next')
await waitFor("document.body.innerText.includes('No AI')", 10_000)
// AI mode: No AI, then Next — again until the Start step stands (a click can land before the step)
for (let i = 0; i < 20; i++) {
  if (await js("[...document.querySelectorAll('button')].some((b) => b.textContent.trim() === 'Start')")) break
  await js(`(() => { const r = [...document.querySelectorAll('[role=radio], button, label')].find((x) => x.textContent.trim().startsWith('No AI')); r?.click(); return !!r })()`)
  await sleep(500)
  // "Next" once No AI is chosen; "Later" (no AI now, the built-in one later) when the step kept it
  if (!(await click('Next'))) await click('Later')
  await sleep(1000)
}
await click('Start')
const started = Date.now()
log('onboarding: No AI · Start → the Brain')

if (EMPTY) {
  await sleep(6000)
  await still('empty-first-start')
} else {
  // the moment after Start: the head says what the canvas does while the brain is held for its birth
  await waitFor("(document.querySelector('[class*=canvasStatus]')?.innerText ?? '').trim() !== ''", 20_000)
  await still('brain-born', { quiet: true })
  log(`  ${((Date.now() - started) / 1000).toFixed(1)} s after Start`)
  await sleep(14_000)
  await still('brain')
  if (await js("(() => { const b = document.querySelector('[aria-label=\"Open lens\"]'); b?.click(); return !!b })()")) {
    await sleep(1500)
    await still('brain-lens-open')
  }
  log(`  lens: ${String(await js("document.querySelector('[aria-label=lens]')?.innerText.replace(/\\s+/g, ' ').slice(0, 400) ?? 'put away'"))}`)
  log(`  brain labels: ${String(await js("[...document.querySelectorAll('[class*=label] em')].map((e) => e.parentElement.innerText.replace(/\\s+/g, ' ')).join(' | ')"))}`)
  await click('Numbers')
  await sleep(4000)
  await still('numbers')
  log(`  numbers: ${String(await js("document.body.innerText.match(/\\d+ in all[^\\n]*/)?.[0] ?? ''"))}`)
  await click('Files')
  await sleep(1500)
  await click('Sources')
  await sleep(4000)
  await still('sources')
  log(`  build words on Sources: ${String(await js("(document.body.innerText.match(/NOT BUILT YET|demo places|Later phase|LATER/g) ?? []).join(', ') || 'none'"))}`)
  await js("window.dispatchEvent(new KeyboardEvent('keydown', { key: ',', metaKey: true }))")
  await sleep(1500)
  await click('Advanced')
  await sleep(5000)
  await still('settings-advanced')
  log(`  advanced: ${String(await js("document.querySelector('[class*=nowText]')?.innerText.replace(/\\s+/g, ' ') ?? ''"))}`)
  await click('Pulse')
  await sleep(3000)
  await click('Wall')
  await sleep(4000)
  await still('pulse-wall')
  await click('Leave wall')
}
log(`console errors: ${errors.length === 0 ? 'none' : errors.slice(0, 5).join(' | ')} · load ${load()}`)
if (LOG !== null) writeFileSync(LOG, `# node scripts/first_look.mjs ${EMPTY ? '--empty ' : ''}(${new Date().toISOString()})\n${lines.join('\n')}\n`)
process.exit(0)
