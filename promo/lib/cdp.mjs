// Headless Chrome on the real GPU over the DevTools protocol, as the film tools of scripts/ use it
// (scripts/demo.mjs, scripts/p6a_shots.mjs): one browser per run, its own throw-away profile.
import { spawn } from 'node:child_process'
import { existsSync, mkdtempSync, readFileSync, rmSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

const CHROME = '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome'
const sleep = (ms) => new Promise((r) => setTimeout(r, ms))

export async function launch({ width, height }) {
  const profile = mkdtempSync(join(tmpdir(), 'cxpromo-'))
  const chrome = spawn(
    CHROME,
    [
      '--headless=new',
      '--use-angle=metal',
      '--ignore-gpu-blocklist',
      '--hide-scrollbars',
      '--force-color-profile=srgb',
      '--remote-debugging-port=0',
      `--user-data-dir=${profile}`,
      `--window-size=${width},${height}`,
      'about:blank',
    ],
    { stdio: 'ignore' },
  )
  let port = 0
  for (let i = 0; i < 150 && !port; i++) {
    const f = join(profile, 'DevToolsActivePort')
    if (existsSync(f)) port = Number(readFileSync(f, 'utf8').split('\n')[0])
    else await sleep(100)
  }
  if (!port) throw new Error('Chrome did not start')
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
    if (r.result?.exceptionDetails) throw new Error(`page error: ${JSON.stringify(r.result.exceptionDetails).slice(0, 500)}`)
    return r.result?.result?.value
  }
  const waitFor = async (expr, ms = 60_000, tick = null) => {
    const t0 = Date.now()
    while (Date.now() - t0 < ms) {
      if (await js(`(() => { try { return !!(${expr}) } catch { return false } })()`)) return true
      if (tick !== null) await tick()
      await sleep(100)
    }
    return false
  }
  const screenshot = async (format = 'png') => {
    const r = await send('Page.captureScreenshot', format === 'jpeg' ? { format, quality: 94 } : { format })
    if (!r.result?.data) throw new Error(`screenshot failed: ${JSON.stringify(r).slice(0, 300)}`)
    return Buffer.from(r.result.data, 'base64')
  }
  const close = () => {
    try {
      chrome.kill('SIGKILL')
    } catch {}
    Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, 600)
    try {
      rmSync(profile, { recursive: true, force: true, maxRetries: 5, retryDelay: 200 })
    } catch {}
  }
  return { send, js, waitFor, screenshot, close, pid: chrome.pid }
}
