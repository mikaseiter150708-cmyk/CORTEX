// The Chrome extension in a real Chrome (04 §15.30, 07 §7, D-100): a headless Chrome with an invented
// profile loads `extension/` unpacked, pairs with a debug service on an invented record, saves one
// page of a local invented web server into the record, and every request the extension makes goes
// to 127.0.0.1:<service port> — nothing to any other host. Chrome and the service are started here
// and ended by their own PIDs; the profile and the record are deleted afterwards.
//
//   cargo build -p cortex --features cortex/test-unlock,cortex/dev-identity
//   node scripts/ext_test.mjs [--log docs/logs/phase7/spec04_15-30_chrome_extension.log]
import { spawn } from 'node:child_process'
import { createServer } from 'node:http'
import { existsSync, mkdirSync, readFileSync, readdirSync, rmSync, writeFileSync } from 'node:fs'
import { join, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'

const ROOT = resolve(fileURLToPath(new URL('..', import.meta.url)))
const PORT = Number(process.env.CORTEX_API_PORT ?? 7880)
const HOME = join(ROOT, 'target/ext-home')
const PROFILE = join(ROOT, 'target/ext-chrome')
const EXT = join(ROOT, 'extension')
const logAt = process.argv.includes('--log') ? process.argv[process.argv.indexOf('--log') + 1] : null
const lines = []
const t0 = Date.now()
const log = (s) => {
  const l = `${((Date.now() - t0) / 1000).toFixed(2).padStart(7)} s  ${s}`
  lines.push(l)
  console.log(l)
}
const sleep = (ms) => new Promise((r) => setTimeout(r, ms))

// ------------------------------------------------------------------ the static checks first
const manifest = JSON.parse(readFileSync(join(EXT, 'manifest.json'), 'utf8'))
const hosts = manifest.host_permissions
if (manifest.manifest_version !== 3) throw new Error('not Manifest V3')
if (JSON.stringify(hosts) !== JSON.stringify(['http://127.0.0.1/*'])) throw new Error(`host_permissions ${hosts}`)
const js = []
const walk = (d) => {
  for (const f of readdirSync(d, { withFileTypes: true })) {
    const p = join(d, f.name)
    if (f.isDirectory()) walk(p)
    else if (f.name.endsWith('.js')) js.push(p)
  }
}
walk(EXT)
for (const f of js) {
  const text = readFileSync(f, 'utf8')
  for (const m of text.matchAll(/https?:\/\/[^\s'"`)]+/g)) {
    if (!m[0].startsWith('http://127.0.0.1:') && !/^https:\/\/(chatgpt\.com|gemini\.google\.com)\/\*$/.test(m[0]))
      throw new Error(`${f}: a request to another host: ${m[0]}`)
  }
}
log(`static: Manifest V${String(manifest.manifest_version)}, host_permissions ${JSON.stringify(hosts)}, ${String(js.length)} scripts name no other host`)

// ------------------------------------------------------------------ the service
rmSync(HOME, { recursive: true, force: true })
mkdirSync(join(HOME, 'fake-home'), { recursive: true })
const svc = spawn(join(ROOT, 'target/debug/cortex'), ['daemon', '--port', String(PORT)], {
  env: {
    ...process.env,
    CORTEX_HOME: HOME,
    CORTEX_KEY_SOURCE: 'file',
    CORTEX_DEV: '1',
    CORTEX_DISCOVERY_HOME: join(HOME, 'fake-home'),
  },
  stdio: ['ignore', 'ignore', 'ignore'],
})
let chrome = null
let web = null
const stop = () => {
  if (chrome !== null && chrome.exitCode === null) chrome.kill('SIGKILL')
  if (svc.exitCode === null) svc.kill('SIGTERM')
  web?.close()
}
process.on('exit', () => {
  stop()
  // a failed run leaves nothing behind either (Chrome may still write as it dies: best effort)
  rmSync(PROFILE, { recursive: true, force: true })
  rmSync(HOME, { recursive: true, force: true })
})
const tokenFile = join(HOME, 'api.token')
for (let i = 0; i < 200 && !existsSync(tokenFile); i++) await sleep(100)
const token = readFileSync(tokenFile, 'utf8').trim()
const api = async (method, path, body) => {
  const r = await fetch(`http://127.0.0.1:${String(PORT)}${path}`, {
    method,
    headers: { 'x-cortex-token': token, 'content-type': 'application/json' },
    ...(body === undefined ? {} : { body: JSON.stringify(body) }),
  })
  return { status: r.status, body: await r.json().catch(() => null) }
}
for (let i = 0; i < 100; i++) {
  if ((await api('GET', '/api/health').catch(() => ({ status: 0 }))).status === 200) break
  await sleep(100)
}
log(`service: pid ${String(svc.pid)} on 127.0.0.1:${String(PORT)}, invented record`)

// ------------------------------------------------------------------ an invented page to save
const PAGE = `<!doctype html><html><head><title>Field notes on tide gauges</title></head><body><article>
<h1>Field notes on tide gauges</h1>
<p>The harbour gauge of the invented port of Kelda reads the water every ten minutes.</p>
<p>Spring tides arrive about two days after the full moon, when the gauge shows the widest range.</p>
</article></body></html>`
web = createServer((_, res) => {
  res.writeHead(200, { 'content-type': 'text/html; charset=utf-8' })
  res.end(PAGE)
})
await new Promise((r) => web.listen(0, '127.0.0.1', r))
const pageUrl = `http://127.0.0.1:${String(web.address().port)}/field-notes`
log(`page: ${pageUrl}`)

// ------------------------------------------------------------------ Chrome over a pipe
rmSync(PROFILE, { recursive: true, force: true })
mkdirSync(PROFILE, { recursive: true })
chrome = spawn(
  '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome',
  [
    '--headless=new',
    '--remote-debugging-pipe',
    '--enable-unsafe-extension-debugging',
    `--user-data-dir=${PROFILE}`,
    '--no-first-run',
    '--no-default-browser-check',
    '--disable-sync',
    '--disable-background-networking',
    '--disable-component-update',
    'about:blank',
  ],
  { stdio: ['ignore', 'ignore', 'ignore', 'pipe', 'pipe'] },
)
const out = chrome.stdio[3]
const inn = chrome.stdio[4]
let nextId = 1
const waiting = new Map()
const events = []
let buf = Buffer.alloc(0)
inn.on('data', (d) => {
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
    } else events.push(msg)
  }
})
const cdp = (method, params = {}, sessionId) =>
  new Promise((resolveP, reject) => {
    const id = nextId++
    waiting.set(id, { resolve: resolveP, reject, method })
    out.write(JSON.stringify({ id, method, params, ...(sessionId ? { sessionId } : {}) }) + '\0')
  })
const version = await cdp('Browser.getVersion')
log(`chrome: pid ${String(chrome.pid)}, ${version.product}, invented profile`)

const { id: extId } = await cdp('Extensions.loadUnpacked', { path: EXT })
log(`extension loaded unpacked: ${extId}`)

// the service worker: every request it makes is watched
let sw = null
for (let i = 0; i < 50 && sw === null; i++) {
  const { targetInfos } = await cdp('Target.getTargets')
  sw = targetInfos.find((t) => t.type === 'service_worker' && t.url.startsWith(`chrome-extension://${extId}/`)) ?? null
  if (sw === null) await sleep(100)
}
if (sw === null) throw new Error('the service worker did not start')
const { sessionId: swSession } = await cdp('Target.attachToTarget', { targetId: sw.targetId, flatten: true })
await cdp('Network.enable', {}, swSession)
log(`service worker: ${sw.url}`)

// the invented page in a tab, and the popup page of the extension in another
const { targetId: pageTarget } = await cdp('Target.createTarget', { url: pageUrl })
await sleep(800)
const { targetId: popTarget } = await cdp('Target.createTarget', { url: `chrome-extension://${extId}/popup.html` })
const { sessionId: pop } = await cdp('Target.attachToTarget', { targetId: popTarget, flatten: true })
await sleep(600)
const inPopup = async (expr) => {
  const r = await cdp('Runtime.evaluate', { expression: expr, awaitPromise: true, returnByValue: true }, pop)
  if (r.exceptionDetails) throw new Error(JSON.stringify(r.exceptionDetails))
  return r.result.value
}

// pairing: the app shows a code, the popup sends it
const code = await api('POST', '/api/extension/code', {})
if (code.status !== 200) throw new Error(`code: ${JSON.stringify(code.body)}`)
log(`app: pairing code shown (6 digits, 2 minutes), port ${String(code.body.port)}`)
const wrong = await inPopup(`chrome.runtime.sendMessage({type: 'pair', code: '${code.body.code === '000000' ? '111111' : '000000'}', port: ${String(PORT)}})`)
log(`popup: a wrong code → "${wrong.text}"`)
const paired = await inPopup(`chrome.runtime.sendMessage({type: 'pair', code: '${code.body.code}', port: ${String(PORT)}})`)
if (!paired.ok) throw new Error(`pairing failed: ${paired.text}`)
log(`popup: pair → "${paired.text}"`)

// "Save this page" for the invented page's tab
const saved = await inPopup(
  `chrome.tabs.query({}).then((ts) => ts.find((t) => t.url === ${JSON.stringify(pageUrl)})).then((t) => chrome.runtime.sendMessage({type: 'save', tabId: t.id}))`,
)
if (!saved.ok) throw new Error(`save failed: ${saved.text}`)
log(`popup: Save this page → "${saved.text}", item ${saved.item.id} “${saved.item.title}”`)

// the record holds it
const reader = await api('GET', '/api/reader')
const item = reader.body.items.find((i) => i.id === saved.item.id)
if (!item) throw new Error('the page is not in the Reader')
const art = await api('GET', `/api/reader/${item.id}`)
const text = JSON.stringify(art.body)
if (!text.includes('every ten minutes')) throw new Error('the page text is not in the record')
log(`record: Reader item “${item.title}” from ${item.url}, its paragraphs sealed`)
const outbound = await api('GET', '/api/outbound')
const row = outbound.body.ways.find((w) => w.id === 'extension')
log(`What can leave this Mac: “${row.name}” ${row.state.toUpperCase()} → ${row.target}`)
if (row.state !== 'on') throw new Error('the extension row is not on')

// every request of the extension went to the service on this Mac
await sleep(300)
const sent = events
  .filter((e) => e.method === 'Network.requestWillBeSent' && e.sessionId === swSession)
  .map((e) => e.params.request.url)
const local = `http://127.0.0.1:${String(PORT)}/api/ext/`
// the extension's own files (chrome-extension://<id>/…) are read from the folder, not the network
const own = `chrome-extension://${extId}/`
const other = sent.filter((u) => !u.startsWith(local) && !u.startsWith(own))
const net = sent.filter((u) => !u.startsWith(own))
log(`extension network requests: ${String(net.length)} (${net.map((u) => u.replace(`http://127.0.0.1:${String(PORT)}`, '127.0.0.1:<port>')).join(', ')})`)
if (net.length < 2) throw new Error('the requests were not seen')
if (other.length > 0) throw new Error(`requests to other hosts: ${other.join(', ')}`)
log('no request to any other host')
void pageTarget

stop()
await sleep(500)
rmSync(PROFILE, { recursive: true, force: true })
rmSync(HOME, { recursive: true, force: true })
log('chrome and the service ended by PID; profile and record deleted')
log('PASS')
if (logAt !== null) {
  mkdirSync(join(ROOT, logAt, '..'), { recursive: true })
  writeFileSync(join(ROOT, logAt), `# node scripts/ext_test.mjs (${new Date().toISOString()})\n${lines.join('\n')}\n`)
}
process.exit(0)
