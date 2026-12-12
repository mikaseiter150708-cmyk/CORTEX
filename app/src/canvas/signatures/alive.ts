// The phase-6 sequences on the canvas (09 §9.11, §9.12, §9.13, §9.22), on the engine clock so a film
// records them frame-exactly, and their demos (`node scripts/demo.mjs seal|stamp|proof|idle`):
//
// * seal — the day's points glow, are pulled into a hexagonal double pyramid with a swirl, its edges draw,
//   yesterday's chain link and the new one interlock under it with the fingerprint, then the points go
//   home. Calm: the points glow, the link and the hash fade in (1.2 s). Off: only the status line.
// * stamp — a thin beam shoots up from the seal of the status line, PENDING flaps to CONFIRMED.
// * proof — the entry's card lifts, folds in thirds, becomes a seal and flies to the Activity corner.
// * idle — after 120 s without input the camera flies through the brain past eight hubs; every 12 s an
//   old thought of the person stands for 6 s. Any input ends it at once; the camera springs back.
import { director } from '../director/Director'
import type { Engine, Layout } from '../engine/Engine'
import type { CameraState } from '../engine/camera/Camera'
import { project, type Vec3 } from '../engine/math'
import { vizIndex } from '../vizIndex'
import { useViz } from '../vizStore'
import { useAliveFx, sealedLine } from '../../alive/fx'
import {
  catmullRom,
  crystalPoints,
  IDLE_AFTER_MS,
  pickHubs,
  quoteAt,
  QUOTE_EVERY_MS,
  QUOTE_SHOW_MS,
  sealPhase,
  type MotionMode,
} from '../../alive/motion'
import { getJson } from '../../lib/api'
import { z } from 'zod'

export const ALIVE_DEMO_SECONDS: Record<string, number> = {
  seal: 4.8,
  stamp: 2.2,
  proof: 2.8,
  idle: 21,
}

/** Run `step(u)` every frame for `seconds` of engine time (u from 0 to 1). */
function during(e: Engine, seconds: number, step: (u: number) => void): () => void {
  const t0 = e.simTime
  const f = (): void => {
    const u = Math.min(1, (e.simTime - t0) / seconds)
    step(u)
    if (u >= 1) e.frameListeners.delete(f)
  }
  e.frameListeners.add(f)
  return () => {
    e.frameListeners.delete(f)
  }
}

function toScreen(e: Engine, p: Vec3): [number, number] | null {
  const q = project(e.camera.viewProj, p)
  if (q[3] <= 0) return null
  return [
    ((q[0] / q[3]) * 0.5 + 0.5) * e.canvas.clientWidth,
    (1 - ((q[1] / q[3]) * 0.5 + 0.5)) * e.canvas.clientHeight,
  ]
}

/** The day's points: the newest data particles (at most 4,096; 09 §9.11 "representatives"). */
function dayPoints(l: Layout, max: number): number[] {
  const n = Math.min(l.dataCount ?? l.count, vizIndex.layers.length)
  const idx: number[] = []
  for (let i = 0; i < n; i++) if (vizIndex.layers[i] === 0 && (l.target[i * 4 + 3] ?? 0) > 0) idx.push(i)
  idx.sort((a, b) => (vizIndex.t[b] ?? 0) - (vizIndex.t[a] ?? 0))
  return idx.slice(0, max)
}

function centerOf(): Vec3 {
  const b = vizIndex.bounds
  const c: Vec3 = [(b.min[0] + b.max[0]) / 2, (b.min[1] + b.max[1]) / 2, (b.min[2] + b.max[2]) / 2]
  return Number.isFinite(c[0]) ? c : [0, 0, 0]
}

let sealRunning = false

