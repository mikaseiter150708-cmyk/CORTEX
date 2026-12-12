#!/usr/bin/env node
// Memory check of spec/20_wenig_ram.md: starts the service and the app on an invented demo record,
// plays the scenarios of §2 and adds up `phys_footprint` over every process of the app
// (scripts/ram_family.py: service, app, the WebKit helpers the app is responsible for, MCP bridges).
//
//   node scripts/ramcheck.mjs                       measure, print a table
//   node scripts/ramcheck.mjs --write --label after add the run to docs/RAM.md
//   node scripts/ramcheck.mjs --check               exit 1 when a measured scenario is over budget
//   --profile release|debug   binaries to measure (default release: what is shipped)
//   --records N               size of the demo record (default 100000, the size the budgets are for)
//   --scenarios a,b           subset of: background, idle, load, hidden, round, closed, reopen, startfilm
//                             (and, only when asked for: builtin_job, spec 22 §5 — the built-in AI's
//                             benchmark job with a model of .dev-home/models, `--builtin-model NAME`;
//                             it needs `--profile debug` with a service built with
//                             `--features cortex/dev-identity` and the release helper with llama.cpp,
//                             see docs/BUILTIN_AI.md)
//                             (and, only when asked for and never part of --check: reopenboot, the
//                             reopen as it was before the saved picture — the boot plays again — and
//                             reopenwarm, the reopen with WebKit's GPU and Networking processes left
//                             running after the close, which costs 24 MB in the background)
//   --home DIR  --port N      record folder and port of the measured service (never the dev service)
//
// The window opens without taking the focus. Values are MiB as Activity Monitor shows them.
import { spawn, execFileSync, spawnSync } from 'node:child_process'
import { existsSync, mkdirSync, readFileSync, writeFileSync, appendFileSync, rmSync, statSync, linkSync } from 'node:fs'
import { dirname, join, resolve, sep } from 'node:path'
import { fileURLToPath } from 'node:url'
import os from 'node:os'

const root = resolve(dirname(fileURLToPath(import.meta.url)), '..')
const args = process.argv.slice(2)
const opt = (k, d) => {
  const i = args.indexOf(`--${k}`)
  return i >= 0 ? args[i + 1] : d
}
const has = (k) => args.includes(`--${k}`)
const profile = opt('profile', 'release')
const records = Number(opt('records', '100000'))
const importRun = (opt('scenarios', '') ?? '').split(',').includes('import')
const home = resolve(root, opt('home', importRun ? 'target/ram-import-home' : `target/ram-home-${records}`))
const port = Number(opt('port', '7789'))
const label = opt('label', 'run')
const bin = (name) => join(root, 'target', profile, name)
const MiB = 1024 * 1024
const sleep = (ms) => new Promise((r) => setTimeout(r, ms))

/** Budgets of 20 §2 in MiB. `kind`: rest = mean after 10 s of rest, peak = highest sample. */
const BUDGETS = {
  background: { budget: 45, kind: 'rest', what: 'Background: window closed, service only' },
  idle: { budget: 220, kind: 'rest', what: 'Window open, brain at rest' },
  load: { budget: 300, kind: 'peak', what: 'Window open, full load (morph, shockwave, search, panels)' },
  hidden: { budget: 130, kind: 'rest', what: 'Window minimised (after 5 s)' },
  round: { budget: 10, kind: 'growth', what: 'All forms in turn: growth from round 3 to round 5' },
  import: { budget: 200, kind: 'over_rest', what: 'Import of a ChatGPT export: service peak over its rest value' },
  // 20 §3.1, tests 2 and 3: the window's life. "closed" is the background with the app running.
  closed: { budget: 45, kind: 'rest', what: 'Window closed for 10 s: service and menu-bar app' },
  reopen: { budget: 400, kind: 'time', what: 'Window opened again: until the brain stands as it was left' },
  // spec 21 §8, test 14: the start film's peak (full-load budget), and the rest 10 s after act E
  startfilm: { budget: 300, kind: 'peak', what: 'Start film: peak from the first frame to the end of act E' },
  startfilmrest: { budget: 220, kind: 'rest', what: 'Start film: 10 s after act E (atlas and paths released)' },
  reopenboot: { budget: 400, kind: 'time', what: 'Window opened again the old way (boot plays again)' },
  reopenwarm: { budget: 400, kind: 'time', what: 'Window opened again with WebKit GPU and Network left running' },
  // spec 22 §5 and test 8: peak over the rest value ≤ model file + 350 MB; 70 s after the end no
  // cortex-llm any more and the rest value again
  builtin_job: { budget: 350, kind: 'over_model', what: 'Built-in AI working: peak over rest beyond the model file' },
}
/** spec 22 §5: what the built-in AI may hold beyond its model file while it works (MB). */
const BUILTIN_EXTRA_MB = 350
/** spec 22 test 8: seconds after the job's end by which the helper is gone and the rest value back. */
const BUILTIN_GONE_S = 70
const builtinRun = (opt('scenarios', '') ?? '').split(',').includes('builtin_job')
/** After the close the WebKit processes must be gone within this many ms (20, test 2). */
const GONE_MS = 2000
/** Scenarios of 20 §2 this script cannot play yet, with the reason (shown in every report). */
const NOT_YET = [
  ['Each `cortex mcp` bridge ≤ 4 MB', '`cortex mcp` is built in phase 4'],
  ['Record with 1,000,000 entries, brain at rest ≤ 320 MB', 'needs a generated record of that size (a long run, to be announced)'],
  ['Import of a 1 GB ChatGPT export: service + ≤ 200 MB', 'needs an empty record of its own: run it alone with `--scenarios import` (about 12 minutes)'],
  ['Embedding job + ≤ 70 MB, back to rest after 60 s', 'no embedding model is bundled yet'],
  ['Transcription only loaded during the job', 'transcription is built in phase 6'],
  ['8 hours open: end ≤ start + 25 MB', 'an 8-hour run, to be announced'],
]

