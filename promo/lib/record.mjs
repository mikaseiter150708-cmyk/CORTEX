// Recording a take of the REAL app (spec 18 §2.3, 09 §11): the app as the person sees it, served by the
// dev server against a service on the invented demo record, in film mode — a virtual clock stepped
// exactly 1/60 s per frame, the quality governor fixed, no cursor, a fixed seed, a fixed wall clock —
// captured frame by frame at 2x. Only the frames the edit uses are written; every frame is stepped.
//
// The app is driven through its own functions (the window tools' store actions, the camera, the
// signature demos), loaded from the dev server as the app's own modules. Every command is logged with
// its frame, so the log shows which app commands made each shot (spec 18 test 2).
import { mkdirSync, writeFileSync } from 'node:fs'
import { loadavg } from 'node:os'
import { join } from 'node:path'
import { launch } from './cdp.mjs'
import { Cursor } from './cursor.mjs'

/** The app's window in recording mode (09 §11.2): 1440 × 900 logical, rendered at 2x. */
export const WINDOW = { width: 1440, height: 900, scale: 2 }

const q = (s) => JSON.stringify(s)

/** One script command → page code. Unknown words fail the render (no silent no-ops). */
export function commandJs(cmd) {
  if (cmd.js !== undefined) return cmd.js
  const [word, ...rest] = String(cmd.cmd).trim().split(/\s+/)
  const arg = rest.join(' ')
  const engine = 'window.__cortexEngine'
  switch (word) {
    case 'form':
      return `window.__cortexViz.getState().setForm(${q(arg)})`
    case 'dims':
      return `window.__cortexViz.getState().setSpec({ dims: ${Number(arg)} })`
    case 'spec':
      return `window.__cortexViz.getState().setSpec(${arg})`
    case 'view':
      return `window.__cortexViz.getState().setView(${arg})`
    case 'turning':
      return `${engine}.camera.turning = ${Number(arg)}`
    case 'camera':
      return `${engine}.camera.goTo(${arg})`
    case 'camera-set':
      return `${engine}.camera.set({ ...${engine}.camera.state, ...${arg} })`
    case 'fixed':
      return `${engine}.camera.fixedView(${q(arg)})`
    case 'fly':
      // a slow camera flight on the film clock: from where the camera is to the goal over `s` seconds,
      // eased (smoothstep), distance on a log scale — the camera of the app, set every frame
      {
        const m = arg.match(/^([\d.]+)\s+(.*)$/)
        if (!m) throw new Error(`fly needs "seconds {goal}": ${arg}`)
        return `(() => {
          const e = ${engine}; const a = e.camera.state; const b = { ...a, ...${m[2]} }; const t0 = e.simTime; const D = ${Number(m[1])}
          const L = (x, y, s) => x + (y - x) * s
          const f = () => {
            const u = Math.min(1, (e.simTime - t0) / D); const s = u * u * (3 - 2 * u)
            e.camera.set({ target: a.target.map((v, i) => L(v, b.target[i], s)), distance: Math.exp(L(Math.log(a.distance), Math.log(b.distance), s)),
              yaw: L(a.yaw, b.yaw, s), pitch: L(a.pitch, b.pitch, s), fovY: a.fovY, panX: L(a.panX, b.panX, s), panY: L(a.panY, b.panY, s), roll: 0 })
            if (u >= 1) e.frameListeners.delete(f)
          }
          e.frameListeners.add(f)
        })()`
      }
    case 'creep': {
      // a slow push-in (and turn) that leaves the view's own framing alone: for `s` seconds the camera's
      // goal is scaled by `zoom` per second (and turned by `yaw` rad per second); the app's camera
      // spring follows it, so the move starts from wherever the view framed itself
      const m = arg.match(/^([\d.]+)\s+([\d.]+)(?:\s+(-?[\d.]+))?$/)
      if (!m) throw new Error(`creep needs "seconds zoomPerSecond [yawPerSecond]": ${arg}`)
      return `(() => {
        const e = ${engine}; const t0 = e.simTime; let last = t0
        const f = () => {
          const t = e.simTime; const dt = t - last; last = t
          e.camera.goal.frame *= Math.pow(${Number(m[2])}, dt)
          e.camera.goal.yaw += ${Number(m[3] ?? 0)} * dt
          if (t - t0 >= ${Number(m[1])}) e.frameListeners.delete(f)
        }
        e.frameListeners.add(f)
      })()`
    }
    case 'frame': {
      // a fixed framing held for `s` seconds of app time (a cut to a closer view of the same form, the
      // camera never moves while it holds): the engine's camera driver sets it every frame, so the
      // form's own framing that a morph asks for does not take over until it ends
      const m = arg.match(/^([\d.]+)\s+(.*)$/)
      if (!m) throw new Error(`frame needs "seconds {state}": ${arg}`)
      return `(() => {
        const e = ${engine}; const st = { target: [0, 0, 0], distance: 5, yaw: 0, pitch: 0, fovY: 0.6108652381980153, panX: 0, panY: 0, roll: 0, ...${m[2]} }
        const t0 = e.simTime; const D = ${Number(m[1])}
        const drive = () => { if (e.simTime - t0 >= D) { if (e.cameraDriver === drive) e.cameraDriver = null; return null } return st }
        e.cameraDriver = drive
      })()`
    }
    case 'home':
      return `${engine}.camera.resetToHome()`
    case 'anat':
      return `window.__cortexAnat.setState(${arg})`
    case 'demo':
      return `import('/src/canvas/signatures/demos.ts').then((m) => m.runDemo(${q(arg)}, ${engine}))`
    case 'lesson': {
      // a new lesson as the service's `lesson.created` event plays it (09 §9.10): the pink flash from the
      // record nearest the given screen point, and the banner with the rule
      const m = arg.match(/^(\S+)\s+(\S+)\s+(.*)$/)
      if (!m) throw new Error(`lesson needs "x y rule": ${arg}`)
      return `(async () => {
        const st = await import('/src/ai/store.ts')
        const e = ${engine}; const w = e.canvas.clientWidth, h = e.canvas.clientHeight
        const l = (await import('/src/canvas/vizIndex.ts')).vizIndex.layout
        let best = -1, bd = 1e18
        const { project } = await import('/src/canvas/engine/math.ts')
        for (let i = 0; i < l.dataCount; i++) {
          if ((l.target[i * 4 + 3] ?? 0) <= 0) continue
          const p = project(e.camera.viewProj, [l.target[i * 4], l.target[i * 4 + 1], l.target[i * 4 + 2]])
          if (p[3] <= 0) continue
          const x = (p[0] / p[3] * 0.5 + 0.5) * w, y = (0.5 - p[1] / p[3] * 0.5) * h
          const d = (x - w * ${Number(m[1])}) ** 2 + (y - h * ${Number(m[2])}) ** 2
          if (d < bd) { bd = d; best = i }
        }
        st.newLesson(${q(m[3])}, 'les_promo', best, null)
      })()`
    }
    case 'think': {
      // another client reads the record (09 §9.7): the quote, the searchlight, sparks from hit to hit
      const m = arg.match(/^(\S+)\s+(.*)$/)
      if (!m) throw new Error(`think needs "client query": ${arg}`)
      return `(async () => {
        const fx = await import('/src/ai/fx.ts'); const api = await import('/src/lib/api.ts'); const w = await import('/src/ai/window.ts')
        fx.think(${q(m[2])}, ${q(m[1])})
        const nums = await api.searchNums(${q(m[2])}).catch(() => new Uint32Array(0))
        fx.thinkHits(Array.from(nums.slice(0, 200), (n) => w.oidOfNum(n)))
      })()`
    }
    case 'fire':
      // recall firing (16 §2.3): pulses run along the brain's real paths between the regions where a
      // search's hits lie (nerve → cord → brainstem → crown)
      return `(async () => {
        const api = await import('/src/lib/api.ts'); const w = await import('/src/ai/window.ts')
        const nums = await api.searchNums(${q(arg)})
        await window.__cortexFireRecall(Array.from(nums.slice(0, 400), (n) => w.oidOfNum(n)))
      })()`
    case 'think-done':
      return `import('/src/ai/fx.ts').then((fx) => fx.thinkDone())`
    case 'recall':
      return `window.__cortexFireRecall?.(${arg || ''})`
    case 'click':
      // a button of the app by its label, as a person clicks it (the Pulse hero's scene buttons)
      return `(() => { const b = [...document.querySelectorAll('button')].find((x) => x.textContent.trim() === ${q(arg)}); if (!b) throw new Error('no button ' + ${q(arg)}); b.click() })()`
    case 'lessons':
      // the Lessons page's own search ("Find in lessons"), so the lesson of the film stands first
      return `import('/src/lessons/store.ts').then(async (m) => { m.useLessons.getState().setFilter({ q: ${q(arg)} }); await m.useLessons.getState().load() })`
    case 'tab':
      return `import('/src/agents/store.ts').then((m) => m.useLab.getState().setTab(${q(arg)}))`
    case 'page':
      return `import('/src/lib/nav.ts').then((m) => m.useNav.getState().setPage(${q(arg)}))`
    case 'search':
      return `(async () => { const s = window.__cortexStore.getState(); s.setQuery(${q(arg)}); await s.search(${q(arg)}) })()`
    case 'drawer':
      return `window.__cortexViz.getState().setDrawer(${arg === 'open' ? 'true' : 'false'})`
    case 'lens':
      return `window.__cortexViz.getState().setLens(${arg})`
    default:
      throw new Error(`unknown command "${word}"`)
  }
}

