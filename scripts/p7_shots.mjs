#!/usr/bin/env node
// Phase-7 stills (agent S): every picture from ONE invented demo record (scripts/p7_one_record.sh),
// in headless Chrome (an invented profile started here and ended by its PID) against the Vite dev
// server of this checkout, 1440 × 900 at device scale 2. Every still waits for settle() (no text
// mid-scramble). A picture of a state the browser cannot reach for real (a native menu, the Touch ID
// sheet, an update from a server) carries a STAGED band that says what is staged.
//
//   CORTEX_DEMO_HOME=/tmp/cxs/rec CORTEX_UI_URL=http://localhost:5283/ \
//     node scripts/p7_shots.mjs stills [--only a,b] [--out docs/screenshots/phase7]
//   node scripts/p7_shots.mjs list                     the names
import { spawn } from 'node:child_process'
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { createServer } from 'node:http'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { settle } from './lib/settle.mjs'

const args = process.argv.slice(2)
const mode = args[0]
const opt = (k, d) => {
  const i = args.indexOf(`--${k}`)
  return i >= 0 ? args[i + 1] : d
}
const home = process.env.CORTEX_DEMO_HOME ?? '/tmp/cxs/rec'
const base = process.env.CORTEX_UI_URL ?? 'http://localhost:5283/'
const out = opt('out', 'docs/screenshots/phase7')
const only = opt('only', '')
const want = (n) => only === '' || only.split(',').some((o) => n === o || n.startsWith(`${o}`))
const sleep = (ms) => new Promise((r) => setTimeout(r, ms))

// Settings parts of 08 §5.31 (the names the page has)
export const PARTS = [
  'General',
  'Profile',
  'Security',
  'Appearance',
  'What can leave this Mac',
  'Ledger & Timestamps',
  'Sources',
  'AI providers & keys',
  'Models',
  'Budgets & costs',
  'AI agents',
  'Memory',
  'Memory proxy',
  'Permissions',
  'Vault folder',
  'Encryption',
  'Backup & export',
  'Shortcuts',
  'Privacy',
  'Sync',
  'Plugins',
  'Advanced',
  'About',
]
const slug = (p) =>
  p
    .toLowerCase()
    .replace(/&/g, 'and')
    .replace(/[^a-z0-9]+/g, '-')
    .replace(/^-|-$/g, '')

const band = (text) => `(() => {
  const b = document.createElement('div')
  b.setAttribute('data-staged', '')
  b.textContent = ${JSON.stringify(text)}
  Object.assign(b.style, { position: 'fixed', right: '12px', bottom: '12px', zIndex: 2147483647, maxWidth: '620px',
    padding: '8px 12px', font: '600 12px/1.35 Inter, system-ui, sans-serif', letterSpacing: '0.02em',
    color: '#1a1a1a', background: '#ffd54a', borderRadius: '6px', boxShadow: '0 2px 10px rgba(0,0,0,0.35)' })
  document.body.appendChild(b)
  return true
})()`

const click = (text, sel = 'button') =>
  `(() => { const b = [...document.querySelectorAll(${JSON.stringify(sel)})].find((x) => x.textContent.trim() === ${JSON.stringify(text)} && !x.disabled); if (!b) return false; b.click(); return true })()`
const scrollIn = (text) =>
  `(() => { const el = [...document.querySelectorAll('h1,h2,h3,h4,section,div,p,td,th,span')].find((x) => x.children.length < 4 && x.textContent.trim().startsWith(${JSON.stringify(text)})); if (!el) return false; el.scrollIntoView({ block: 'start' }); return true })()`
// the brain stands: the sidebar has its status, the canvas its entries
const BRAIN_READY = `!document.body.innerText.includes('Connecting to the CORTEX') && !document.body.innerText.includes('Loading your record') && /[0-9,]+ entries/.test(document.body.innerText)`
const T = (s) => `document.body.innerText.includes(${JSON.stringify(s)})`