const env = {
  ...process.env,
  // the built-in AI's helper with llama.cpp: the release binary (a debug service may name it); the
  // benchmark is the person's (spec 23): a debug service built with `dev-identity` takes this
  // script's command line as the person on its invented record
  ...(builtinRun ? { CORTEX_LLM_HELPER: join(root, 'target', 'release', 'cortex-llm'), CORTEX_DEV_CALLER: 'human' } : {}),
  CORTEX_HOME: home,
  CORTEX_KEY_SOURCE: 'file',
  CORTEX_DEV: '1',
  CORTEX_DEMO_CORPUS: join(root, 'target', `ram-corpus-${records}.ndjson`),
  CORTEX_DISCOVERY_HOME: join(home, 'home'), // an invented, empty home: nothing of the person is looked at
}

function family() {
  const out = spawnSync('python3', [join(root, 'scripts/ram_family.py'), '--home', home], { encoding: 'utf8' })
  try {
    return JSON.parse(out.stdout)
  } catch {
    return { total: 0, processes: [] }
  }
}

const byRole = (f) => {
  const m = {}
  for (const p of f.processes) m[p.role] = (m[p.role] ?? 0) + p.bytes
  return m
}

/** Sample the family every 250 ms for `ms`; returns the samples. */
async function sample(ms) {
  const out = []
  const t0 = Date.now()
  while (Date.now() - t0 < ms) {
    const t = Date.now()
    out.push({ at: t - t0, ...family() })
    await sleep(Math.max(0, 250 - (Date.now() - t)))
  }
  return out
}

const mean = (xs) => (xs.length === 0 ? 0 : xs.reduce((a, b) => a + b, 0) / xs.length)
function summary(samples) {
  // a sample without the service is a failed measurement, never a small number
  if (samples.length === 0 || samples.some((s) => !s.processes.some((p) => p.role === 'service')))
    throw new Error('the service was not found among the processes: nothing was measured')
  const totals = samples.map((s) => s.total)
  const roles = {}
  for (const s of samples) for (const [r, b] of Object.entries(byRole(s))) (roles[r] ??= []).push(b)
  return {
    mean: mean(totals) / MiB,
    peak: Math.max(0, ...totals) / MiB,
    roles: Object.fromEntries(Object.entries(roles).map(([r, xs]) => [r, mean(xs) / MiB])),
    rolesPeak: Object.fromEntries(Object.entries(roles).map(([r, xs]) => [r, Math.max(...xs) / MiB])),
  }
}

let service = null
async function startService() {
  mkdirSync(join(home, 'home'), { recursive: true })
  service = spawn(bin('cortex'), ['daemon', '--port', String(port)], { env, stdio: 'ignore' })
  for (let i = 0; i < 300; i++) {
    if (existsSync(join(home, 'api.port'))) {
      const p = readFileSync(join(home, 'api.port'), 'utf8').trim()
      try {
        const r = await fetch(`http://127.0.0.1:${p}/api/health`)
        if (r.status > 0) return Number(p)
      } catch {
        /* not up yet */
      }
    }
    await sleep(200)
  }
  throw new Error('the service did not start (is the record folder path short enough for its socket?)')
}

const cli = (...a) => execFileSync(bin('cortex'), a, { env, encoding: 'utf8', maxBuffer: 64 * MiB })

async function ensureRecord() {
  const have = JSON.parse(cli('--json', 'status')).counts?.records ?? 0
  if (have >= records * 0.99) return have
  if (!existsSync(env.CORTEX_DEMO_CORPUS)) {
    console.error(`generating a demo corpus of ${records} entries …`)
    execFileSync(bin('cortex-demo'), ['--records', String(records), '--conversations', String(Math.round(records / 25.6)), '--out', env.CORTEX_DEMO_CORPUS], { stdio: 'ignore' })
  }
  console.error('installing the demo record (once per folder) …')
  cli('--timeout', '3600000', 'demo', 'install')
  return JSON.parse(cli('--json', 'status')).counts?.records ?? 0
}