/**
 * Record a take. `take`: { hash, settle, seconds, clock, events: [{ at, cmd|js }] }; `need`: a Set of
 * take frames to write; `fps` 60. Writes `<dir>/t-<frame>.png` and returns the command log.
 */
export async function recordTake({ take, need, dir, base, fps = 60, seed = 0xc0c7e, onProgress = null }) {
  mkdirSync(dir, { recursive: true })
  // a take may ask for another window size (the window + quote template records the app at the
  // landscape references' shape); the default is the recording window of 09 §11.2
  const W = take.window?.[0] ?? WINDOW.width
  const H = take.window?.[1] ?? WINDOW.height
  const b = await launch({ width: W, height: H })
  const log = []
  const stepMs = []
  try {
    // a fixed wall clock that moves with the film clock (no system time in any picture), and the
    // film's seed for every Math.random of the page
    const clock = Date.parse(take.clock ?? '2026-12-01T15:00:00Z')
    await b.send('Page.addScriptToEvaluateOnNewDocument', {
      source: `(() => {
        const T0 = ${clock}; const RealDate = Date
        const now = () => T0 + Math.round((window.__cortexEngine?.simTime ?? 0) * 1000)
        class FixedDate extends RealDate { constructor(...a) { if (a.length === 0) super(now()); else super(...a) } static now() { return now() } }
        window.Date = FixedDate
        // performance.now on the film clock too (09 §11.2 --offline): no effect may read wall time.
        // Until the recorder's first step it stands still, so the engine's clock starts at 0 on every
        // run (the engine takes its virtual clock's start from it at the first step)
        window.__promoClock = 'frozen'
        performance.now = () => (window.__promoClock === 'film' && window.__cortexEngine ? window.__cortexEngine.simTime * 1000 : 0)
        let s = ${seed >>> 0}
        Math.random = () => { s = (s + 0x6d2b79f5) >>> 0; let t = s; t = Math.imul(t ^ (t >>> 15), t | 1); t ^= t + Math.imul(t ^ (t >>> 7), t | 61); return ((t ^ (t >>> 14)) >>> 0) / 4294967296 }
      })()`,
    })
    await b.send('Emulation.setDeviceMetricsOverride', { width: W, height: H, deviceScaleFactor: WINDOW.scale, mobile: false })
    const url = `${base}?promo=1#film&motion=full${take.hash ? `&${take.hash}` : ''}`
    await b.send('Page.navigate', { url })
    await b.waitFor('typeof window.__cortexStep === "function"', 60_000)
    // the engine's first step at once: its rAF loop stops and its virtual clock starts at 0
    await b.js(`(() => { window.__cortexEngine.step(0); window.__promoClock = 'film' })()`)
    // a take may run the app faster than real time (the references look sped up 1.5–2×): every take
    // frame steps the film clock by speed / fps, so morphs, the camera and CSS animations all keep pace
    const speed = take.speed ?? 1
    const step = () => b.js(`window.__cortexStep(${1 / fps})`)
    const stepFilm = () => b.js(`window.__cortexStep(${speed / fps})`)
    const ready = take.ready ?? 'window.__cortexEngine?.layout?.dataCount > 0'
    // the record loads on wall time; the film clock does not move while it does, so every take starts
    // its boot at the same film time (stepping while loading would start it at a moment that depends
    // on how fast the machine was, and no two renders would be picture-identical, spec 18 test 4)
    const isReady = `window.__cortexReady === true && (${ready})`
    if (!(await b.waitFor(isReady, 90_000)) && !(await b.waitFor(isReady, 120_000, step)))
      throw new Error(`the app never became ready: ${await b.js('document.body.innerText.slice(0, 300)')}`)
    await b.waitFor('!document.body.innerText.includes("Connecting to the CORTEX")', 30_000)
    // the record must be the demo record (spec 18 test 3): the service says so, or nothing is recorded
    const st = await b.js(`fetch('/api/status').then((r) => r.json()).catch(() => null)`)
    log.push({ frame: -1, cmd: 'status', demo: st?.demo ?? null, records: st?.counts?.records ?? null })
    if (st?.demo !== true) throw new Error('the service is not on the demo record: nothing is recorded from a real record (spec 18 test 3)')
    for (const pre of take.before ?? []) {
      log.push({ frame: -1, cmd: pre.cmd ?? 'js', js: commandJs(pre) })
      await b.js(commandJs(pre))
    }
    // the boot and the first settling on the film clock
    for (let i = 0; i < Math.round((take.settle ?? 3) * fps); i++) await step()
    // commands that need the booted app (the lens's folds exist only once the boot is over)
    for (const pre of take.settled ?? []) {
      log.push({ frame: -1, cmd: pre.cmd ?? 'js', js: commandJs(pre) })
      await b.js(commandJs(pre))
      await step()
    }
    const frames = take.frames ?? Math.round(take.seconds * fps)
    // an event's take frame: given, or its app time on the (sped-up) film clock
    const frameOf = (e) => e.frame ?? Math.round((e.at * fps) / speed)
    const events = [...(take.events ?? [])].sort((a, z) => frameOf(a) - frameOf(z))
    // the visible pointer (cursor.mjs): its clicks, menus and hovers are real input to the app
    const cursor = take.cursor ? new Cursor(b, { fps, speed, accent: take.cursor.accent, start: take.cursor.start, continuous: take.cursor.continuous === true }) : null
    if (cursor !== null) await cursor.install()
    // a fixed camera (the owner's third correction: the particles move, not the camera): the app's
    // camera lands on its goal at once — each form's own framing from its first frame, no glide, no
    // turning, no push-in
    if (take.camera === 'fixed')
      await b.js(`(() => { const c = window.__cortexEngine.camera; const up = c.update.bind(c); c.update = (...a) => { c.instant = true; c.turning = 0; return up(...a) } })()`)
    // a hover card asks the service for its entry's text: the film waits for it (wall time), so it
    // shows at the same film frame on every run
    const tipReady = `(() => { const h = window.__cortexViz.getState().hover; return h < 0 || document.querySelector('[role="tooltip"]') !== null })()`
    let ev = 0
    let written = 0
    for (let f = 0; f < frames; f++) {
      while (ev < events.length && frameOf(events[ev]) <= f) {
        const e = events[ev++]
        const word = String(e.cmd ?? '').trim().split(/\s+/)[0]
        if (cursor !== null && Cursor.WORDS.has(word)) {
          log.push({ frame: f, at: e.at, cmd: e.cmd })
          await cursor.command(word, String(e.cmd).trim().slice(word.length).trim(), f)
          continue
        }
        const code = commandJs(e)
        log.push({ frame: f, at: e.at, cmd: e.cmd ?? 'js', js: code })
        await b.js(code)
      }
      if (cursor !== null) {
        await cursor.frame(f, need.has(f))
        await b.waitFor(tipReady, 3000)
      }
      const t0 = performance.now()
      await stepFilm()
      stepMs.push(performance.now() - t0)
      if (need.has(f)) {
        writeFileSync(join(dir, `t-${String(f).padStart(5, '0')}.jpg`), await b.screenshot('jpeg'))
        written++
      }
      if (onProgress !== null && f % 120 === 0) onProgress(f, frames, written)
    }
    stepMs.sort((a, z) => a - z)
    return {
      log,
      frames,
      written,
      stepMs: { median: +stepMs[stepMs.length >> 1].toFixed(1), p95: +stepMs[Math.floor(stepMs.length * 0.95)].toFixed(1) },
      load1: +loadavg()[0].toFixed(2),
    }
  } finally {
    b.close()
  }
}
