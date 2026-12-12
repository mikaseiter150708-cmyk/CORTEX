#!/usr/bin/env node
// Phase-7 pictures of the Chrome extension (agent S) on the one demo record (scripts/p7_one_record.sh):
// a headless Chrome with an invented profile (started here, ended by its PID) loads `extension/`
// unpacked; the popup (its own page, opened as a tab: headless Chrome has no toolbar) asks for a
// pairing code; the app (Settings → Sources, the same Chrome) shows one; the popup pairs with it and
// saves an invented page of a local web server (127.0.0.1); the Reader shows the saved page.
// In the popup tab `chrome.tabs.query` names the invented page as the active tab (the toolbar popup
// would see it so); pairing, saving and every text the popup shows are the extension's own.
//
//   CORTEX_DEMO_HOME=/tmp/cxs/rec CORTEX_UI_URL=http://localhost:5283/ node scripts/p7_ext_shots.mjs [--out dir]
import { spawn } from 'node:child_process'
import { createServer } from 'node:http'
import { mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { join, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'
import { settle } from './lib/settle.mjs'

const ROOT = resolve(fileURLToPath(new URL('..', import.meta.url)))
const args = process.argv.slice(2)
const opt = (k, d) => (args.includes(`--${k}`) ? args[args.indexOf(`--${k}`) + 1] : d)
const home = process.env.CORTEX_DEMO_HOME ?? '/tmp/cxs/rec'
const base = process.env.CORTEX_UI_URL ?? 'http://localhost:5283/'
const out = opt('out', 'docs/screenshots/phase7/extension')
const PROFILE = join(home, '..', 'ext-chrome')
const EXT = join(ROOT, 'extension')
const port = Number(readFileSync(join(home, 'api.port'), 'utf8').trim())
const sleep = (ms) => new Promise((r) => setTimeout(r, ms))
mkdirSync(out, { recursive: true })

const PAGE = `<!doctype html><html><head><title>Field notes on tide gauges</title>
<style>body{font:17px/1.6 Georgia,serif;max-width:720px;margin:48px auto;color:#222}</style></head><body><article>
<h1>Field notes on tide gauges</h1>
<p>The harbour gauge of the invented port of Kelda reads the water every ten minutes.</p>
<p>Spring tides arrive about two days after the full moon, when the gauge shows the widest range.</p>
<p>A gauge that drifts is checked against the old brass staff by the pier, once a month.</p>
</article></body></html>`
const web = createServer((_, res) => {
  res.writeHead(200, { 'content-type': 'text/html; charset=utf-8' })
  res.end(PAGE)
})
await new Promise((r) => web.listen(0, '127.0.0.1', r))
const pageUrl = `http://127.0.0.1:${String(web.address().port)}/field-notes`

rmSync(PROFILE, { recursive: true, force: true })
mkdirSync(PROFILE, { recursive: true })
const chrome = spawn(
  '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome',
  ['--headless=new', '--remote-debugging-pipe', '--enable-unsafe-extension-debugging', '--use-angle=metal',
    '--ignore-gpu-blocklist', '--hide-scrollbars', `--user-data-dir=${PROFILE}`, '--no-first-run',
    '--no-default-browser-check', '--disable-sync', '--disable-background-networking', '--disable-component-update',
    '--window-size=1440,900', 'about:blank'],
  { stdio: ['ignore', 'ignore', 'ignore', 'pipe', 'pipe'] },
)
const quit = (code) => {
  if (chrome.exitCode === null) chrome.kill('SIGKILL')
  web.close()
  Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, 500)
  rmSync(PROFILE, { recursive: true, force: true, maxRetries: 5, retryDelay: 200 })
  process.exit(code)
}
setTimeout(() => {
  console.error('timeout')
  quit(1)
}, 600_000)
const pipeOut = chrome.stdio[3]
const pipeIn = chrome.stdio[4]
let nextId = 1
const waiting = new Map()
let buf = Buffer.alloc(0)
pipeIn.on('data', (d) => {
  buf = Buffer.concat([buf, d])
  let i
  while ((i = buf.indexOf(0)) >= 0) {
    const msg = JSON.parse(buf.subarray(0, i).toString('utf8'))
    buf = buf.subarray(i + 1)
    if (msg.id !== undefined && waiting.has(msg.id)) {
      const w = waiting.get(msg.id)
      waiting.delete(msg.id)
      if (msg.error) w.reject(new Error(`${w.method}: ${msg.error.message}`))
      else w.resolve(msg.result)
    }
  }
})
const cdp = (method, params = {}, sessionId) =>
  new Promise((ok, no) => {
    const id = nextId++
    waiting.set(id, { resolve: ok, reject: no, method })
    pipeOut.write(JSON.stringify({ id, method, params, ...(sessionId ? { sessionId } : {}) }) + '\0')
  })
const evalIn = async (session, expr) => {
  const r = await cdp('Runtime.evaluate', { expression: expr, awaitPromise: true, returnByValue: true }, session)
  if (r.exceptionDetails) throw new Error(JSON.stringify(r.exceptionDetails).slice(0, 400))
  return r.result.value
}
const waitIn = async (session, expr, ms = 60_000) => {
  const t0 = Date.now()
  while (Date.now() - t0 < ms) {
    if (await evalIn(session, `(() => { try { return !!(${expr}) } catch { return false } })()`)) return true
    await sleep(150)
  }
  return false
}
const shot = async (session, name, settleIt = true) => {
  if (settleIt) await settle((e) => evalIn(session, e), { timeoutMs: 15_000 })
  const r = await cdp('Page.captureScreenshot', { format: 'png' }, session)
  const f = join(out, `${name}.png`)
  writeFileSync(f, Buffer.from(r.data, 'base64'))
  console.log(f)
}
const open = async (url) => {
  const { targetId } = await cdp('Target.createTarget', { url })
  const { sessionId } = await cdp('Target.attachToTarget', { targetId, flatten: true })
  await cdp('Runtime.enable', {}, sessionId)
  return sessionId
}

const { id: extId } = await cdp('Extensions.loadUnpacked', { path: EXT })
console.log('extension loaded unpacked, id', extId)

// the invented page first: it is the tab the popup acts on
const pageTab = await open(pageUrl)
await sleep(600)
const pageTabId = await (async () => {
  const { targetInfos } = await cdp('Target.getTargets')
  return targetInfos.find((t) => t.url === pageUrl)?.targetId
})()
void pageTabId

// the popup page at its own width (260 px), drawn at device scale 5.6 (1456 px wide)
const pop = await open(`chrome-extension://${extId}/popup.html`)
await cdp('Emulation.setDeviceMetricsOverride', { width: 284, height: 300, deviceScaleFactor: 5.2, mobile: false }, pop)
await waitIn(pop, `!document.getElementById('pair').hidden`, 10_000)
// the toolbar popup sees the page's tab as the active one
await evalIn(pop, `(() => { const q = chrome.tabs.query.bind(chrome.tabs); chrome.tabs.query = async (o) => (o && o.active) ? (await q({})).filter((t) => t.url === ${JSON.stringify(pageUrl)}) : q(o); return true })()`)
await shot(pop, 'popup-not-paired', false)

// the app: Settings → Sources → Show a pairing code
const app = await open(`${base}?shot=ext#static&motion=off&startfilm=off&page=settings&part=sources`)
await cdp('Emulation.setDeviceMetricsOverride', { width: 1440, height: 900, deviceScaleFactor: 2, mobile: false }, app)
await waitIn(app, 'window.__cortexReady === true', 90_000)
await waitIn(app, `[...document.querySelectorAll('button')].some((b) => b.textContent.trim() === 'Show a pairing code')`, 60_000)
await evalIn(app, `(() => { const b = [...document.querySelectorAll('button')].find((x) => x.textContent.trim() === 'Show a pairing code'); b.scrollIntoView({ block: 'center' }); b.click(); return true })()`)
await waitIn(app, `document.querySelector('[aria-label="Pairing code"]') !== null`, 20_000)
await evalIn(app, `document.querySelector('[aria-label="Pairing code"]').scrollIntoView({ block: 'center' }); true`)
await sleep(500)
await shot(app, 'app-pairing-code')
const code = await evalIn(app, `/Pairing code (\\d{6})/.exec(document.querySelector('[aria-label="Pairing code"]').textContent)[1]`)

// the popup pairs with that code (typed in, "Pair" clicked)
await evalIn(pop, `(() => { const c = document.getElementById('code'); c.value = ${JSON.stringify(code)}; document.getElementById('port').value = '${String(port)}'; document.getElementById('doPair').click(); return true })()`)
await waitIn(pop, `!document.getElementById('paired').hidden && document.getElementById('said').textContent !== ''`, 20_000)
await shot(pop, 'popup-paired', false)
console.log('popup says:', await evalIn(pop, `document.getElementById('said').textContent`))

// "Save this page"
await evalIn(pop, `document.getElementById('save').click(); true`)
await waitIn(pop, `/saved|Saved/.test(document.getElementById('said').textContent)`, 30_000)
await shot(pop, 'popup-saved', false)
console.log('popup says:', await evalIn(pop, `document.getElementById('said').textContent`))

// the Reader holds the page
await cdp('Page.navigate', { url: `${base}?shot=ext2#static&motion=off&startfilm=off&page=reader` }, app)
await sleep(600)
await waitIn(app, 'window.__cortexReady === true && !!window.__cortexReader', 90_000)
await waitIn(app, `window.__cortexReader.getState().items.some((i) => i.title.startsWith('Field notes on tide gauges'))`, 30_000)
await evalIn(app, `(() => { const R = window.__cortexReader.getState(); const it = R.items.find((i) => i.title.startsWith('Field notes on tide gauges')); return R.open(it.id) })()`)
await waitIn(app, `window.__cortexReader.getState().article?.item.title.startsWith('Field notes')`, 30_000)
await sleep(800)
await shot(app, 'reader-saved-page')
// the app's row in "What can leave this Mac"
await cdp('Page.navigate', { url: `${base}?shot=ext3#static&motion=off&startfilm=off&page=settings&part=what can leave this mac` }, app)
await sleep(600)
await waitIn(app, `document.body.innerText.includes('Chrome extension')`, 60_000)
await evalIn(app, `(() => { const el = [...document.querySelectorAll('*')].find((x) => x.children.length === 0 && x.textContent.trim().startsWith('Chrome extension')); el?.scrollIntoView({ block: 'center' }); return !!el })()`)
await sleep(600)
await shot(app, 'leave-row-extension')
void pageTab
quit(0)