function shots() {
  const list = []
  for (const p of PARTS) {
    list.push({
      name: `settings/${slug(p)}`,
      hash: `page=settings&part=${encodeURIComponent(p.toLowerCase())}`,
      // the part's own heading has arrived and nothing says "reading…"
      until: `${T(p)} && !document.body.innerText.includes('reading…') && !document.body.innerText.includes('Connecting to the CORTEX')${p === 'AI agents' ? " && document.querySelector('table') !== null" : ''}`,
      tall: p === 'What can leave this Mac' ? 'section[aria-label="What can leave this Mac"]' : undefined,
    })
  }
  list.push(
    {
      name: 'leave-this-mac',
      hash: 'page=settings&part=what can leave this mac',
      until: `${T('What can leave this Mac')} && /last \\d/i.test(document.body.innerText)`,
      tall: 'section[aria-label="What can leave this Mac"]',
    },
    {
      name: 'settings/permissions-touch-id-STAGED',
      hash: 'page=settings&part=permissions',
      until: `document.querySelector('table[aria-label="Permissions"] select:not([disabled])') !== null`,
      // widen one agent's right in one space: the service asks for Touch ID in the app
      act: `(() => { const sel = [...document.querySelectorAll('table[aria-label="Permissions"] select:not([disabled])')].find((x) => x.value !== 'write'); if (!sel) return false; const set = Object.getOwnPropertyDescriptor(HTMLSelectElement.prototype, 'value').set; set.call(sel, 'write'); sel.dispatchEvent(new Event('change', { bubbles: true })); return sel.getAttribute('aria-label') })()`,
      after: 1500,
      staged: 'STAGED · debug page in a browser: giving a right asks for Touch ID; in the app the macOS Touch ID sheet opens here (it is the system’s own window and is not drawn)',
    },
  )
  const R = 'window.__cortexResearch.getState()'
  list.push(
    {
      // 08 §5.35 drawn from the rows the tray is built from (app/src-tauri/src/live.rs MENU, written by
      // `CORTEX_MENU_JSON=… cargo test -p cortex-app the_menu_has_the_rows`), over the app's window
      name: 'menu-bar-STAGED',
      hash: 'page=brain',
      delay: 2500,
      until: BRAIN_READY,
      act: menuOverlay(),
      staged: 'STAGED · the menu-bar menu drawn in the page from the rows the native menu is built from (live.rs MENU); a picture of the real macOS menu would bring a window to the front',
    },
    {
      name: 'research-answer',
      hash: 'page=research',
      until: `!!window.__cortexResearch && ${R}.runs.length > 0`,
      act: `(async () => { ${R}.setWeb(false); ${R}.setQuestion('Which desktop framework should Fieldbook use?'); await ${R}.ask(); return true })()`,
      after: 1000,
      until2: `${R}.run?.answer.question.startsWith('Which desktop') && !${R}.running`,
      probe: `(() => { const t = document.body.innerText; return { rawIds: (t.match(/\\b(rec|note|res)_[0-9A-Z]{8,}/g) ?? []).length, contradicts: (t.match(/contradict/gi) ?? []).length, yourRecord: (t.match(/your record/gi) ?? []).length } })()`,
    },
    {
      // the note saved from the run is not quoted back as "your record" (D-101)
      name: 'research-after-saved-note',
      hash: 'page=research',
      until: `!!window.__cortexResearch && ${R}.runs.length > 0`,
      act: `(async () => { ${R}.setWeb(false); ${R}.setQuestion('Which desktop framework should Fieldbook use?'); await ${R}.ask(); for (let i = 0; i < 600 && ${R}.running; i++) await new Promise((r) => setTimeout(r, 200)); await ${R}.saveNote(); await new Promise((r) => setTimeout(r, 1500)); ${R}.setQuestion('Which desktop framework should Fieldbook use, and why?'); await ${R}.ask(); return true })()`,
      after: 1000,
      until2: `${R}.run?.answer.question.endsWith('and why?') && !${R}.running`,
      probe: `(() => { const t = document.body.innerText; return { rawIds: (t.match(/\\b(rec|note|res)_[0-9A-Z]{8,}/g) ?? []).length, contradicts: (t.match(/contradict/gi) ?? []).length } })()`,
    },
    {
      name: 'agent-ops',
      hash: 'page=code',
      until: `document.querySelector('[aria-label="Agent Ops"]') !== null && document.body.innerText.includes('LATENCY')`,
      act: `(() => { const el = document.querySelector('[aria-label="Agent Ops"]'); el.scrollIntoView({ block: 'start' }); return true })()`,
      probe: `(() => { const el = document.querySelector('[aria-label="Agent Ops"]'); return el.innerText.split('\\n').slice(0, 14).join(' | ') })()`,
    },
    {
      name: 'council-answers',
      hash: 'page=council',
      until: `document.body.innerText.includes('SOLVE') || document.body.innerText.includes('Solve')`,
      act: `(() => { const el = [...document.querySelectorAll('section,div')].find((x) => /^SOLVE/i.test(x.textContent.trim()) && x.children.length > 0); el?.scrollIntoView({ block: 'start' }); return !!el })()`,
      after: 1500,
    },
    {
      // a folder dropped on the window goes to the hub; a source whose place is gone offers Locate…
      name: 'hub-drop-locate',
      hash: 'page=sources',
      delay: 2500,
      pre: 'hub',
      until2: `document.body.innerText.includes('Locate…')`, until2ms: 60_000,
      act2: `(() => { const el = [...document.querySelectorAll('button')].find((b) => b.textContent.trim() === 'Locate…'); el?.scrollIntoView({ block: 'center' }); return !!el })()`,
    },
    {
      // the update line as the app shows it once a download's signature matched (07 §8.7)
      name: 'updater-line-STAGED',
      hash: 'page=brain',
      delay: 2500,
      until: BRAIN_READY,
      pre: 'updater',
      act: 'UPDATE',
      staged: 'STAGED · the version comes from a local fake update server (127.0.0.1); the page gets the line the way the app sends it. The real check, download and signature test: cargo test -p cortex-app updates',
    },
  )
  return list
}