/** 09 §9.11: the midnight seal made visible (a backend event; this is only its picture). */
export function playSeal(e: Engine, day: string, fingerprint: string): void {
  const mode: MotionMode = e.motion
  const fx = useAliveFx.setState
  const line = sealedLine(day, fingerprint)
  if (mode === 'off' || sealRunning) {
    fx({ sealLine: line })
    return
  }
  const l = vizIndex.layout
  if (l === null) {
    fx({ sealLine: line })
    return
  }
  sealRunning = true
  const picked = dayPoints(l, mode === 'calm' ? 1200 : 1500)
  const hits = new Uint8Array(Math.max(l.count, 1))
  for (const i of picked) hits[i] = 1
  e.setHighlight(hits, 0, false, 0.7)
  // the crystal stands where the camera looks, about a third of the visible height tall
  const cam = e.camera.state
  const center: Vec3 = [...cam.target]
  const frame = 2 * cam.distance * Math.tan(cam.fovY / 2)
  const scale = frame * 0.95
  const corners3: Vec3[] = [
    ...Array.from({ length: 6 }, (_, i): Vec3 => {
      const a = (i / 6) * Math.PI * 2
      return [center[0] + 0.14 * scale * Math.cos(a), center[1], center[2] + 0.14 * scale * Math.sin(a)]
    }),
    [center[0], center[1] + 0.18 * scale, center[2]],
    [center[0], center[1] - 0.18 * scale, center[2]],
  ]
  const total = mode === 'calm' ? 1200 : 4200
  let pulled = false
  let released = false
  during(e, total / 1000 + 0.05, (u) => {
    const t = u * total
    const ph = sealPhase(t, mode)
    if (mode === 'full' && !pulled && t >= 300) {
      pulled = true
      // the pull and the crystal: the day's points fly to the corners and edges, with a swirl
      const target = l.target.slice()
      const pts = crystalPoints(picked.length)
      picked.forEach((i, k) => {
        const p = pts[k] ?? [0, 0, 0]
        target[i * 4] = center[0] + p[0] * scale
        target[i * 4 + 1] = center[1] + p[1] * scale
        target[i * 4 + 2] = center[2] + p[2] * scale
      })
      e.setLayout({ ...l, target }, { duration: 1.8, omega: 2.4, camera: false, cause: center })
    }
    if (mode === 'full' && !released && t >= 3000) {
      released = true
      e.setLayout(l, { duration: 1.2, camera: false, cause: center })
    }
    const done = ph === null || ph.phase === 'done' || u >= 1
    fx({
      seal: done
        ? null
        : {
            t,
            mode,
            center: toScreen(e, center),
            corners: corners3.map((c) => toScreen(e, c) ?? [0, 0]),
            fingerprint,
            day,
          },
    })
    if (done) {
      e.setHighlight(null)
      sealRunning = false
      fx({ sealLine: line })
    }
  })
}

/** 09 §9.12: a public time stamp confirmed (overlay on the status line's seal). */
export function playStamp(e: Engine, day: string, fingerprint: string): void {
  const mode: MotionMode = e.motion
  const total = mode === 'full' ? 1300 : mode === 'calm' ? 420 : 20
  useAliveFx.setState({ sealLine: sealedLine(day, fingerprint) })
  during(e, total / 1000, (u) => {
    useAliveFx.setState({ stamp: { t: u * total, mode, day, fingerprint } })
  })
  // the status word keeps CONFIRMED after the beam
  director.after(total / 1000 + 0.05, () => {
    useAliveFx.setState({ stamp: { t: 99_999, mode, day, fingerprint } })
  })
}

/** 09 §9.13: the entry's card folds into a seal and flies to the Activity corner (top right). */
export function playProof(e: Engine, excerpt: string, from: [number, number], file: string): void {
  const mode: MotionMode = e.motion
  const to: [number, number] = [window.innerWidth - 28, 18]
  const total = mode === 'full' ? 1800 : mode === 'calm' ? 600 : 0
  useAliveFx.setState({ proofNote: null })
  const land = (): void => {
    useAliveFx.setState({ proof: null, proofNote: `Proof saved · ${file}` })
  }
  if (total === 0) {
    land()
    return
  }
  during(e, total / 1000, (u) => {
    if (u >= 1) land()
    else useAliveFx.setState({ proof: { t: u * total, mode, excerpt, from, to, file } })
  })
}

// ---------------------------------------------------------------- 9.22 screensaver

const Quotes = z.object({ quotes: z.array(z.object({ text: z.string(), day: z.string() })) })
let quotes: { text: string; day: string }[] = []
let stopIdle: (() => void) | null = null
let lastInput = 0

/** Is the screensaver flying? */
export function idleRunning(): boolean {
  return stopIdle !== null
}