/** Start the app as its own responsible process (see scripts/ram_family.py) and wait for its page. */
async function startApp(test) {
  const out = spawnSync('python3', [join(root, 'scripts/ram_family.py'), '--spawn', bin('cortex-app')], {
    env: { ...env, CORTEX_APP_TEST: test },
    encoding: 'utf8',
  })
  const pid = Number(out.stdout.trim())
  if (!Number.isInteger(pid) || pid <= 0) throw new Error(`the app did not start: ${out.stderr}`)
  for (let i = 0; i < 240; i++) {
    if (family().processes.some((p) => p.role === 'web_content')) return pid
    await sleep(250)
  }
  throw new Error('the window of the app did not appear within a minute')
}
async function stopApp(pid) {
  const quiet = () => !family().processes.some((p) => p.role !== 'service' && p.role !== 'mcp')
  try {
    process.kill(pid, 'SIGTERM')
  } catch {
    /* already gone */
  }
  for (let i = 0; i < 40; i++) {
    if (quiet()) return
    await sleep(250)
  }
  try {
    process.kill(pid, 'SIGKILL')
  } catch {
    /* already gone */
  }
  await sleep(1500)
}

/** The marks file of a scenario (`CORTEX_APP_TEST=marks=…`): the app writes every instant of its
 *  window's life there, one JSON object per line. */
const marksFile = (name) => join(root, 'target', `ram-marks-${name}-${port}.jsonl`)
function readMarks(file) {
  if (!existsSync(file)) return []
  return readFileSync(file, 'utf8')
    .split('\n')
    .filter((l) => l.trim() !== '')
    .map((l) => {
      try {
        return JSON.parse(l)
      } catch {
        return null
      }
    })
    .filter((m) => m !== null)
}
async function waitMark(file, pred, ms, what) {
  const t0 = Date.now()
  while (Date.now() - t0 < ms) {
    const m = readMarks(file).find(pred)
    if (m !== undefined) return m
    await sleep(50)
  }
  throw new Error(`the app never reported "${what}" (${file})`)
}
const freshMarks = (name) => {
  const file = marksFile(name)
  for (const f of [file, `${file}.before.png`, `${file}.after.png`]) rmSync(f, { force: true })
  return file
}

/** Mean SSIM of two pictures (ffmpeg), or null when it cannot be told. */
function ssim(a, b) {
  if (!existsSync(a) || !existsSync(b)) return null
  const out = spawnSync('ffmpeg', ['-hide_banner', '-i', a, '-i', b, '-lavfi', 'ssim', '-f', 'null', '-'], { encoding: 'utf8' })
  const m = /All:([0-9.]+)/.exec(`${out.stderr}`)
  return m === null ? null : Number(m[1])
}

/** What must be the same after a reopen: area, form and its settings, panels, search, record. */
const WHERE = ['page', 'filesTab', 'form', 'spec', 'drawer', 'lens', 'query', 'selected']
/** Differences between the state the window closed with and the one it stands in again. The camera
 *  may have turned on by the frames in between (idle turning: 0.035 rad/s), nothing else may differ. */
function stateDiff(before, after) {
  const out = []
  if (!before || !after) return ['no state reported']
  for (const k of WHERE) if (JSON.stringify(before[k]) !== JSON.stringify(after[k])) out.push(k)
  const a = before.camera?.goal
  const b = after.camera?.goal
  if (!a || !b) out.push('camera missing')
  else {
    const near = (x, y, tol) => Math.abs(x - y) <= tol
    if (!near(a.yaw, b.yaw, 0.02) || !near(a.pitch, b.pitch, 1e-3)) out.push('camera angle')
    if (!near(a.distance, b.distance, 1e-3 * Math.max(1, a.distance)) || !near(a.fovY, b.fovY, 1e-4)) out.push('camera distance')
    if (a.target.some((v, i) => !near(v, b.target[i], 1e-3)) || !near(a.panX, b.panX, 0.5) || !near(a.panY, b.panY, 0.5)) out.push('camera position')
  }
  return out
}

