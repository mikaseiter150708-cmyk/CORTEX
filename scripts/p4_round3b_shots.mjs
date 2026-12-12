#!/usr/bin/env node
// Screenshots of phase 4 round 3, part 2 (critic round 2): carry over, Settings → Models and
// Licenses, Your AI answering through the built-in model. Same driver as p4_rework_shots.mjs. Headless Chrome on the real GPU against a development service on an invented record
// (no window comes to the front, no saved view setting of the person changes), driven over the
// DevTools protocol.
//
//   CORTEX_UI_URL=http://localhost:5193/ node scripts/p4_round3b_shots.mjs <scene> [<scene> …]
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
const base = process.env.CORTEX_UI_URL ?? 'http://localhost:5193/'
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


/** Click the first element matching `sel` whose text includes `t`. */
const clickIncl = async (t, sel) => {
  const ok = await js(`(() => {
    const b = [...document.querySelectorAll(${JSON.stringify(sel)})].find((x) => x.textContent.includes(${JSON.stringify(t)}))
    if (!b) return false
    b.scrollIntoView({ block: 'center' })
    b.click()
    return true
  })()`)
  if (!ok) console.error(`nothing with ${t} in ${sel}`)
  await sleep(500)
  return ok
}

/** The preview's block is on the sheet ("from" alone also matches the sidebar's sentence). */
const BLOCK = `document.querySelector('[aria-label="The text that is copied"]') !== null`

const SCENES = {
  // ---- carry over (spec 25)
  async 'carry'() {
    // the preview of a conversation of an MCP source that is still being written: FROM with its
    // title cut at a word, LAST WORDS never after "last message", the not-processed marker
    await open(`ai&ask=${encodeURIComponent('carry this over to Claude')}`, hasText('Choose a conversation'))
    await sleep(2500)
    await shot('choose-list')
    await clickIncl(opt('live', 'tide table'), '[aria-label="Carry over"] li button')
    await waitFor(BLOCK, 90_000)
    await sleep(1500)
    await shot('preview-sheet')
    await click('Cancel')
    // a ChatGPT export: Refresh first and its estimate in plain words; the title cut at a word
    await open(`ai&ask=${encodeURIComponent('carry this over to ChatGPT')}`, hasText('Choose a conversation'))
    await sleep(2000)
    await clickIncl(opt('cut', 'kickoff call'), '[aria-label="Carry over"] li button')
    await waitFor(BLOCK, 90_000)
    await sleep(1200)
    await shot('preview-refresh-first')
    await clickPrefix('Refresh first', '[aria-label="Carry over"]')
    await sleep(1200)
    await shot('preview-refresh-estimate')
    await click('Cancel')
  },
  // the context menu on a list of the app: the entries a search found, each in its conversation
  async 'carry-list'() {
    const q = opt('q', 'kickoff call')
    await open('', 'window.__cortexReady === true')
    await js(`(async () => { window.__cortexStore.getState().setQuery(${JSON.stringify(q)}); await window.__cortexStore.getState().search(${JSON.stringify(q)}) })()`)
    await waitFor(`document.querySelectorAll('#records-list [role="row"][data-conv]').length > 2`)
    await sleep(1500)
    await contextMenu('#records-list [role="row"][data-conv]:nth-of-type(3)')
    await sleep(500)
    await shot('context-menu-list')
    await click(await js(`document.querySelector('[role="menuitem"]')?.textContent.trim()`), '[role="menuitem"]')
    await waitFor(BLOCK, 90_000)
    await sleep(1500)
    await shot('context-menu-list-preview')
  },
  // a conversation in a local-only space, carried to a cloud model: the block is empty but for
  // FROM, and the sheet says what was left out (`hidden`)
  async 'carry-hidden'() {
    // the entry open in the inspector points at its conversation (the chooser lists it first)
    const sel = opt('sel', '')
    await open(`${sel === '' ? '' : `sel=${sel}&`}ai&ask=${encodeURIComponent('carry this over to ChatGPT')}`, hasText('Choose a conversation'))
    await sleep(2500)
    if (!(await clickIncl(opt('hidden', 'Remind me why'), '[aria-label="Carry over"] li button')))
      await clickIncl('The conversation of the entry', '[aria-label="Carry over"] li button')
    await waitFor(hasText('left out'))
    await sleep(1200)
    await shot('preview-hidden-local-only')
    await click('Cancel')
  },
  // the inspector's menu at an entry's CONVERSATION (round 4: the value reads from the left)
  async 'carry-inspector'() {
    const sel = opt('sel', '')
    await open(`sel=${sel}`, 'document.querySelector(\'button[aria-haspopup="menu"]\') !== null')
    await sleep(2500)
    await contextMenu('button[aria-haspopup="menu"]')
    await sleep(400)
    await shot('context-menu')
  },
  async 'carry-settings'() {
    await open('page=settings&part=what%20can%20leave%20this%20mac', hasText('Carry over: allow copy'))
    await sleep(800)
    await js(`document.querySelector('[aria-label="Ways out of this Mac"]')?.scrollIntoView({ block: 'start' })`)
    await sleep(400)
    await shot('settings-carry-copy')
  },
  // ---- built-in AI (spec 22 §1)
  async 'models'() {
    await open('page=settings&part=models', hasText('Local engine'))
    await sleep(1200)
    await js(`document.querySelector('[aria-label="Local engine"]')?.scrollIntoView({ block: 'start' })`)
    await sleep(400)
    await shot(opt('name', 'settings-models'))
    if (opt('change', 'yes') === 'yes') {
      await click('Change model')
      await sleep(600)
      await js(`document.querySelector('[aria-label="The catalogue of built-in models"]')?.scrollIntoView({ block: 'center' })`)
      await sleep(400)
      await shot('settings-change-model')
    }
  },
  // Activity (08 §5.37, spec 22 §1, round 4): the model download as a job, beside Settings → Models
  // with the same numbers; staged with --mock scripts/fixtures/p4_staged/mock_activity_<state>.json
  async 'activity'() {
    await open('page=settings&part=models', hasText('Local engine'))
    await sleep(1200)
    await js(`document.querySelector('[aria-label="Local engine"]')?.scrollIntoView({ block: 'start' })`)
    await sleep(300)
    await js(`document.querySelector('button[title="Open Activity"]')?.click()`)
    await waitFor(`document.querySelector('[role="dialog"][aria-label="Activity"] li, [role="dialog"][aria-label="Activity"] p') !== null`)
    await sleep(1500)
    await shot(opt('name', 'activity'))
  },
  async 'about'() {
    await open('page=settings&part=about', hasText('Licenses'))
    await sleep(600)
    await js(`document.querySelector('[aria-label="Licenses"]')?.scrollIntoView({ block: 'start' })`)
    await sleep(400)
    await shot('settings-about-licences')
  },
  // Your AI answers a question through the built-in model (not staged): its name in the message head
  async 'ask-builtin'() {
    const q = opt('ask', 'When did I first raise the kickoff call?')
    await open(`ai&ask=${encodeURIComponent(q)}`, 'window.__cortexReady === true')
    await waitFor(`(() => { const m = window.__cortexAi.getState().messages; const a = m[m.length - 1]; return a && a.role === 'ai' && !a.pending })()`, 240_000)
    await sleep(3500)
    console.log(JSON.stringify(await js(`(() => { const m = window.__cortexAi.getState().messages; const a = m[m.length - 1]; return { model: a.model, text: a.text, error: a.error ?? null } })()`)))
    await shot(opt('name', 'your-ai-builtin'))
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