function menuOverlay() {
  let m = { rows: [], exports: [] }
  try {
    m = JSON.parse(readFileSync(process.env.CORTEX_MENU_JSON ?? join(home, '..', 'menu.json'), 'utf8'))
  } catch {}
  const key = (k) => (k ?? '').replace('Alt+Cmd+', '⌥⌘')
  return `(async () => {
    const st = await fetch('/api/status').then((r) => r.json()).catch(() => null)
    const job = st?.jobs?.[0]
    const status = job ? ${JSON.stringify(m.status_running ?? 'Running')} : 'No AI running now'
    const live = st?.live?.on === true || st?.record_live?.on === true
    const rows = ${JSON.stringify(m.rows)}
    const bar = document.createElement('div')
    Object.assign(bar.style, { position: 'fixed', left: 0, right: 0, top: 0, height: '26px', zIndex: 2147483646,
      background: 'rgba(30,30,32,0.92)', backdropFilter: 'blur(12px)', display: 'flex', justifyContent: 'flex-end',
      alignItems: 'center', gap: '18px', padding: '0 14px', font: '500 13px -apple-system, Inter, sans-serif', color: '#eee' })
    bar.innerHTML = '<span style="display:inline-flex;align-items:center;justify-content:center;width:22px;height:20px;border-radius:5px;background:rgba(255,255,255,0.22)">◉</span><span>Sat 12 Dec 17:05</span>'
    const menu = document.createElement('div')
    Object.assign(menu.style, { position: 'fixed', right: '120px', top: '28px', width: '300px', zIndex: 2147483647,
      background: 'rgba(40,40,44,0.96)', border: '1px solid rgba(255,255,255,0.14)', borderRadius: '9px', padding: '5px',
      boxShadow: '0 12px 40px rgba(0,0,0,0.55)', font: '13px/1 -apple-system, Inter, sans-serif', color: '#f2f2f2' })
    for (const r of rows) {
      if (r.id === '-') { const hr = document.createElement('div'); Object.assign(hr.style, { height: '1px', background: 'rgba(255,255,255,0.14)', margin: '5px 8px' }); menu.appendChild(hr); continue }
      const row = document.createElement('div')
      Object.assign(row.style, { display: 'flex', alignItems: 'center', padding: '6px 10px', borderRadius: '5px',
        color: r.id === 'status' ? 'rgba(255,255,255,0.45)' : '#f2f2f2', background: r.id === 'capture' ? 'rgba(10,132,255,0.85)' : 'transparent' })
      const tick = r.id === 'live' && live ? '✓' : ''
      const label = r.id === 'status' ? status : r.label
      row.innerHTML = '<span style="width:16px">' + tick + '</span><span style="flex:1">' + label + '</span><span style="opacity:0.6">' + (r.id === 'export' ? '▸' : ${JSON.stringify('')} + (r.key ? (r.key.replace('Alt+Cmd+', '⌥⌘')) : '')) + '</span>'
      menu.appendChild(row)
    }
    document.body.appendChild(bar)
    document.body.appendChild(menu)
    void ${JSON.stringify(key(''))}
    return rows.length
  })()`
}