async function reopen(name, boot, keep = false) {
  const file = freshMarks(name)
  // boot ≈ 2 s, then the page leaves its default picture (#arrange: another form, drawer open, lens
  // folded, camera turned and closer) and rests; closed at 16 s, opened again at 24 s
  const closeAt = 16000
  const openAt = 24000
  const app = await startApp(`unfocused;${boot ? 'boot;' : ''}${keep ? 'keephelpers;' : ''}hash=arrange=clusters&shots;close=${closeAt};reopen=${openAt};marks=${file}`)
  try {
    const flush = await waitMark(file, (m) => m.mark === 'flush', closeAt + 20000, 'flush')
    const asked = await waitMark(file, (m) => m.mark === 'reopen_requested', openAt + 20000, 'reopen_requested')
    const after = (m) => m.t >= asked.t
    const built = await waitMark(file, (m) => m.mark === 'window_built' && after(m), 20000, 'window_built')
    const stands = await waitMark(file, (m) => m.mark === 'brain_stands' && after(m), 30000, 'brain_stands')
    const s = summary(await sample(3000))
    await sleep(1500) // the "after" picture is on its way
    const diff = boot ? [] : stateDiff(flush.info?.state, stands.info?.state)
    if (!boot && flush.info?.layout !== stands.info?.layout) diff.push('particle positions')
    if (!boot && stands.info?.source !== 'snapshot') diff.push(`picture came from "${stands.info?.source}", not the saved one`)
    return {
      ...s,
      ms: stands.t - asked.t,
      windowMs: built.t - asked.t,
      pageMs: stands.info?.at,
      source: stands.info?.source,
      form: stands.info?.state?.form,
      load: os.loadavg()[0], // a time measured on a busy machine says little: the load goes into the report
      diff,
      ssim: boot ? null : ssim(`${file}.before.png`, `${file}.after.png`),
      shots: boot ? null : [`${file}.before.png`, `${file}.after.png`],
    }
  } finally {
    await stopApp(app)
  }
}

/** Whether the window was actually seen (scripts/window_seen.swift): a window that is covered or on
 *  another desktop is hidden for the page, which then lets go of its targets after 5 s (20 §3.3) — a
 *  "window open" value measured like that is the hidden state and says so in the report. */
function seen() {
  const out = spawnSync('swift', [join(root, 'scripts/window_seen.swift')], { encoding: 'utf8' })
  try {
    const w = JSON.parse(out.stdout)
    if (!w.onscreen) return 'not on screen (another desktop): hidden for the page'
    if (w.covered >= 0.999) return 'covered by other windows: hidden for the page'
    return `seen at ${w.scale}x${w.covered > 0.01 ? `, ${Math.round(w.covered * 100)} % covered` : ''}`
  } catch {
    return 'not looked at'
  }
}

/** What the scenarios found, by row of the table (a scenario may fill more than one row). */
const results = {}
const BOOT_MS = 8000 // from the page's process appearing: load, snapshot, boot animation
const REST_MS = 10000 // 20 §1: values are taken after 10 s of rest

const scenarios = {
  async background() {
    await sleep(REST_MS)
    return summary(await sample(5000))
  },
  async idle() {
    const app = await startApp('unfocused')
    await sleep(BOOT_MS + REST_MS)
    const s = summary(await sample(5000))
    s.seen = seen()
    await stopApp(app)
    return s
  },
  async load() {
    const app = await startApp('unfocused;hash=demo=ramload')
    // from the first frame to the end of the scenario (12 s after boot) and a little rest
    const s = summary(await sample(BOOT_MS + 12000 + 4000))
    s.seen = seen()
    await stopApp(app)
    return s
  },
  async hidden() {
    const app = await startApp(`unfocused;minimize=${BOOT_MS + 3000}`)
    await sleep(BOOT_MS + 3000 + 5000 + REST_MS)
    const s = summary(await sample(5000))
    await stopApp(app)
    return s
  },
  async round() {
    // five rounds of 8 forms at 2.4 s; growth is the rest after round 5 against the rest after round 3
    const app = await startApp('unfocused;hash=demo=round')
    const one = 8 * 2.4 * 1000
    const all = await sample(BOOT_MS + 5 * one + 3000)
    const window = (end) => all.filter((x) => x.at > end - 4000 && x.at <= end).map((x) => x.total)
    const r3 = mean(window(BOOT_MS + 3 * one)) / MiB
    const r5 = mean(window(BOOT_MS + 5 * one)) / MiB
    const s = summary(all)
    s.seen = seen()
    await stopApp(app)
    return { ...s, growth: r5 - r3, round3: r3, round5: r5 }
  },
  async closed() {
    // the window rests, then closes the way the person closes it; the app stays (menu-bar item)
    const file = freshMarks('closed')
    const closeAt = BOOT_MS + 4000
    const app = await startApp(`unfocused;close=${closeAt};marks=${file}`)
    try {
      const close = await waitMark(file, (m) => m.mark === 'close_requested', closeAt + 20000, 'close_requested')
      // when is each WebKit process gone? (sampled every ~60 ms, at most 10 s)
      const gone = {}
      const web = ['web_content', 'web_gpu', 'web_network']
      while (Date.now() - close.t < 10000 && web.some((r) => !(r in gone))) {
        const roles = byRole(family())
        for (const r of web) if (!(r in gone) && !(r in roles)) gone[r] = Date.now() - close.t
        await sleep(40)
      }
      await sleep(Math.max(0, REST_MS - (Date.now() - close.t)))
      const s = summary(await sample(5000))
      const destroyed = readMarks(file).find((m) => m.mark === 'window_destroyed')
      return { ...s, gone, saved: destroyed?.info?.saved === true, destroyMs: destroyed ? destroyed.t - close.t : undefined }
    } finally {
      await stopApp(app)
    }
  },
  reopen: () => reopen('reopen', false),
  async startfilm() {
    // the cold start with the film (spec 21): the page plays acts A–E (#demo=startfilm signs in through
    // the flow store, no password on the page); the service's own lock, if it has one, is opened by
    // this script through its API with an invented test password of this record folder only
    const file = freshMarks('startfilm')
    const app = await startApp(`unfocused;hash=demo=startfilm;marks=${file}`)
    try {
      const all = []
      const t0 = Date.now()
      let unlocked = false
      let ended = null
      while (Date.now() - t0 < 60000 && ended === null) {
        all.push(...(await sample(1000)))
        // after the page has asked for the lock (at load), and long before act D
        if (!unlocked && Date.now() - t0 > 2500) unlocked = await openLock()
        ended = readMarks(file).find((m) => m.mark === 'brain_stands') ?? null
      }
      if (ended === null) throw new Error('the film never reached the app (no brain_stands mark)')
      const peak = summary(all)
      await sleep(REST_MS)
      const rest = summary(await sample(5000))
      rest.seen = seen()
      peak.seen = rest.seen
      results.startfilmrest = rest
      return { ...peak, lock: unlocked ? 'opened through the API' : 'no lock in this service' }
    } finally {
      await stopApp(app)
    }
  },
  reopenboot: () => reopen('reopenboot', true),
  reopenwarm: () => reopen('reopenwarm', false, true),
}
/** Opens the measured service's lock (docs/api/lock.md: create a profile once, then unlock), with an
 *  invented password that exists only in this record folder under target/. False: no lock there. */