/** Start the flight now (the demo; normally after 120 s without input). */
export function startIdle(e: Engine): void {
  if (stopIdle !== null) return
  const mode: MotionMode = e.motion
  if (mode === 'off') return
  const l = vizIndex.layout
  if (l === null) return
  void getJson(Quotes, '/api/p6l/idle-quotes')
    .then((q) => {
      quotes = q.quotes
    })
    .catch(() => undefined)
  const home: CameraState = { ...e.camera.state }
  const t0 = e.simTime
  if (mode === 'calm') {
    // Calm: no flight, a slow turn (0.01 rad/s); the thoughts fade
    const f = (): void => {
      const t = (e.simTime - t0) * 1000
      e.camera.set({ ...home, yaw: home.yaw + (t / 1000) * 0.01 })
      useAliveFx.setState({ idle: { t, mode, ...quoteFor(t) } })
    }
    e.frameListeners.add(f)
    stopIdle = (): void => {
      e.frameListeners.delete(f)
      e.camera.goTo(home)
      useAliveFx.setState({ idle: null })
      stopIdle = null
    }
    return
  }
  // eight hubs (the largest points, weighted by size), seeded per day; a spline through them
  const n = Math.min(l.dataCount ?? l.count, vizIndex.layers.length)
  const cand: { hub: number; p: Vec3 }[] = []
  // hubs of the crown (the brain itself) as the window shows it, not the nerves and the cord: the
  // upper half of the picture, away from its sides
  const H = e.canvas.clientHeight
  const W = e.canvas.clientWidth
  for (let i = 0; i < n; i++) {
    if (vizIndex.layers[i] !== 0 || (l.target[i * 4 + 3] ?? 0) <= 0) continue
    const sp = toScreen(e, [l.target[i * 4] ?? 0, l.target[i * 4 + 1] ?? 0, l.target[i * 4 + 2] ?? 0])
    if (sp === null || sp[1] > H * 0.5 || sp[0] < W * 0.2 || sp[0] > W * 0.8) continue
    cand.push({
      hub: l.size[i] ?? 1,
      p: [l.target[i * 4] ?? 0, l.target[i * 4 + 1] ?? 0, l.target[i * 4 + 2] ?? 0],
    })
  }
  cand.sort((a, b) => b.hub - a.hub)
  const hubs = pickHubs(cand.slice(0, 96), Math.floor(Date.now() / 86_400_000), 8)
  const c = centerOf()
  // the camera's look-at point travels along a spline through the hubs; the camera stays close (half
  // the home distance) and turns slowly round it, so the flight passes the hubs with the brain in view
  const R = Math.max(l.radius, 0.2)
  const pts: Vec3[] = hubs.map((h) => h.p)
  const path = catmullRom(pts.length >= 2 ? [...pts, pts[0] ?? c] : [c, [c[0], c[1] + R * 0.3, c[2]]], 24)
  const lens: number[] = [0]
  for (let i = 1; i < path.length; i++) {
    const a = path[i - 1] ?? c
    const b = path[i] ?? c
    lens.push((lens[i - 1] ?? 0) + Math.hypot(b[0] - a[0], b[1] - a[1], b[2] - a[2]))
  }
  const totalLen = Math.max(lens[lens.length - 1] ?? 1, 1e-6)
  const at = (d: number): Vec3 => {
    const x = ((d % totalLen) + totalLen) % totalLen
    let i = 1
    while (i < lens.length - 1 && (lens[i] ?? 0) < x) i++
    const a = path[i - 1] ?? c
    const b = path[i] ?? c
    const s0 = lens[i - 1] ?? 0
    const w = Math.min(1, Math.max(0, (x - s0) / Math.max((lens[i] ?? 0) - s0, 1e-9)))
    return [a[0] + (b[0] - a[0]) * w, a[1] + (b[1] - a[1]) * w, a[2] + (b[2] - a[2]) * w]
  }
  // 0.08 units/s in the form's own size (09 §9.22), the look-at point 0.8 s ahead
  const speed = 0.08 * R
  e.cameraDriver = (time) => {
    const t = time - t0
    // ease in over the first 2 s from where the camera was
    const k = Math.min(1, t / 2)
    const ease = k * k * (3 - 2 * k)
    const p = at((t + 0.8) * speed)
    const target: Vec3 = [
      home.target[0] + (p[0] - home.target[0]) * ease,
      home.target[1] + (p[1] - home.target[1]) * ease,
      home.target[2] + (p[2] - home.target[2]) * ease,
    ]
    return {
      target,
      distance: home.distance * (1 - 0.35 * ease),
      yaw: home.yaw + t * 0.06,
      pitch: home.pitch + 0.12 * Math.sin(t * 0.07) * ease,
      fovY: home.fovY,
      panX: 0,
      panY: 0,
    }
  }
  const f = (): void => {
    const t = (e.simTime - t0) * 1000
    useAliveFx.setState({ idle: { t, mode, ...quoteFor(t) } })
  }
  e.frameListeners.add(f)
  stopIdle = (): void => {
    e.cameraDriver = null
    e.frameListeners.delete(f)
    // the camera springs back to where it was in 600 ms (09 §9.22)
    e.camera.goTo(home)
    useAliveFx.setState({ idle: null })
    stopIdle = null
  }
}

