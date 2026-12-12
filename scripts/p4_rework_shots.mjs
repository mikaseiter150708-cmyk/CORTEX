#!/usr/bin/env node
// Screenshots of the phase-4 rework (critic round 1): the built-in AI surfaces, the tutorial steps,
// carry over. Headless Chrome on the real GPU against a development service on an invented record
// (no window comes to the front, no saved view setting of the person changes), driven over the
// DevTools protocol.
//
//   CORTEX_UI_URL=http://localhost:5191/ node scripts/p4_rework_shots.mjs <scene> [<scene> …]
//     --out docs/screenshots/phase4-builtin   where the PNGs go
//     --size 1440x900                         window (CSS px, rendered @2x)
//
// A scene is a list of steps (open a page, click a button by its text, type into Your AI, wait for
// text, shoot). `--mock <file.json>` answers the listed GET routes with the given bodies instead of
// the service (Fetch.fulfillRequest) — for states this machine cannot reach without the network or
// Touch ID (a download that runs, a model chosen under the guarded `memory.mode`); the proof file
// says which shots are staged this way.
import { spawn } from 'node:child_process'
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

const args = process.argv.slice(2)
const opt = (k, d) => {
  const i = args.indexOf(`--${k}`)
  return i >= 0 ? args[i + 1] : d
}
const scenes = args.filter((a, i) => !a.startsWith('--') && !(i > 0 && args[i - 1].startsWith('--')))
const out = opt('out', '.')
const [W, H] = opt('size', '1440x900').split('x').map(Number)
const base = process.env.CORTEX_UI_URL ?? 'http://localhost:5191/'
const mocks = opt('mock', '') === '' ? {} : JSON.parse(readFileSync(opt('mock', ''), 'utf8'))
mkdirSync(out, { recursive: true })

const sleep = (ms) => new Promise((r) => setTimeout(r, ms))
const profile = mkdtempSync(join(tmpdir(), 'cxp4-'))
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
const send = (method, params = {}) =>
  new Promise((r) => {
    const i = id++
    pend.set(i, r)
    ws.send(JSON.stringify({ id: i, method, params }))
  })
// staged answers for GET routes (see the head of this file)
ws.addEventListener('message', (e) => {
  const m = JSON.parse(e.data)
  if (m.id && pend.has(m.id)) {
    pend.get(m.id)(m)
    pend.delete(m.id)
    return
  }
  if (m.method === 'Fetch.requestPaused') {
    const path = new URL(m.params.request.url).pathname
    const body = mocks[path]
    if (body !== undefined && m.params.request.method === 'GET') {
      void send('Fetch.fulfillRequest', {
        requestId: m.params.requestId,
        responseCode: 200,
        responseHeaders: [{ name: 'Content-Type', value: 'application/json' }],
        body: Buffer.from(JSON.stringify(body)).toString('base64'),
      })
    } else void send('Fetch.continueRequest', { requestId: m.params.requestId })
  }
})
if (Object.keys(mocks).length > 0) await send('Fetch.enable', { patterns: [{ urlPattern: '*/api/*', requestStage: 'Request' }] })
const js = async (expr) => (await send('Runtime.evaluate', { expression: expr, awaitPromise: true, returnByValue: true })).result?.result?.value
const waitFor = async (expr, ms = 30_000) => {
  const t0 = Date.now()
  while (Date.now() - t0 < ms) {
    if (await js(`(() => { try { return !!(${expr}) } catch { return false } })()`)) return true
    await sleep(150)
  }
  console.error(`never true: ${expr}`)
  return false
}
await send('Emulation.setDeviceMetricsOverride', { width: W, height: H, deviceScaleFactor: 2, mobile: false })
await send('Page.enable')