async function openLock() {
  const token = readFileSync(join(home, 'api.token'), 'utf8').trim()
  const base = `http://127.0.0.1:${readFileSync(join(home, 'api.port'), 'utf8').trim()}/api/lock`
  const post = (path, body) =>
    fetch(`${base}${path}`, { method: 'POST', headers: { 'content-type': 'application/json', 'x-cortex-token': token }, body: JSON.stringify(body) })
  const st = await fetch(base, { headers: { 'x-cortex-token': token } }).catch(() => null)
  if (st === null || st.status === 404) return false
  const cred = { username: 'ramcheck', password: 'ramcheck-film-only' }
  const made = await post('/create', { ...cred, touch_id: false })
  if (made.status !== 409 && made.ok) return true
  return (await post('/unlock', cred)).ok
}

/** Scenarios that only run when named: comparisons, not requirements. */
const ON_REQUEST = ['reopenboot', 'reopenwarm', 'import', 'builtin_job']

/** The export to import: `--export PATH`, or an invented one of `--export-mb` MiB (made once). */
function exportPath() {
  const given = opt('export', null)
  if (given) return resolve(root, given)
  const mb = Number(opt('export-mb', '1024'))
  const zip = opt('export-form', 'zip') !== 'folder'
  const out = join(root, 'target', 'ram-export', `chatgpt-${mb}m${zip ? '.zip' : ''}`)
  if (!existsSync(out)) {
    console.error(`generating an invented ChatGPT export of ${mb} MiB …`)
    execFileSync(bin('cortex-demo'), ['chatgpt-export', '--size-mb', String(mb), '--out', out, ...(zip ? ['--zip'] : [])], { stdio: 'ignore' })
  }
  return out
}

/** Size of the conversations of an export in MiB (unpacked), and its form. */
function exportSize(path) {
  if (statSync(path).isDirectory()) return { mib: statSync(join(path, 'conversations.json')).size / MiB, form: 'folder' }
  const list = spawnSync('unzip', ['-l', path], { encoding: 'utf8' }).stdout ?? ''
  const line = list.split('\n').find((l) => /conversations[^/]*\.json$/.test(l))
  if (line) return { mib: Number(line.trim().split(/\s+/)[0]) / MiB, form: 'ZIP' }
  return { mib: statSync(path).size / MiB, form: 'file' }
}

/** 20 §2 "Import ChatGPT-Export 1 GB": rest value of the service on an empty record, then the import
 * job, sampled every 250 ms until it is done. */
