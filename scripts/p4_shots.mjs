#!/usr/bin/env node
// Screenshots of the phase-4 pages (Your AI, Recall Log, Memory Inspector, Set-Up) for the critic
// rounds, in headless Chrome against a Vite dev server whose /api reaches a development service on an
// invented record (demo corpus + the invented memory of `p4ui_api::seed`, never the real record).
//   node scripts/p4_shots.mjs [name …]            all scenes, or only the named ones
//   CORTEX_UI_URL=http://localhost:5241/ (default)  --out docs/screenshots/phase4 (default)
// Every page opens with `motion=full` in its hash: a scripted run never saves view settings
// (vizStore `save`). States the service cannot be brought into without an AI or a broken install
// (an undo that fails, a budget used up, a model that answered) are set in the page's store and
// say so in the scene's note; docs/reviews/phase4_rework_round1.md lists which.
import { spawn } from 'node:child_process'
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

const args = process.argv.slice(2)
const opt = (k, d) => {
  const i = args.indexOf(`--${k}`)
  return i >= 0 ? args[i + 1] : d
}
const only = args.filter((a, i) => !a.startsWith('--') && !(i > 0 && args[i - 1].startsWith('--')))
const base = process.env.CORTEX_UI_URL ?? 'http://localhost:5241/'
const out = opt('out', 'docs/screenshots/phase4')
mkdirSync(out, { recursive: true })

const sleep = (ms) => new Promise((r) => setTimeout(r, ms))
const profile = mkdtempSync(join(tmpdir(), 'cxp4-'))
const chrome = spawn(
  '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome',
  [
    '--headless=new',
    '--use-angle=metal',
    '--ignore-gpu-blocklist',
    '--hide-scrollbars',
    '--remote-debugging-port=0',
    `--user-data-dir=${profile}`,
    '--window-size=1440,900',
    'about:blank',
  ],
  { stdio: 'ignore' },
)
const quit = (code) => {
  try {
    chrome.kill('SIGKILL')
  } catch {}
  // Chrome may still be writing its cache while it goes
  setTimeout(() => {
    try {
      rmSync(profile, { recursive: true, force: true })
    } catch {}
    process.exit(code)
  }, 300)
}
setTimeout(() => {
  console.error('timeout')
  quit(1)
}, 1_200_000)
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
const js = async (expr) => {
  const r = await send('Runtime.evaluate', { expression: expr, awaitPromise: true, returnByValue: true })
  if (r.result?.exceptionDetails) throw new Error(`${expr.slice(0, 80)}: ${r.result.exceptionDetails.exception?.description ?? 'error'}`)
  return r.result?.result?.value
}
const waitFor = async (expr, ms = 30_000) => {
  for (let t = 0; t < ms; t += 100) {
    if (await js(`(() => { try { return !!(${expr}) } catch { return false } })()`)) return
    await sleep(100)
  }
  throw new Error(`never true: ${expr}`)
}
/** The centre of the first element matching `sel` (CSS px), scrolled into view. */
const centre = async (sel) => {
  const r = await js(`(() => { const el = document.querySelector(${JSON.stringify(sel)}); if (!el) return null;
    el.scrollIntoView({ block: 'nearest' }); const b = el.getBoundingClientRect(); return [b.x + b.width / 2, b.y + b.height / 2] })()`)
  if (r === null) throw new Error(`no element ${sel}`)
  return r
}
const hover = async (sel) => {
  const [x, y] = await centre(sel)
  await send('Input.dispatchMouseEvent', { type: 'mouseMoved', x, y })
}
const click = async (sel) => {
  const [x, y] = await centre(sel)
  await send('Input.dispatchMouseEvent', { type: 'mouseMoved', x, y })
  await send('Input.dispatchMouseEvent', { type: 'mousePressed', x, y, button: 'left', clickCount: 1 })
  await send('Input.dispatchMouseEvent', { type: 'mouseReleased', x, y, button: 'left', clickCount: 1 })
}
/** Clicks the `nth` button whose text is `text` (0-based). */
const clickText = async (text, nth = 0) => {
  const ok = await js(`(() => { const b = [...document.querySelectorAll('button')].filter((x) => x.textContent.trim() === ${JSON.stringify(text)})[${nth}];
    if (!b) return false; b.setAttribute('data-shot-target', ''); return true })()`)
  if (!ok) throw new Error(`no button ${text}`)
  await click('[data-shot-target]')
  await js(`document.querySelector('[data-shot-target]')?.removeAttribute('data-shot-target')`)
}
/** Sends a sentence to Your AI and waits until its answer stands (streamed in, SOURCES drawn). */
const ask = async (sentence) => {
  await js(`window.__cortexAi.getState().send(${JSON.stringify(sentence)})`)
  await waitFor('window.__cortexAi.getState().busy === false && window.__cortexAi.getState().messages.every((m) => !m.pending)', 60_000)
  // the answer streams in, then the canvas's quote and lines fade (09 §9.7–9.8)
  await sleep(5500)
}
const open = async (hash, [w, h] = [1440, 900]) => {
  await send('Emulation.setDeviceMetricsOverride', { width: w, height: h, deviceScaleFactor: 2, mobile: false })
  await send('Page.navigate', { url: 'about:blank' })
  await sleep(200)
  await send('Page.navigate', { url: `${base}#motion=full&${hash}` })
  await waitFor('window.__cortexReady === true', 90_000)
  // the status line (DEMO CORPUS) has the service's answer
  await waitFor('window.__cortexStore === undefined || window.__cortexStore.getState().status !== null', 60_000)
  await sleep(2500)
}
/** The chat of Your AI at its end (a step's answer in view, not the one before). */
const chatToEnd = async () => {
  await js(`(() => { const l = document.querySelector('[role="log"]'); if (l) l.scrollTop = l.scrollHeight })()`)
  await sleep(300)
}
/** Text scrambles (help texts, banners: 09 §9.10, at most ~1 s) have settled: no scrambling glyph
 *  changes the page's text between two looks 600 ms apart. */