/** Text of the page contains `t`. */
const hasText = (t) => `document.body.innerText.toLowerCase().includes(${JSON.stringify(t.toLowerCase())})`
/** Click the first button (or element with role) whose own text is `t`. */
const click = async (t, sel = 'button, [role="tab"], [role="menuitem"], a') => {
  const ok = await js(`(() => {
    const els = [...document.querySelectorAll(${JSON.stringify(sel)})].filter((b) => b.textContent.trim() === ${JSON.stringify(t)} && !b.disabled)
    const b = els[0]
    if (!b) return false
    b.scrollIntoView({ block: 'nearest' })
    b.click()
    return true
  })()`)
  if (!ok) console.error(`no button ${t}`)
  await sleep(400)
}
/** Right-click the element matching `sel` at its centre (the context menu opens there). */
const contextMenu = async (sel) => {
  await js(`(() => {
    const el = document.querySelector(${JSON.stringify(sel)})
    if (!el) return false
    const r = el.getBoundingClientRect()
    el.dispatchEvent(new MouseEvent('contextmenu', { bubbles: true, cancelable: true, clientX: r.left + r.width / 2, clientY: r.top + r.height / 2, button: 2 }))
    return true
  })()`)
  await sleep(400)
}
const open = async (hash, ready = 'window.__cortexReady === true || document.querySelector("[data-page]") !== null') => {
  // a fresh document each time: a change of the hash alone is not read again by the app
  await send('Page.navigate', { url: 'about:blank' })
  await sleep(300)
  await send('Page.navigate', { url: `${base}#${hash}` })
  await sleep(500)
  await waitFor(ready, 60_000)
  await sleep(1200)
}
const shot = async (name) => {
  const r = await send('Page.captureScreenshot', { format: 'png' })
  const file = join(out, `${name}.png`)
  writeFileSync(file, Buffer.from(r.result.data, 'base64'))
  console.log(file)
}

/** Click the first button whose text starts with `t` inside `scope` (a selector). */
const clickPrefix = async (t, scope = 'body') => {
  const ok = await js(`(() => {
    const b = [...document.querySelectorAll(${JSON.stringify(scope)} + ' button')].find((x) => x.textContent.trim().startsWith(${JSON.stringify(t)}) && !x.disabled)
    if (!b) return false
    b.click()
    return true
  })()`)
  if (!ok) console.error(`no button starting ${t}`)
  await sleep(400)
  return ok
}