scenarios.import = async function () {
  const path = exportPath()
  const { mib, form } = exportSize(path)
  await sleep(REST_MS)
  const rest = summary(await sample(5000))
  const t0 = Date.now()
  const job = JSON.parse(cli('--json', 'import', 'chatgpt_export', '--path', path)).job
  const state = () => {
    try {
      return JSON.parse(cli('--json', 'jobs')).jobs?.find((j) => j.id === job) ?? {}
    } catch (e) {
      // a busy service may miss one answer; the next poll asks again
      console.error(`jobs: ${String(e?.stderr ?? e?.message ?? e).trim().split('\n')[0]}`)
      return {}
    }
  }
  const all = []
  let last = {}
  for (let i = 0; ; i++) {
    const t = Date.now()
    all.push({ at: t - t0, ...family() })
    if (i % 4 === 3) {
      last = state()
      if (['done', 'failed', 'cancelled'].includes(last.status)) break
    }
    await sleep(Math.max(0, 250 - (Date.now() - t)))
  }
  const seconds = (Date.now() - t0) / 1000
  if (last.status !== 'done') throw new Error(`the import job ended as ${last.status}: ${last.error_code ?? ''} ${last.error ?? ''}`)
  const s = summary(all)
  // the course of the import, one value per second, for the JSON file (--json)
  const course = all.filter((_, i) => i % 4 === 0).map((x) => [Math.round(x.at / 1000), Math.round(x.total / MiB)])
  return { ...s, rest: rest.mean, growth: s.peak - rest.mean, seconds, mib, form, export: path.slice(root.length + 1), stored: last.progress_detail?.stats?.new, course }
}

/** spec 22 §5, test 8: the built-in AI's benchmark job (05 §2.4) on an installed model — the model
 *  file is a hard link of the one in .dev-home/models (no copy, nothing fetched). Rest value, then
 *  the job sampled every 250 ms until it is done, then 70 s later: no helper, the rest value again. */
scenarios.builtin_job = async function () {
  const name = opt('builtin-model', 'ministral-3-3b')
  const cat = JSON.parse(readFileSync(join(root, 'crates/cortex-core/assets/models/builtin_catalog.json'), 'utf8'))
  const e = cat.models.find((m) => m.name === name)
  if (e === undefined) throw new Error(`no model ${name} in the catalogue`)
  const src = join(root, '.dev-home', 'models', e.file)
  if (!existsSync(src)) throw new Error(`${src} is missing: the scenario uses the model file of .dev-home/models`)
  const dir = join(home, 'models')
  mkdirSync(dir, { recursive: true })
  if (!existsSync(join(dir, e.file))) linkSync(src, join(dir, e.file))
  writeFileSync(join(dir, `${e.file}.verified`), e.sha256)
  // a helper still running from an earlier job (a waiting benchmark the service picked up again)
  // must be gone first, or the rest value would hold it
  for (let i = 0; i < 120 && family().processes.some((p) => p.role === 'builtin'); i++) await sleep(1000)
  await sleep(REST_MS)
  const rest = summary(await sample(5000))
  if (rest.roles.builtin !== undefined) throw new Error('a cortex-llm of an earlier job is still running: no rest value')
  const t0 = Date.now()
  const job = JSON.parse(cli('--json', 'builtin', 'bench', name)).job
  const all = []
  let last = {}
  for (let i = 0; ; i++) {
    const t = Date.now()
    all.push({ at: t - t0, ...family() })
    if (i % 4 === 3) {
      try {
        last = JSON.parse(cli('--json', 'jobs')).jobs?.find((j) => j.id === job) ?? {}
      } catch {
        last = {}
      }
      if (['done', 'failed', 'cancelled', 'blocked'].includes(last.status)) break
      if (Date.now() - t0 > 15 * 60_000) throw new Error('the benchmark job did not end within 15 minutes')
    }
    await sleep(Math.max(0, 250 - (Date.now() - t)))
  }
  if (last.status !== 'done') throw new Error(`the benchmark job ended as ${last.status}: ${last.error_code ?? ''} ${last.error ?? ''}`)
  const seconds = (Date.now() - t0) / 1000
  const s = summary(all)
  await sleep(BUILTIN_GONE_S * 1000 - 5000)
  const after = summary(await sample(5000))
  const helperLeft = family().processes.some((p) => p.role === 'builtin')
  const modelMiB = e.size_bytes / MiB
  return {
    ...s,
    rest: rest.mean,
    growth: s.peak - rest.mean,
    // the model file is mapped from the disk: its pages are file-backed and not part of
    // phys_footprint, so everything the family grew by is what the AI holds beyond the file
    over: s.peak - rest.mean,
    modelMiB,
    model: e.name,
    after: after.mean,
    helperLeft,
    seconds,
    bench: last.progress_detail,
  }
}

/** Interim limits the owner accepted for budgets that are not reached yet (docs/ram_interim.json, D-053):
 *  the gate holds the line at them, the spec's budget stays in the table as the goal. */
const INTERIM = (() => {
  try {
    return JSON.parse(readFileSync(join(root, 'docs/ram_interim.json'), 'utf8')).limits ?? {}
  } catch {
    return {}
  }
})()