// ------------------------------------------------------------------ Chrome
const profile = mkdtempSync(join(tmpdir(), 'cxs7-'))
const chrome = spawn(
  '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome',
  ['--headless=new', '--use-angle=metal', '--ignore-gpu-blocklist', '--hide-scrollbars', '--remote-debugging-port=0',
    `--user-data-dir=${profile}`, '--window-size=1440,900', '--no-first-run', '--disable-background-networking', 'about:blank'],
  { stdio: 'ignore' },
)
let fake = null
const quit = (code) => {
  try {
    chrome.kill('SIGKILL')
  } catch {}
  fake?.close()
  Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, 500)
  try {
    rmSync(profile, { recursive: true, force: true, maxRetries: 5, retryDelay: 200 })
  } catch {}
  process.exit(code)
}
setTimeout(() => {
  console.error('timeout')
  quit(1)
}, 3_000_000)
if (mode === 'list') {
  for (const s of shots()) console.log(s.name)
  quit(0)
}
let port = 0
for (let i = 0; i < 100 && !port; i++) {
  const f = join(profile, 'DevToolsActivePort')
  if (existsSync(f)) port = Number(readFileSync(f, 'utf8').split('\n')[0])
  else await sleep(100)
}
const target = (await (await fetch(`http://127.0.0.1:${port}/json/list`)).json()).find((t) => t.type === 'page')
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
const waitFor = async (expr, ms = 60_000) => {
  const t0 = Date.now()
  while (Date.now() - t0 < ms) {
    if (await js(`(() => { try { return !!(${expr}) } catch { return false } })()`)) return true
    await sleep(150)
  }
  return false
}
await send('Runtime.enable')
const W = 1440
const H = 900
const metrics = (h = H) => send('Emulation.setDeviceMetricsOverride', { width: W, height: h, deviceScaleFactor: 2, mobile: false })
await metrics()
let loads = 0
const go = async (hash) => {
  await send('Page.navigate', { url: `${base}?shot=${String(++loads)}#static&motion=off&startfilm=off&${hash}` })
  await sleep(500)
  if (!(await waitFor('window.__cortexReady === true', 90_000))) throw new Error(`never ready: ${hash}`)
  await waitFor('!document.body.innerText.includes("Connecting to the CORTEX")', 30_000)
  await waitFor('!document.body.innerText.includes("are loading")', 60_000)
}
const shoot = async (file) => {
  await settle(js, { timeoutMs: 15_000 })
  const r = await send('Page.captureScreenshot', { format: 'png' })
  mkdirSync(join(file, '..'), { recursive: true })
  writeFileSync(file, Buffer.from(r.result.data, 'base64'))
  console.log(file)
}
// the window grown until the part's last line shows: one still holds the whole list
const growToContent = async (sel) => {
  await metrics(4000)
  await sleep(800)
  const bottom = await js(`(() => { let b = 0; for (const e of document.querySelectorAll(${JSON.stringify(sel + ' *')})) { const r = e.getBoundingClientRect(); if (r.width > 0 && r.height > 0) b = Math.max(b, r.bottom) } return Math.ceil(b) })()`)
  await metrics(Math.max(H, Math.min(4000, Number(bottom) + 40)))
  await sleep(800)
}