function quoteFor(t: number): { quote: { text: string; day: string } | null; alpha: number } {
  const k = quoteAt(t)
  if (k === null || quotes.length === 0) return { quote: null, alpha: 0 }
  const q = quotes[k % quotes.length] ?? null
  const local = t - (k + 1) * QUOTE_EVERY_MS
  const alpha = Math.min(1, local / 400, (QUOTE_SHOW_MS - local) / 400)
  return { quote: q, alpha: Math.max(0, alpha) }
}

/** Any input ends the flight at once (≤ 1 frame). */
export function endIdle(): void {
  stopIdle?.()
}

/** Watch for 120 s without input while the window is visible (not in films: the demo starts it). */
export function watchIdle(e: Engine): () => void {
  lastInput = performance.now()
  const input = (): void => {
    lastInput = performance.now()
    if (stopIdle !== null) endIdle()
  }
  const evs = ['pointerdown', 'pointermove', 'keydown', 'wheel'] as const
  for (const k of evs) window.addEventListener(k, input, { capture: true, passive: true })
  const timer = window.setInterval(() => {
    if (stopIdle !== null || document.hidden || useViz.getState().motion === 'off') return
    if (performance.now() - lastInput >= IDLE_AFTER_MS) startIdle(e)
  }, 1000)
  return () => {
    for (const k of evs) window.removeEventListener(k, input, { capture: true })
    window.clearInterval(timer)
    endIdle()
  }
}

// ---------------------------------------------------------------- demos

/** The demo fingerprint: the record's newest ledger hash (the real seal uses the block's). */
const Status = z.object({
  head: z.object({ hash: z.string() }).nullable().optional(),
  open_block: z.object({ day: z.string() }).nullable().optional(),
})

export function runAliveDemo(name: string, e: Engine): boolean {
  if (!(name in ALIVE_DEMO_SECONDS)) return false
  const info = getJson(Status, '/api/status').catch(() => null)
  const today = new Date().toISOString().slice(0, 10)
  switch (name) {
    case 'seal':
      director.after(0.4, () => {
        void info.then((s) => {
          playSeal(e, s?.open_block?.day ?? today, (s?.head?.hash ?? '4f9a1c2e').padEnd(8, '0'))
        })
      })
      return true
    case 'stamp':
      director.after(0.3, () => {
        void info.then((s) => {
          playStamp(e, s?.open_block?.day ?? today, (s?.head?.hash ?? '4f9a1c2e').padEnd(8, '0'))
        })
      })
      return true
    case 'proof': {
      const w = e.canvas.clientWidth
      const h = e.canvas.clientHeight
      const r = e.canvas.getBoundingClientRect()
      director.after(0.3, () => {
        playProof(
          e,
          'Hello Ann, the run is 4,000 copies, matt paper.',
          [r.left + w * 0.5, r.top + h * 0.55],
          'proof-50021.zip',
        )
      })
      return true
    }
    case 'idle':
      director.after(0.2, () => {
        startIdle(e)
      })
      director.after(19.6, () => {
        endIdle()
      })
      return true
    default:
      return false
  }
}