function verdict(name, r) {
  const b = BUDGETS[name]
  const value = b.kind === 'peak' ? r.peak : b.kind === 'growth' || b.kind === 'over_rest' ? r.growth : b.kind === 'over_model' ? r.over : b.kind === 'time' ? r.ms : r.mean
  let ok = value <= b.budget
  // the built-in AI: gone 70 s after the job and back at the rest value (5 MB of measuring noise)
  if (name === 'builtin_job') ok &&= !r.helperLeft && r.after <= r.rest + 5
  // a scenario a window was not seen in measured the hidden state: it can never pass as "open"
  if ((name === 'idle' || name === 'load' || name.startsWith('startfilm')) && typeof r.seen === 'string' && !r.seen.startsWith('seen')) ok = false
  else if (!ok && INTERIM[name] !== undefined && has('check')) ok = value <= INTERIM[name]
  // closed: every WebKit process of the app is gone within 2 s (20, test 2)
  if (name === 'closed') ok &&= ['web_content', 'web_gpu', 'web_network'].every((k) => r.gone[k] !== undefined && r.gone[k] <= GONE_MS)
  // reopen: everything where it was (20, test 3)
  if (name === 'reopen' || name === 'reopenwarm') ok &&= r.diff.length === 0
  return { value, ok }
}

/** What a scenario found beyond its row of the table, as lines of text. */
function notes(name, r) {
  const ms = (x) => (x === undefined ? 'still there after 10 s' : `${Math.round(x)} ms`)
  if (name === 'builtin_job')
    return [
      `Built-in AI (${r.model}, model file ${fmt(r.modelMiB)} MB): rest ${fmt(r.rest)} MB · peak ${fmt(r.peak)} MB · peak − rest ${fmt(r.growth)} MB beyond the model file, whose pages are mapped from the disk and not counted (limit ${BUILTIN_EXTRA_MB} MB; cortex-llm alone ${fmt(r.rolesPeak.builtin)} MB) · job ${r.seconds.toFixed(0)} s · ${BUILTIN_GONE_S} s after it: ${fmt(r.after)} MB, cortex-llm ${r.helperLeft ? 'STILL RUNNING' : 'gone'} · benchmark ${r.bench?.words_per_s === undefined ? '–' : `${r.bench.words_per_s.toFixed(1)} words/s`}.`,
    ]
  if (name === 'closed')
    return [
      `Window closed: WebContent gone after ${ms(r.gone.web_content)}, WebKit GPU after ${ms(r.gone.web_gpu)}, WebKit Network after ${ms(r.gone.web_network)} (limit ${GONE_MS} ms); the page ${r.saved ? 'had saved its state' : 'had NOT saved its state'} when its web view was destroyed ${ms(r.destroyMs)} after the close.`,
    ]
  if (name === 'reopen' || name === 'reopenboot' || name === 'reopenwarm')
    return [
      `${BUDGETS[name].what}: ${Math.round(r.ms)} ms from the request to the first presented frame with the form standing (window built after ${Math.round(r.windowMs)} ms; the page itself needed ${Math.round(r.pageMs ?? 0)} ms from its start); form "${r.form}", picture from: ${r.source}; load average of the machine at that time: ${r.load.toFixed(1)} on ${os.cpus().length} cores.` +
        (name !== 'reopenboot'
          ? ` Compared with the state the window closed with: ${r.diff.length === 0 ? 'area, form, lens settings, panels, camera and particle positions are the same' : `DIFFERENT: ${r.diff.join(', ')}`}.` +
            (r.ssim === null ? '' : ` Picture before the close against the first picture after: SSIM ${r.ssim.toFixed(4)}.`)
          : ''),
    ]
  return []
}

const fmt = (x) => (x === undefined ? '–' : x.toFixed(0))
function table(results) {
  const lines = [
    '| Scenario | Budget | Measured | | Mean | Peak | Service | App | WebContent | WebKit GPU | WebKit Network |',
    '|---|---|---|---|---|---|---|---|---|---|---|',
  ]
  for (const [name, r] of Object.entries(results)) {
    const b = BUDGETS[name]
    const v = verdict(name, r)
    const unit = b.kind === 'growth' ? `${v.value >= 0 ? '+' : '−'}${Math.abs(v.value).toFixed(1)} MB` : b.kind === 'time' ? `${fmt(v.value)} ms` : b.kind === 'over_rest' || b.kind === 'over_model' ? `+${fmt(v.value)} MB` : `${fmt(v.value)} MB`
    const roles = b.kind === 'peak' || b.kind === 'over_rest' || b.kind === 'over_model' ? r.rolesPeak : r.roles
    lines.push(
      `| ${b.what} | ≤ ${b.kind === 'over_model' ? 'model + ' : ''}${b.budget} ${b.kind === 'time' ? 'ms' : 'MB'}${b.kind === 'peak' ? ' peak' : ''} | **${unit}** | ${v.ok ? (name === 'builtin_job' ? 'pass' : 'ok') : '**over**'} | ${fmt(r.mean)} | ${fmt(r.peak)} | ${fmt(roles.service)} | ${fmt(roles.app)} | ${fmt(roles.web_content)} | ${fmt(roles.web_gpu)} | ${fmt(roles.web_network)} |`,
    )
  }
  const im = results.import
  if (im)
    lines.push(
      '',
      `Import: \`${im.export}\` (${im.form}, conversations ${fmt(im.mib)} MiB unpacked) · rest ${fmt(im.rest)} MB · peak ${fmt(im.peak)} MB · peak − rest ${fmt(im.growth)} MB · ${im.seconds.toFixed(0)} s · ${Number(im.stored ?? 0).toLocaleString('en-US')} new entries.`,
    )
  return lines.join('\n')
}