const SCENES = {
  // ---- carry over (spec 25): the list from Talk to it, the menu under its row, the preview of an
  // unprocessed MCP conversation (marker line, wrap_up_session instead of "Refresh first"), the copy
  // explanation, a non-MCP conversation with "Refresh first", the inspector's menu, the setting
  async 'carry'() {
    await open(`ai&ask=${encodeURIComponent('carry this over to Claude')}`, hasText('Choose a conversation'))
    await sleep(2500)
    await shot('talk-carry-list')
    await contextMenu('[aria-label="Carry over"] li button')
    await shot('context-menu-list')
    await click('Carry over…', '[role="menuitem"]')
    await waitFor(hasText('FROM'))
    await sleep(1200)
    await shot('preview-not-processed-mcp')
    await clickPrefix('Copy', '[aria-label="Carry over"]')
    await sleep(600)
    await shot('copy-explain')
    await click('Cancel')
    await open(`ai&ask=${encodeURIComponent('carry this over to ChatGPT')}`, hasText('Choose a conversation'))
    await sleep(2000)
    await js(`(() => { const b = [...document.querySelectorAll('[aria-label="Carry over"] li button')].find((x) => x.textContent.includes('ChatGPT')); b?.click(); return !!b })()`)
    await waitFor(hasText('FROM'))
    await sleep(1200)
    await shot('preview-refresh-first')
    await clickPrefix('Refresh first', '[aria-label="Carry over"]')
    await sleep(1200)
    await shot('preview-refresh-estimate')
    await click('Cancel')
    const sel = opt('sel', '')
    if (sel !== '') {
      await open(`sel=${sel}`, 'document.querySelector(\'button[aria-haspopup="menu"]\') !== null')
      await sleep(2500)
      await contextMenu('button[aria-haspopup="menu"]')
      await shot('context-menu-inspector')
    }
    await open('page=settings&part=what%20can%20leave%20this%20mac', hasText('Carry over: allow copy'))
    await sleep(800)
    await js(`document.querySelector('[class*="carry"]')?.scrollIntoView({ block: 'center' })`)
    await sleep(400)
    await shot('settings-carry-copy')
  },
  // staged (`--mock` with allow_copy true and the native copy stubbed): Copy as Primary, then the
  // copied confirmation — the browser has no shell, and turning the setting on needs Touch ID
  async 'carry-copy'() {
    await open(`ai&ask=${encodeURIComponent('carry this over to ChatGPT')}`, hasText('Choose a conversation'))
    await sleep(2000)
    await js(`window.__TAURI_INTERNALS__ = { invoke: async () => true }`)
    await js(`(() => { const b = [...document.querySelectorAll('[aria-label="Carry over"] li button')].find((x) => x.textContent.includes('ChatGPT')); b?.click(); return !!b })()`)
    await waitFor(hasText('FROM'))
    await sleep(1200)
    await shot('copy-on')
    await click('Copy')
    await sleep(800)
    await shot('copy-copied')
  },
  // ---- tutorial (08 §5.17): each step's result, its Undo, the done squares and the closing line
  async 'tutorial'() {
    await open('page=learn', hasText('Start the tutorial'))
    await shot('learn')
    await click('Start the tutorial')
    await waitFor(hasText('Leave the tutorial'), 120_000)
    await waitFor('window.__cortexReady === true', 120_000)
    await sleep(9000)
    await shot('tutorial-start')
    for (let i = 1; i <= 6; i++) {
      await clickPrefix('Try it', '[aria-label="Tutorial"]')
      await sleep(i === 3 ? 9000 : 7000)
      await shot(`tutorial-step${String(i)}`)
      // the banner's Undo (08 §3.11); a step without one says so in the proof file
      if (await clickPrefix('Undo', '[data-state="shown"]')) {
        await sleep(3000)
        await shot(`tutorial-step${String(i)}-undo`)
      }
    }
    await sleep(1000)
    await shot('tutorial-done')
  },

  // ---- built-in AI (spec 22 §1)
  async 'onboarding'() {
    await open('page=onboarding', hasText('Bring in your sources'))
    await sleep(2500)
    await click('Next')
    await waitFor(hasText('Built-in AI'))
    await sleep(600)
    await shot('onboarding-builtin')
  },
  async 'models'() {
    await open('page=settings&part=models', hasText('Local engine') + ' || ' + hasText('Built-in'))
    await sleep(800)
    await shot('settings-models')
    await click('Change model')
    await sleep(600)
    await shot('settings-change-model')
  },
  async 'download'() {
    await open('page=settings&part=models', hasText('Download'))
    await sleep(800)
    await shot(opt('name', 'download'))
  },
  async 'status'() {
    await open('', 'window.__cortexReady === true')
    await waitFor(hasText('organising'))
    await sleep(5000)
    await shot(opt('name', 'status-line'))
  },
  async 'about'() {
    await open('page=settings&part=about', hasText('Licen'))
    await sleep(600)
    await js(`(() => { const h = [...document.querySelectorAll('h2,h3,div,section')].find((e) => /Licen[cs]es?/.test(e.textContent ?? '') && e.children.length < 4); h?.scrollIntoView({ block: 'start' }); return !!h })()`)
    await sleep(400)
    await shot('settings-about-licences')
  },
  async 'intel'() {
    await open('page=settings&part=models', hasText('Apple silicon'))
    await sleep(2500)
    await shot('settings-models-intel')
    await open('page=onboarding', hasText('Bring in your sources'))
    await sleep(2500)
    await click('Next')
    await sleep(1200)
    await shot('onboarding-intel')
  },
}

for (const s of scenes) {
  const f = SCENES[s]
  if (f === undefined) {
    console.error(`no scene ${s}; scenes: ${Object.keys(SCENES).join(', ')}`)
    quit(2)
  }
  await f()
}
quit(0)