const settle = async () => {
  let last = ''
  for (let i = 0; i < 20; i++) {
    const now = await js('document.body.innerText')
    if (now === last) return
    last = now
    await sleep(600)
  }
}
const shot = async (name) => {
  await settle()
  const r = await send('Page.captureScreenshot', { format: 'png' })
  writeFileSync(join(out, `${name}.png`), Buffer.from(r.result.data, 'base64'))
  console.log(`${out}/${name}.png`)
}
/** The Recall Log's page has arrived from the service (a debug service under load can take seconds). */
const logLoaded = () =>
  waitFor('window.__cortexYou.log.getState().page !== null && window.__cortexYou.log.getState().loading === false', 60_000)
const memLoaded = () =>
  waitFor('window.__cortexYou.memory.getState().data !== null || window.__cortexYou.memory.getState().error !== null', 60_000)
const setupLoaded = () => waitFor('window.__cortexSetup.getState().data !== null', 60_000)
const UNIFOLIO = `ent_${'1'.padStart(26, '0')}`
const AI = 'window.__cortexAi'
const MERGE = 'When did I first write about the merge queue?'

// ---------------- the scenes ----------------
const scenes = {
  // Your AI (08 §5.9, §3.11, §3.15)
  'ai-empty': async () => {
    await open('ai')
    await shot('ai-empty')
  },
  'ai-answer': async () => {
    await open('ai')
    await ask(MERGE)
    await shot('ai-answer')
  },
  'ai-again': async () => {
    // the same question twice in one chat: the same answer, word for word
    await open('ai')
    await ask(MERGE)
    await ask(MERGE)
    const same = await js(`(() => { const m = ${AI}.getState().messages.filter((x) => x.role === 'ai'); return m.length === 2 && m[0].text === m[1].text })()`)
    if (!same) throw new Error('the same question answered differently')
    await shot('ai-again')
  },
  'ai-show': async () => {
    // a topic the record has nothing about in that period: the banner does not claim it
    await open('ai')
    await ask('Show me everything about my render queue from last spring')
    await shot('ai-show')
  },
  'ai-show-hits': async () => {
    await open('ai')
    await ask('Show me everything about the merge queue from last spring')
    await shot('ai-show-hits')
  },
  'ai-actions': async () => {
    await open('ai')
    await ask('Show me everything about the merge queue from last spring')
    await js(`${AI}.getState().setTab('actions')`)
    await sleep(600)
    await shot('ai-actions')
  },
  'ai-narrow': async () => {
    await open('ai', [1024, 768])
    await ask(MERGE)
    await shot('ai-narrow')
  },
  'ai-banner-stack': async () => {
    await open('ai')
    // three actions inside one banner life (12 s): the newest shows, "+2" opens the other two
    for (const t of ['Show me the clusters', 'Show me the merge queue from last spring', 'Show me everything about the sqlite schema']) {
      await js(`window.__cortexAi.getState().send(${JSON.stringify(t)})`)
      await waitFor('window.__cortexAi.getState().busy === false', 60_000)
    }
    await sleep(1500)
    await click('[aria-label$="more actions"]')
    await sleep(500)
    await shot('ai-banner-stack')
  },
  'ai-undoing': async () => {
    // "Undoing…": set while the undo of the newest action runs (it is over in one frame here)
    await open('ai')
    await ask('Show me everything about the merge queue from last spring')
    await js(`${AI}.setState((st) => ({ banners: st.banners.map((b, i) => (i === 0 ? { ...b, state: 'undoing' } : b)) }))`)
    await sleep(300)
    await shot('ai-undoing')
  },
  'ai-undone': async () => {
    await open('ai')
    await ask('Show me everything about the merge queue from last spring')
    await click('[role="status"] button:not([aria-label])')
    await sleep(700)
    await shot('ai-undone')
  },
  'ai-undo-failed': async () => {
    // set in the store: a window action's undo cannot fail on a running service
    await open('ai')
    await ask('Show me everything about the merge queue from last spring')
    await js(`${AI}.setState((st) => ({ banners: st.banners.map((b, i) => (i === 0 ? { ...b, state: 'failed', reason: 'The folder was changed since.' } : b)) }))`)
    await sleep(300)
    await shot('ai-undo-failed')
  },
  'ai-error': async () => {
    // the service stops answering mid-question: what the person sees
    await open('ai')
    await js(`(() => { const f = window.fetch; window.fetch = (u, i) => (String(u).includes('/api/ask') ? Promise.resolve(new Response(JSON.stringify({ error: { code: 'CORTEX_UNAVAILABLE', message: 'not running' } }), { status: 503, headers: { 'Content-Type': 'application/json' } })) : f(u, i)) })()`)
    await ask(MERGE)
    await shot('ai-error')
  },
  'ai-not-set-up': async () => {
    await open('ai')
    await js(`(() => { const f = window.fetch; window.fetch = (u, i) => (String(u).includes('/api/ask') ? Promise.resolve(new Response(JSON.stringify({ error: { code: 'NO_PROVIDER', message: 'no provider' } }), { status: 409, headers: { 'Content-Type': 'application/json' } })) : f(u, i)) })()`)
    await ask('What is my rhythm?')
    await shot('ai-not-set-up')
  },
  'ai-budget': async () => {
    await open('ai')
    await js(`(() => { const f = window.fetch; window.fetch = (u, i) => (String(u).includes('/api/ask') ? Promise.resolve(new Response(JSON.stringify({ error: { code: 'BUDGET_EXCEEDED', message: 'budget' } }), { status: 402, headers: { 'Content-Type': 'application/json' } })) : f(u, i)) })()`)
    await ask('What is my rhythm?')
    await shot('ai-budget')
  },
  'ai-local-only': async () => {
    // the answer as the service would mark it with a local-only space left out (set in the store)
    await open('ai')
    await ask(MERGE)
    await js(`${AI}.setState((st) => ({ messages: st.messages.map((m) => (m.answer ? { ...m, answer: { ...m.answer, left_out: ['Medical'] } } : m)) }))`)
    await sleep(400)
    await shot('ai-local-only')
  },
  'ai-hover': async () => {
    await open('ai')
    await ask(MERGE)
    await hover('[role="log"] [data-pending]:not([data-pending="true"]), [role="log"] > div > div:last-child')
    await sleep(300)
    await shot('ai-hover')
  },
  'ai-model': async () => {
    // a model chosen in the dropdown and named in the message head; this build's Ask runs No AI and no
    // AI may be called for screenshots, so the model and its answer are set in the store
    await open('ai')
    await ask(MERGE)
    await js(`${AI}.setState((st) => ({ model: 'claude-sonnet-4.5', messages: st.messages.map((m) => (m.role === 'ai' ? { ...m, model: 'claude-sonnet-4.5', text: m.text.replace(/^First mention: ([^,]+), in your own words \\[1\\]\\./, 'You first wrote about the merge queue on $1 [1], when you set it up for the app repo.').replace('Closest passages in your record:', 'You came back to it later:') } : m)) }))`)
    await sleep(6000)
    await shot('ai-model')
  },

  // Tutorial (08 §5.17): every step on a fresh demo record (the service builds it anew at each
  // start), its result with the chat at its end, its Undo with "Undone." on the banner, the closing line
  tutorial: async () => {
    await open('page=learn')
    await waitFor(`document.body.innerText.includes('Start the tutorial')`)
    await settle()
    await shot('learn')
    await clickText('Start the tutorial')
    await waitFor('document.querySelector(\'[aria-label="Tutorial"]\') !== null', 180_000)
    await waitFor('window.__cortexReady === true', 120_000)
    await sleep(9000)
    await settle()
    await shot('tutorial')
    for (let i = 0; i < 6; i++) {
      const n = String(i + 1)
      const before = await js(`${AI}.getState().messages.length`)
      await js(`(() => { const b = [...document.querySelectorAll('[aria-label="Tutorial"] button')].find((x) => x.textContent.trim().startsWith('Try it')); b.setAttribute('data-shot-target', ''); return true })()`)
      await click('[data-shot-target]')
      await js(`document.querySelector('[data-shot-target]')?.removeAttribute('data-shot-target')`)
      await waitFor(`${AI}.getState().messages.length >= ${String(before)} + 2 && ${AI}.getState().busy === false && ${AI}.getState().messages.every((m) => !m.pending)`, 120_000)
      // the answer streams, its lines fade, a new form lands
      await sleep(i === 1 || i === 4 ? 7000 : 5500)
      await chatToEnd()
      await settle()
      await shot(`tutorial-step${n}`)
      // the step's Undo: the banner's when it still stands, else the action line's in the chat
      const undo = await js(`(() => {
        const a = ${AI}.getState().actions[0]
        if (!a || a.undone || a.undo === null) return false
        const b = [...document.querySelectorAll('[role="status"] [data-state="shown"] button')].find((x) => x.textContent.trim().startsWith('Undo') && !x.disabled)
          ?? [...document.querySelectorAll('[role="log"] button')].filter((x) => x.textContent.trim() === 'Undo').pop()
        if (!b) return false
        b.setAttribute('data-shot-target', '')
        return true
      })()`)
      if (undo) {
        // the button's own click (a banner over the canvas may lie on top of the chat's button)
        await js(`(() => { const b = document.querySelector('[data-shot-target]'); b.removeAttribute('data-shot-target'); b.click() })()`)
        await waitFor(`${AI}.getState().actions[0].undone === true`, 30_000).catch(async (e) => {
          console.error(await js(`JSON.stringify({ b: ${AI}.getState().banners.map((x) => [x.state, x.text, x.reason]), a: ${AI}.getState().actions.map((x) => [x.line, x.undone]) })`))
          throw e
        })
        // "Undone." stands 2 s once the backward motion has ended (08 §3.11, 09 §8.4)
        await waitFor('document.querySelector(\'[role="status"] [data-state="undone"]\') !== null', 3_000).catch(() => undefined)
        // the brain back in its form, its labels back, while "Undone." still stands
        await sleep(700)
        await chatToEnd()
        await shot(`tutorial-step${n}-undo`)
        await sleep(2500)
      }
    }
    await sleep(1500)
    await chatToEnd()
    await settle()
    await shot('tutorial-done')
    // back to the record the other scenes are shot on
    await clickText('Leave the tutorial')
    await waitFor(`document.querySelector('[aria-label="Tutorial"]') === null`, 30_000)
    await sleep(1500)
  },

  // Recall Log (08 §5.8)
  'recall-log': async () => {
    // a day of real use: the agents' reads of the seed and two questions of the person in Your AI
    // (critic round 3: today's list was 110 reads of the shot script)
    await open('ai')
    await ask(MERGE)
    await ask('What did I decide about the device clock?')
    await js(`window.__cortexAi.getState().setOpen(false)`)
    await open('page=you&tab=recall_log')
    await logLoaded()
    await shot('recall-log')
  },
  'recall-log-open': async () => {
    // an agent's read opened: what Claude Code was given for a prompt (lessons, passages)
    await open('page=you&tab=recall_log')
    await logLoaded()
    const row = await js(`(() => { const r = [...document.querySelectorAll('[role="grid"] [role="row"][aria-expanded]')].find((x) => x.textContent.includes('Claude Code') && x.textContent.includes('render queue'));
      if (!r) return false; r.setAttribute('data-shot-target', ''); return true })()`)
    if (!row) throw new Error('no read of Claude Code about the render queue today')
    await click('[data-shot-target]')
    await waitFor('document.querySelector(\'pre[aria-label="What the AI was given"]\') !== null', 30_000)
    await sleep(600)
    await shot('recall-log-open')
  },
  'recall-log-open-repeats': async () => {
    // Your AI's merge-queue read opened, scrolled to a passage handed over once with "(said … more times)"
    await open('page=you&tab=recall_log')
    await logLoaded()
    const row = await js(`(() => { const r = [...document.querySelectorAll('[role="grid"] [role="row"][aria-expanded]')].find((x) => x.textContent.includes('Your AI') && x.textContent.includes('merge queue'));
      if (!r) return false; r.setAttribute('data-shot-target', ''); return true })()`)
    if (!row) throw new Error('no read of Your AI about the merge queue today')
    await click('[data-shot-target]')
    await waitFor('document.querySelector(\'pre[aria-label="What the AI was given"]\') !== null', 30_000)
    await sleep(500)
    const said = await js(`(() => {
      const p = document.querySelector('pre[aria-label="What the AI was given"]')
      if (!p) return false
      const w = document.createTreeWalker(p, NodeFilter.SHOW_TEXT)
      for (let n = w.nextNode(); n !== null; n = w.nextNode()) {
        const i = n.textContent.indexOf('(said ')
        if (i < 0) continue
        const r = document.createRange(); r.setStart(n, i); r.setEnd(n, n.textContent.indexOf(')', i) + 1)
        // the words marked as a selection, so the repeat is what the eye finds
        const sel = window.getSelection(); sel.removeAllRanges(); sel.addRange(r)
        n.parentElement.scrollIntoView({ block: 'center' })
        return true
      }
      return false
    })()`)
    if (!said) throw new Error('recall-log-open-repeats: no repeated passage in this block')
    await sleep(400)
    await shot('recall-log-open-repeats')
  },
  'recall-log-30d': async () => {
    await open('page=you&tab=recall_log')
    // the agents' reads of the last 30 days (Your AI's many reads of today left out by the client filter)
    await js(`window.__cortexYou.log.setState({ range: '30d', client: 'claude-code' })`)
    await js(`window.__cortexYou.log.getState().load()`)
    await sleep(300)
    await logLoaded()
    await sleep(400)
    await shot('recall-log-30d')
  },
  'recall-log-narrow': async () => {
    await open('page=you&tab=recall_log', [1024, 768])
    await logLoaded()
    await shot('recall-log-narrow')
  },
  'recall-log-tips': async () => {
    await open('page=you&tab=recall_log')
    await js(`window.__cortexYou.log.getState().setRange('7d')`)
    await sleep(300)
    await logLoaded()
    // a read over the 300 ms budget, if this record has one (round 3: none in these 7 days)
    if (await js(`document.querySelector('[data-tip^="Over budget"]') !== null`)) {
      await hover('[data-tip^="Over budget"]')
      await sleep(300)
      await shot('recall-log-over')
    } else console.error('recall-log-over: no read over budget in these 7 days')
    await hover('[role="grid"] [role="row"][aria-expanded] [data-tip^="Gave"]')
    await sleep(300)
    await shot('recall-log-gave')
  },
  'recall-log-client': async () => {
    await open('page=you&tab=recall_log')
    await logLoaded()
    await click('button[aria-haspopup], [aria-label="Client"]')
    await sleep(500)
    await shot('recall-log-client')
  },
  'recall-log-search': async () => {
    await open('page=you&tab=recall_log')
    await js(`window.__cortexYou.log.getState().setRange('30d')`)
    await js(`window.__cortexYou.log.getState().setQ('render queue')`)
    await sleep(800)
    await logLoaded()
    await shot('recall-log-search')
  },
  'recall-log-empty': async () => {
    // a record no AI has read yet: a fresh, empty record (the service started on target/p4empty,
    // `--empty`), the page's real empty state
    await open('page=you&tab=recall_log')
    await logLoaded()
    const reads = await js('window.__cortexYou.log.getState().page.rows.length')
    if (reads !== 0) throw new Error('this record has reads: start the service on the empty record')
    await settle()
    await shot('recall-log-empty')
  },
  'you-lessons': async () => {
    // the lessons loaded, each with its counters (critic round 2: the page was shot while loading)
    await open('page=you&tab=lessons')
    await waitFor(`document.body.innerText.includes('×') && document.querySelector('[class*="loadLine"]') === null`, 60_000)
    await sleep(600)
    await shot('you-lessons')
  },

  // Memory Inspector (08 §5.10)
  memory: async () => {
    await open(`page=you&tab=memory&entity=${UNIFOLIO}`)
    await memLoaded()
    await sleep(400)
    await shot('memory')
  },
  'memory-all': async () => {
    await open(`page=you&tab=memory&entity=${UNIFOLIO}`)
    await memLoaded()
    await sleep(400)
    await js(`window.__cortexYou.memory.getState().setAll(true)`)
    await sleep(500)
    await shot('memory-all')
  },
  'memory-edit': async () => {
    // Edit inline (08 §5.10): the object of the first fact that holds is a field; Save writes a new fact
    await open(`page=you&tab=memory&entity=${UNIFOLIO}`)
    await memLoaded()
    await sleep(400)
    await clickText('Edit', 0)
    await sleep(300)
    await js(`(() => { const i = document.querySelector('input[aria-label^="New value for"]'); const set = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set; set.call(i, 'per seat, billed yearly'); i.dispatchEvent(new Event('input', { bubbles: true })) })()`)
    await sleep(400)
    await shot('memory-edit')
  },
  'memory-forget': async () => {
    // Forget (08 §5.10): the modal says what happens before anything does
    await open(`page=you&tab=memory&entity=${UNIFOLIO}`)
    await memLoaded()
    await sleep(400)
    await clickText('Forget', 0)
    await waitFor('document.querySelector(\'[role="dialog"]\') !== null', 30_000)
    await sleep(500)
    await shot('memory-forget')
  },
  'memory-empty': async () => {
    await open(`page=you&tab=memory&entity=ent_${'3'.padStart(26, '0')}`)
    await memLoaded()
    await sleep(400)
    await shot('memory-empty')
  },
  'memory-narrow': async () => {
    await open(`page=you&tab=memory&entity=${UNIFOLIO}`, [1024, 768])
    await memLoaded()
    await sleep(400)
    await shot('memory-narrow')
  },

  // Set-Up (08 §5.32)
  setup: async () => {
    await open('page=setup')
    await setupLoaded()
    await sleep(400)
    await shot('setup')
  },
  'setup-diff': async () => {
    await open('page=setup')
    await setupLoaded()
    await sleep(400)
    // the hooks' change to Claude Code's settings and Claude Code's MCP entry (long lines and paths)
    await clickText('Show change', 0)
    await clickText('Show change', 1)
    await sleep(2500)
    // the first diff from its path header on, just under the sticky head
    await js(`(() => { const p = document.querySelector('[data-page="setup"]'); const pre = p.querySelector('pre[aria-label^="Change to"]');
      const head = p.querySelector('header'); p.scrollTop += pre.getBoundingClientRect().top - head.getBoundingClientRect().bottom - 48 })()`)
    await sleep(400)
    await shot('setup-diff')
  },
  'setup-running': async () => {
    // the run between two steps (the steps take milliseconds here): set in the store
    await open('page=setup')
    await setupLoaded()
    await sleep(400)
    await js(`(() => { const st = window.__cortexSetup.getState(); window.__cortexSetup.setState({ running: true, steps: [
      { key: 'record', text: 'Create the record and its key', required: true, state: 'done' },
      { key: 'service', text: 'Start the background service', required: true, state: 'done' },
      { key: 'servers', text: 'Check the local servers (127.0.0.1)', required: true, state: 'done' },
      { key: 'command', text: 'Install the cortex command', required: false, state: 'done', note: '~/.local/bin/cortex' },
      { key: 'hooks', text: 'Add the Claude Code hooks', required: false, state: 'running' },
      { key: 'agent:codex', text: 'Connect Codex CLI', required: false, state: 'waiting' },
    ] }) })()`)
    await sleep(600)
    await js(`document.querySelector('[aria-label="Set-up steps"]').scrollIntoView({ block: 'end' })`)
    await sleep(300)
    await shot('setup-running')
  },
  'setup-error': async () => {
    // one agent's config cannot be written (the service refuses): the row says why, the run goes on
    await open('page=setup')
    await setupLoaded()
    await sleep(400)
    await js(`(() => { const f = window.fetch; window.fetch = (u, i) => (String(u).includes('/agents/codex/config/apply') ? Promise.resolve(new Response(JSON.stringify({ error: { code: 'INTERNAL', message: 'The written file did not parse; the backup was put back.' } }), { status: 500, headers: { 'Content-Type': 'application/json' } })) : f(u, i)) })()`)
    await click('[data-page="setup"] button[class*="primary"]')
    await waitFor('window.__cortexSetup.getState().running === false && window.__cortexSetup.getState().steps.length > 0', 60_000)
    await sleep(1200)
    await js(`(() => { const p = document.querySelector('[data-page="setup"]'); p.scrollTop = p.scrollHeight })()`)
    await sleep(400)
    await shot('setup-error')
  },
  'setup-run': async () => {
    await open('page=setup')
    await setupLoaded()
    await sleep(400)
    await click('[data-page="setup"] button[class*="primary"]')
    await waitFor('window.__cortexSetup.getState().running === false && window.__cortexSetup.getState().steps.length > 0', 60_000)
    await sleep(1200)
    // scrolled to the end of the run: wordmark and title stay above the list, nothing cut under them
    await js(`(() => { const p = document.querySelector('[data-page="setup"]'); p.scrollTop = p.scrollHeight })()`)
    await sleep(400)
    await shot('setup-run')
    // the same clean first run from the top: "cortex is set up", "Installed:", the agents CONNECTED
    await js(`document.querySelector('[data-page="setup"]').scrollTop = 0`)
    await sleep(400)
    await shot('setup-done')
  },
  'setup-disconnect': async () => {
    // after a run, Set Up opened again with Claude Code switched off: WILL DISCONNECT
    await open('page=setup')
    await setupLoaded()
    await sleep(400)
    const ok = await js(`(() => { const t = document.querySelector('[role="switch"][aria-label="Claude Code connected"]'); if (!t || t.getAttribute('aria-checked') !== 'true') return false; t.click(); return true })()`)
    if (!ok) throw new Error('Claude Code is not connected: run setup-run first')
    await sleep(500)
    await js(`document.querySelector('[role="switch"][aria-label="Claude Code connected"]').scrollIntoView({ block: 'center' })`)
    await sleep(400)
    await shot('setup-disconnect')
  },
  'setup-none': async () => {
    // a Mac without any AI agent: the service finds none (the invented home has some, so set in the store)
    await open('page=setup')
    await setupLoaded()
    await sleep(400)
    await js(`(() => { const d = window.__cortexSetup.getState().data; window.__cortexSetup.setState({ data: { ...d, agents: d.agents.map((a) => ({ ...a, found: false })) } }) })()`)
    await sleep(300)
    await shot('setup-none')
  },
  'setup-narrow': async () => {
    await open('page=setup', [1024, 768])
    await setupLoaded()
    await sleep(400)
    await click('[data-page="setup"] button[class*="primary"]')
    await waitFor('window.__cortexSetup.getState().running === false && window.__cortexSetup.getState().steps.length > 0', 60_000)
    await sleep(1000)
    await js(`document.querySelector('[data-page="setup"]').scrollTop = 0`)
    await sleep(300)
    await shot('setup-narrow')
  },
}

let failed = 0
for (const [name, run] of Object.entries(scenes)) {
  if (only.length > 0 && !only.includes(name)) continue
  try {
    await run()
  } catch (e) {
    failed++
    console.error(`${name}: ${e.message}`)
  }
}
quit(failed > 0 ? 1 : 0)