const want = (opt('scenarios', Object.keys(scenarios).filter((s) => !ON_REQUEST.includes(s)).join(','))).split(',').filter((s) => s in scenarios)
// the background scenario runs the service alone: the app is only needed by the scenarios that open its window
const needsApp = want.some((s) => s !== 'background' && s !== 'import' && s !== 'builtin_job')
if (importRun && want.length !== 1) {
  console.error('the import scenario needs an empty record of its own: run it alone (--scenarios import)')
  process.exit(2)
}
if (importRun && existsSync(home)) {
  // an empty record every time; only ever a folder under target/ of this checkout is removed
  if (!home.startsWith(join(root, 'target') + sep)) {
    console.error(`${home} exists: the import scenario only empties a record folder under target/`)
    process.exit(2)
  }
  rmSync(home, { recursive: true, force: true })
}
for (const b of ['cortex', 'cortex-demo', ...(needsApp ? ['cortex-app'] : [])]) {
  if (!existsSync(bin(b))) {
    console.error(`missing ${bin(b)} — build the ${profile} binaries first`)
    process.exit(2)
  }
}
let exit = 0
try {
  await startService()
  let n = importRun ? 0 : await ensureRecord()
  for (const name of want) {
    console.error(`scenario ${name} …`)
    results[name] = await scenarios[name]()
  }
  if (importRun) n = JSON.parse(cli('--json', 'status')).counts?.records ?? 0
  const head = `${label} · ${new Date().toISOString().slice(0, 16).replace('T', ' ')} UTC · ${profile} build · ${n.toLocaleString('en-US')} entries · ${os.cpus()[0]?.model ?? 'unknown CPU'}, ${Math.round(os.totalmem() / 1024 ** 3)} GB · window 1440 × 900 pt at the display's scale`
  const extra = Object.entries(results).flatMap(([name, r]) => notes(name, r))
  const sight = Object.entries(results)
    .filter(([, r]) => r.seen !== undefined)
    .map(([name, r]) => `${name}: ${r.seen}`)
    .join(' · ')
  const body = `${table(results)}\n${extra.length > 0 ? `\n${extra.map((l) => `- ${l}`).join('\n')}\n` : ''}${sight === '' ? '' : `\nThe window during the run — ${sight}.\n`}\nNot measured in this run:\n${NOT_YET.map(([w, why]) => `- ${w} — ${why}.`).join('\n')}\n`
  console.log(`${head}\n\n${body}`)
  if (has('write')) {
    const file = join(root, 'docs/RAM.md')
    if (!existsSync(file)) {
      writeFileSync(
        file,
        '# Memory of CORTEX\n\nMeasured by `scripts/ramcheck.mjs` (spec/20_wenig_ram.md): `phys_footprint` summed over every process of the\napp — service, app, and the WebKit helpers the app is responsible for — in MiB as Activity Monitor shows it.\nRest values are the mean of 5 s after 10 s of rest; peaks are the highest of the samples taken every 250 ms.\nNewest run last.\n',
      )
    }
    appendFileSync(file, `\n## ${head}\n\n${body}`)
  }
  if (has('json')) writeFileSync(join(root, 'target', `ramcheck-${label}.json`), JSON.stringify({ head, results }, null, 2))
  if (has('check') && Object.entries(results).some(([name, r]) => !ON_REQUEST.includes(name) && !verdict(name, r).ok)) exit = 1
} catch (e) {
  console.error(String(e?.message ?? e))
  exit = 2
} finally {
  service?.kill('SIGTERM')
  if (importRun && service) {
    // a service in the middle of a job takes its time to stop; it must be gone before the record
    // folder is emptied for the next run
    for (let i = 0; i < 40 && service.exitCode === null && service.signalCode === null; i++) await sleep(250)
    if (service.exitCode === null && service.signalCode === null) service.kill('SIGKILL')
  }
}
process.exit(exit)