export async function stills() {
  for (const s of shots()) {
    if (!want(s.name)) continue
    await metrics()
    await go(s.hash)
    await sleep(s.delay ?? 1200)
    if (s.until !== undefined && !(await waitFor(s.until, 60_000))) console.error(`${s.name}: never ${s.until}`)
    if (s.pre === 'updater') {
      // a fake update server on 127.0.0.1 answers the version question with 0.1.1
      fake = createServer((req, res) => {
        res.writeHead(200, { 'content-type': 'application/json' })
        res.end(JSON.stringify({ version: '0.1.1', notes: 'invented', pub_date: '2026-12-12T00:00:00Z', platforms: {} }))
      })
      await new Promise((r) => fake.listen(0, '127.0.0.1', r))
      const latest = await (await fetch(`http://127.0.0.1:${String(fake.address().port)}/latest.json`)).json()
      console.log('fake update server says', latest.version)
      s.act = `window.dispatchEvent(new CustomEvent('cortex:update-ready', { detail: { version: ${JSON.stringify(latest.version)} } })); true`
    }
    if (s.pre === 'hub') {
      // Locate… (04 §13.2) is for an agent's folder that is gone: the invented home's Codex sessions are
      // found, brought in, then moved away. Then a vault is dropped on the window: found, waiting.
      const { cpSync, renameSync } = await import('node:fs')
      const fake = join(home, '..', 'home')
      const codex = join(fake, '.codex')
      rmSync(codex, { recursive: true, force: true })
      rmSync(join(fake, '.codex-old'), { recursive: true, force: true })
      cpSync(join(import.meta.dirname, '..', 'crates/cortex-core/tests/fixtures/ingest/codex_cli'), codex, { recursive: true })
      const drop = join(home, '..', 'drop')
      rmSync(drop, { recursive: true, force: true })
      const garden = join(drop, 'Garden journal')
      mkdirSync(join(garden, '.obsidian'), { recursive: true })
      writeFileSync(join(garden, 'March.md'), '# March\n\nThe tomatoes went into bed 2 today.\n')
      writeFileSync(join(garden, 'April.md'), '# April\n\nFirst radishes. Water before nine.\n')
      const api = (m, p, b) => js(`fetch(${JSON.stringify(p)}, { method: '${m}', headers: { 'content-type': 'application/json' }${b === undefined ? '' : `, body: ${JSON.stringify(JSON.stringify(b))}`} }).then(async (r) => ({ status: r.status, body: await r.json().catch(() => null) }))`)
      console.log('scan:', (await api('POST', '/api/sources/scan', {})).status)
      const list = await api('GET', '/api/sources')
      const src = list.body.sources.find((x) => x.path === codex)
      console.log('codex found:', src?.status, JSON.stringify(src?.actions))
      if (src && src.actions.includes('bring-in')) {
        console.log('bring in:', (await api('POST', `/api/sources/${src.id}/bring-in`, {})).status)
        for (let i = 0; i < 60; i++) {
          const one = await api('GET', `/api/sources/${src.id}`)
          if ((one.body?.records ?? 0) > 0 && one.body?.job === null) break
          await sleep(1000)
        }
      }
      renameSync(codex, join(fake, '.codex-old'))
      console.log('scan:', (await api('POST', '/api/sources/scan', {})).status)
      await js(`(async () => { window.dispatchEvent(new CustomEvent('cortex:drop', { detail: [${JSON.stringify(garden)}] })); await new Promise((r) => setTimeout(r, 2500)); return true })()`)
      const after = await api('GET', '/api/sources')
      console.log('states:', JSON.stringify(after.body.sources.filter((x) => /codex|drop/.test(x.path ?? '')).map((x) => [x.path.split('/').pop(), x.status, x.actions])))
    }
    if (s.act) console.log(s.name, 'act:', JSON.stringify(await js(s.act)))
    await sleep(s.after ?? 500)
    if (s.until2 !== undefined && !(await waitFor(s.until2, s.until2ms ?? 900_000))) console.error(`${s.name}: never ${s.until2}`)
    if (s.act2) console.log(s.name, 'act2:', JSON.stringify(await js(s.act2)))
    if (s.probe) console.log(s.name, 'probe:', JSON.stringify(await js(s.probe)))
    if (s.tall) await growToContent(s.tall)
    if (s.staged) await js(band(s.staged))
    await shoot(join(out, `${s.name}.png`))
  }
}

if (mode === 'stills') {
  await stills()
  if (errors.length > 0) console.error(`page exceptions: ${errors.slice(0, 5).join(' | ')}`)
  quit(0)
}
console.error('usage: p7_shots.mjs stills|list [--only a,b] [--out dir]')
quit(2)
