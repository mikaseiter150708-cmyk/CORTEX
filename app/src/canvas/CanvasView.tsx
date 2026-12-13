// Zone C particle view (09 §1.1): talks only to the Engine facade and the viz worker.
import { useBirthHold } from './birthHold'
import { onPressure } from '../lib/pressure'
import { useEffect, useRef, type ReactElement } from 'react'
import { RECORD_SWITCHED } from '../lib/recordSwitch'
import { flushSync } from 'react-dom'
import {
  fetchBinary,
  getAssignments,
  getLayoutSnapshot,
  putLayoutSnapshot,
  saveAssignments,
  searchNums,
} from '../lib/api'
import { bootScramble } from '../lib/bootScramble'
import { isMeasured, shellFlushed, shellMark, shellShot } from '../lib/shellBridge'
import {
  applyWindowState,
  collectWindowState,
  parseWindowState,
  watchWindowState,
  type WindowState,
} from '../lib/windowState'
import { stepUi } from '../lib/uiClock'
import { applyAppearance, onSystemScheme } from '../design/appearance'
import { Engine, type Layout } from './engine/Engine'
import { Camera, type CameraState, type FixedView } from './engine/camera/Camera'
import { useStore } from '../lib/store'
import { director, morphMs, timed, undoSeconds } from './director/Director'
import { Fx } from './Fx'
import { Sparks } from './Sparks'
import { ViewCube } from './ViewCube'
import { Rings } from './Rings'
import { AnswerLines } from './answers/AnswerLines'
import { FlowMotion } from './answers/FlowMotion'
import { ANSWERS_A, isAnswerA } from './answers'
import { runDemo } from './signatures/demos'
import { AiLayer } from '../ai/AiLayer'
import { TutorialPanel } from '../learn/LearnPage'
import { useTutorial } from '../learn/store'
import { Histogram } from './Histogram'
import { Labels } from './Labels'
import { Tooltip } from './Tooltip'
import { useAnat, WEAK_NOTE } from './anatomy/anatStore'
import { cardFor, fireRecall } from './anatomy/anatomyView'
import { RegionPin } from './anatomy/RegionPin'
import { RangeLines } from './range/RangeLines'
import { LabLines } from './lab/LabLines'
import { isLab, LAB_FORMS, type LabParams } from './lab/names'
import { labParams, useLab } from './lab/store'
import { isRange, RANGE_FORMS, type RangeParams } from './range/names'
import { rangeParams, useRange } from './range/store'
import { Searchlight } from './answers/Searchlight'
import { Watermark } from './answers/Watermark'
import { ANSWER_B_FORMS, isAnswerB, type AnswerBParams } from './answers/names'
import { answerParams, useAnswerB } from './answers/store'
import {
  decodeLayoutSnapshot,
  encodeLayoutSnapshot,
  layoutHash,
  layoutKey,
  sameLayout,
  type LayoutSnapshot,
} from './layoutSnapshot'
import { computeBounds, textFor, vizIndex } from './vizIndex'
import {
  REOPENED,
  SCRIPTED,
  savedWindowState,
  saveViewNow,
  saveViewSoon,
  useViz,
  type Anchor,
} from './vizStore'
import { NATIVE_3D } from './workers/native3d'
import { useStartFlow, whenRecordOpen } from '../boot/flow'
import { StartFilm } from '../boot/startfilm'
import type { FormName, WorkerRequest, WorkerResponse } from './workers/viz.worker'
import { playSeal, playStamp, watchIdle } from './signatures/alive'
import { AliveOverlay } from '../alive/AliveOverlay'
import { subscribe } from '../lib/api'
import s from './canvas.module.css'

const DEG = Math.PI / 180
const FORMS: readonly string[] = [
  'anatomy',
  'grid',
  'ribbon',
  'wheel',
  'spheres',
  'shells',
  'clusters',
  'folders',
  ...RANGE_FORMS,
  ...LAB_FORMS,
  ...ANSWERS_A,
  ...ANSWER_B_FORMS,
]
/** a layout worker without work ends after this long (spec 20 §3.3); the next request starts a new one */
const WORKER_IDLE_MS = 30_000

type Bounds = { min: [number, number, number]; max: [number, number, number] }

/** The idle turning of the Anatomy (09 §2.4), rad/s. The tutorial holds the picture still: each
 *  step's change and its Undo are seen from the same side, labels where they were (critic round 3:
 *  after 30 s of turning the brain stood seen from behind, a round ball with its labels stacked). */
/** How the points of a form flow (Sim `flowDir`) and how much of the flow it keeps: rings turn,
 *  time bands run along x, columns rise, the brain carries points up the cord and out the nerves;
 *  the rest drifts in currents, charts of cells a little only (their lattice stays sharp). */
export function flowOf(form: FormName): { mode: number; scale: number } {
  if (form === 'anatomy') return { mode: 3, scale: 1 }
  if (form === 'wheel' || form === 'chord' || form === 'clock') return { mode: 1, scale: 1 }
  const along: readonly string[] = [
    'stream',
    'flow',
    'waves',
    'lifelines',
    'balance',
    'returns',
    'ribbon',
    'strata',
    'fieldtime',
    'spectrum',
  ]
  if (along.includes(form)) return { mode: 2, scale: 1 }
  if (form === 'columns' || form === 'bars' || form === 'ranks' || form === 'quiet')
    return { mode: 4, scale: 0.8 }
  if (form === 'calendar' || form === 'seals' || form === 'grid') return { mode: 0, scale: 0.45 }
  return { mode: 0, scale: 1 }
}

function turningSpeed(form: FormName, v: { turning: boolean; speed: number }): number {
  return form === 'anatomy' && v.turning && !useTutorial.getState().on ? 0.035 * v.speed : 0
}

/** Left part of the canvas covered by the floating lens, in CSS px (the picture centres on the rest). */
function lensInset(canvas: HTMLCanvasElement): number {
  // the lens, or a panel that takes its place on the left (the tutorial's step list, 08 §5.17)
  const c = canvas.getBoundingClientRect()
  let inset = 0
  for (const el of document.querySelectorAll('[aria-label="lens"], [data-canvas-inset="left"]')) {
    const r = el.getBoundingClientRect()
    if (r.width < 60) continue
    inset = Math.max(inset, Math.min(c.width * 0.4, r.right - c.left))
  }
  return inset
}

/** Room the ANSWERS keep clear of (D-061 framing rule), in CSS px from each edge of the canvas: the
 *  lens on the left, the search field and the counter on top and anything docked at the bottom or on
 *  the right, each with 24 px of air. The picture is centred in what is left. */
export interface Insets {
  l: number
  t: number
  r: number
  b: number
}
const AIR = 24
function frameInsets(canvas: HTMLCanvasElement): Insets {
  const c = canvas.getBoundingClientRect()
  const out: Insets = { l: lensInset(canvas), t: AIR, r: AIR, b: AIR }
  if (out.l > 0) out.l += AIR
  for (const el of document.querySelectorAll('[data-label-block]')) {
    if (el.getAttribute('aria-label') === 'lens') continue
    const r = el.getBoundingClientRect()
    if (r.width <= 0 || r.height <= 0 || r.height > c.height * 0.6) {
      // a tall panel on the right (inspector, drawer) narrows the picture
      if (r.width > 0 && r.left > c.left + c.width * 0.6) out.r = Math.max(out.r, c.right - r.left + AIR)
      continue
    }
    const mid = (r.top + r.bottom) / 2 - c.top
    if (mid < c.height / 3) out.t = Math.max(out.t, r.bottom - c.top + AIR)
    else if (mid > (2 * c.height) / 3) out.b = Math.max(out.b, c.bottom - r.top + AIR)
  }
  return out
}
/** share of the free area the ANSWERS' bounds fill (≥ 70 % of its width or height, D-061) */
const ANSWER_FILL = 0.86

/**
 * Camera home of a form (09 §2): Anatomy has its own composition; every other form is framed from its
 * layout bounds, so wide, tall and lifted forms all fit, and the picture is centred on the part of the
 * canvas the lens leaves free (positive panX moves it right).
 */
function home(
  form: FormName,
  aspect: number,
  dims: 2 | 3 = 3,
  b: Bounds = { min: [-1, -1, -1], max: [1, 1, 1] },
  inset = 0,
  widthPx = 1440,
  frame: (Insets & { w: number; h: number }) | null = null,
): CameraState {
  if (frame !== null && (isAnswerA(form) || isAnswerB(form))) return answerHome(form, dims, b, frame)
  const freeAspect = aspect * Math.max(0.3, 1 - inset / Math.max(1, widthPx))
  const panX = inset / 2
  const c: [number, number, number] = [
    (b.min[0] + b.max[0]) / 2,
    (b.min[1] + b.max[1]) / 2,
    (b.min[2] + b.max[2]) / 2,
  ]
  const ex = Math.max(0.2, b.max[0] - b.min[0])
  const ey = Math.max(0.2, b.max[1] - b.min[1])
  const ez = b.max[2] - b.min[2]
  if (form === 'anatomy') {
    // the original view (09 §5.1.4): crown and the upper cord, the rest of the cord runs out of the frame
    const fov = 35 * DEG
    const h = 4.2
    const d = (h / 2 / Math.tan(fov / 2)) * Math.max(1, 1.3 / freeAspect)
    return { target: [0.2, -0.85, 0], distance: d, yaw: -12 * DEG, pitch: 0, fovY: fov, panX, panY: 0 }
  }
  if (dims === 3 && isAnswerA(form)) {
    // the ANSWERS start frontal and readable (16 §1.1); their depth shows when they are turned
    const fov = 35 * DEG
    const d = Math.max(ey, ex / freeAspect) / 0.82 / (2 * Math.tan(fov / 2)) + ez / 2
    return { target: c, distance: d, yaw: 0, pitch: 0, fovY: fov, panX, panY: 0 }
  }
  const native3d = NATIVE_3D.includes(form)
  // the answer and Range views start frontal and readable (spec 16 §1.1); tilting shows their depth
  const flat = dims === 2 || isAnswerB(form) || isRange(form) || isLab(form) || (!native3d && ez < 0.05)
  if (flat) {
    // near-orthographic (09 §2.2): the bounds fill 82 % of the free area
    const fov = 1.2 * DEG
    const h = Math.max(ey, ex / freeAspect) / 0.82
    return {
      target: [c[0], c[1], 0],
      distance: h / (2 * Math.tan(fov / 2)),
      yaw: 0,
      pitch: 0,
      fovY: fov,
      panX,
      panY: 0,
    }
  }
  // 3D: a tilted view onto the bounding sphere (lifted 2D forms tilt further back, 09 §3.7)
  const fov = 35 * DEG
  const r = 0.5 * Math.hypot(ex, ey, ez)
  const lifted = !native3d
  const yaw = 18 * DEG
  const pitch = lifted ? -28 * DEG : -12 * DEG
  const d = Camera.frameDistance(r, fov, freeAspect, 0.78)
  return { target: c, distance: d, yaw, pitch, fovY: fov, panX, panY: 0 }
}

/** The ANSWERS' home (D-061): frontal, the bounds fill ANSWER_FILL of the canvas left free by the
 *  insets, centred in it. Near-orthographic in 2D and for the flat views of 6.10–6.17; the views of
 *  6.1–6.9 keep a 35° lens in 3D so their depth shows when turned. */
function answerHome(
  form: FormName,
  dims: 2 | 3,
  b: Bounds,
  f: Insets & { w: number; h: number },
): CameraState {
  const fw = Math.max(80, f.w - f.l - f.r)
  const fh = Math.max(80, f.h - f.t - f.b)
  const aspect = f.w / Math.max(1, f.h)
  const c: [number, number, number] = [
    (b.min[0] + b.max[0]) / 2,
    (b.min[1] + b.max[1]) / 2,
    (b.min[2] + b.max[2]) / 2,
  ]
  const ex = Math.max(0.2, b.max[0] - b.min[0])
  const ey = Math.max(0.2, b.max[1] - b.min[1])
  const ez = b.max[2] - b.min[2]
  // world height the whole canvas must show so the bounds fill the free part
  const h = Math.max((ey * f.h) / fh, ex / (aspect * (fw / f.w))) / ANSWER_FILL
  const panX = (f.l - f.r) / 2
  const panY = (f.t - f.b) / 2
  if (dims === 3 && isAnswerA(form)) {
    const fov = 35 * DEG
    return {
      target: c,
      distance: h / (2 * Math.tan(fov / 2)) + ez / 2,
      yaw: 0,
      pitch: 0,
      fovY: fov,
      panX,
      panY,
    }
  }
  const fov = 1.2 * DEG
  return {
    target: [c[0], c[1], 0],
    distance: h / (2 * Math.tan(fov / 2)),
    yaw: 0,
    pitch: 0,
    fovY: fov,
    panX,
    panY,
  }
}

/**
 * The anatomy is made only of nodes (owner, 2026-12-02; D-031): no mesh is drawn. The VIEW drawer's
 * "Structure ↔ Data" sets how strongly the structure nodes show against the data nodes, "Brain
 * outline" scales the structure as a whole (12 %, the default, = full).
 */
function applyLayers(
  engine: Engine,
  form: FormName,
  v: { outline: number; tissueMind: number; layoutMix: number },
): void {
  engine.tissueAlpha = 0
  if (form !== 'anatomy') {
    // the brain's structure stays where it is and only this eased uniform fades it, as far as the
    // Anatomy ↔ Layout blend leans to the layout (a per-node alpha fade on top of it dropped the crown
    // by 40 % in one frame at every morph start; critic round 7)
    engine.structure = Math.min(1, Math.max(0, 1 - v.layoutMix))
    engine.mind = 1
    return
  }
  const mix = Math.min(1, Math.max(0, v.tissueMind))
  const hull = Math.min(1, 0.4 + 5 * v.outline)
  engine.structure = Math.min(1, (1 - mix) * 2) * hull
  engine.mind = Math.min(1, mix * 2)
}

/** A demo starts once the service's status is in (counts, the legend, the status line): its first
 *  frame then shows the window as it stands, not "Connecting to the CORTEX service…" (critic round 3:
 *  the Calm and Off films began with it). The wait runs on the engine clock; after 5 s it starts anyway. */
function demoWhenReady(demo: string, engine: Engine, waited = 0): void {
  if (useStore.getState().status !== null || waited >= 5) {
    runDemo(demo, engine)
    return
  }
  director.after(0.05, () => {
    demoWhenReady(demo, engine, waited + 0.05)
  })
}

export function CanvasView(): ReactElement {
  const ref = useRef<HTMLCanvasElement>(null)
  const form = useViz((st) => st.form)
  const engineRef = useRef<Engine | null>(null)
  const workerRef = useRef<Worker | null>(null)
  const reqId = useRef(0)

  // engine, worker and data: once
  useEffect(() => {
    const canvas = ref.current
    if (canvas === null) return undefined
    let engine: Engine
    try {
      // data nodes plus the anatomy's ~65k structure nodes, its fine level and its inside (phase 6)
      engine = new Engine(canvas, 1024 * 200)
    } catch (e) {
      const msg = e instanceof Error ? e.message : 'Display unavailable'
      window.setTimeout(() => {
        useViz.getState().setError(msg)
      }, 0)
      return undefined
    }
    engineRef.current = engine
    vizIndex.engine = engine
    // memory pressure from the service (20 §3.6): the engine lets go of what a frame rebuilds
    const offPressure = onPressure((level) => {
      engine.memoryPressure(level)
    })
    // phase 6 (09 §9.11, §9.12, §9.22): the seal at midnight and a confirmed stamp become visible; the
    // screensaver starts after 120 s without input. Demos and films start them themselves.
    const quietHash = new URLSearchParams(window.location.hash.slice(1))
    const offAlive =
      quietHash.has('demo') || quietHash.has('film') || quietHash.has('static')
        ? (): void => undefined
        : (() => {
            const stopIdleWatch = watchIdle(engine)
            const stopEvents = subscribe((kind, data) => {
              if (kind !== 'seal.block' && kind !== 'stamp.confirmed') return
              const day = (data as { block?: unknown } | null)?.block
              const head = useStore.getState().status?.head?.hash ?? ''
              if (typeof day !== 'string') return
              if (kind === 'seal.block') playSeal(engine, day, head)
              else playStamp(engine, day, head)
            })
            return (): void => {
              stopIdleWatch()
              stopEvents()
            }
          })()
    shellMark('engine_ready')
    engine.onPick = (oid) => {
      engine.hover = oid
      useViz.getState().setHover(oid)
      canvas.style.cursor = oid >= 0 ? 'pointer' : 'default'
      // the region under the cursor lifts (16 §2.5): its code from the anatomy's node bytes
      const aux = vizIndex.aux
      engine.anatomy.hoverRegion = oid >= 0 && aux !== null ? (aux[oid * 4 + 3] ?? 0) : 0
    }
    // the anatomy polish's controls (16 §2.5): cut plane, explosion, forced level of detail
    const syncAnat = (): void => {
      const a = useAnat.getState()
      engine.anatomy.section = a.section
      engine.anatomy.sectionPos = a.sectionPos
      engine.anatomy.explode = a.explode
      engine.anatomy.lod = a.lod
    }
    syncAnat()
    const offAnat = useAnat.subscribe(syncAnat)
    // weak hardware (16 §2.4, test 20): the status line says it once
    engine.onFallback = () => {
      useAnat.getState().setWeakNote(WEAK_NOTE)
      director.after(12, () => {
        useAnat.getState().setWeakNote(null)
      })
    }
    // tests and the critic's still: `#weak` plays the fallback as a weak Mac would get it
    if (new URLSearchParams(window.location.hash.slice(1)).has('weak'))
      director.after(1, () => {
        engine.fallback = true
        engine.onFallback?.()
      })
    window.__cortexEngine = engine
    window.__cortexStats = () => engine.stats()
    // what the canvas holds, in bytes (spec 20 §4; docs/RAM.md): the engine's textures and arrays, the
    // layout on screen, the id columns, and whether a layout worker is alive
    window.__cortexMemory = () => {
      const l = vizIndex.layout
      const bytes = (...a: (ArrayBufferView | undefined)[]): number =>
        a.reduce((n, x) => n + (x?.byteLength ?? 0), 0)
      return {
        ...engine.memory(),
        // the start film's atlas, paths and lines while it runs; empty after act E (spec 21 §6)
        film: film?.memory() ?? { gpu: {}, cpu: {} },
        parked: engine.parked,
        layout: l === null ? 0 : bytes(l.target, l.color, l.size, l.group, l.flags),
        ids: bytes(vizIndex.refs, vizIndex.layers, vizIndex.t, vizIndex.source, vizIndex.seal),
        worker: worker !== null,
      }
    }
    window.__cortexViz = useViz
    // spec 16 test 1 (scripts/p5_turn_test.mjs): how deep the picture on screen is, in world units —
    // the z extent of the shown points of the current layout (a flat view's depth exists in its data
    // and shows as the camera tilts)
    window.__cortexDepth = () => {
      const l = vizIndex.layout
      if (l === null) return 0
      let lo = Infinity
      let hi = -Infinity
      for (let i = 0; i < l.count; i++) {
        if ((l.target[i * 4 + 3] ?? 0) <= 0) continue
        // the brain's own structure nodes stay in place under every form (faded by a uniform)
        if (((l.flags?.[i] ?? 0) & 1024) !== 0) continue
        const z = l.target[i * 4 + 2] ?? 0
        if (z < lo) lo = z
        if (z > hi) hi = z
      }
      return Number.isFinite(lo) ? hi - lo : 0
    }
    window.__cortexAnat = useAnat
    window.__cortexFireRecall = fireRecall
    window.__cortexStore = useStore
    window.__cortexStep = async (dt: number) => {
      // act E waits for the record in a recording: frames are not taken while it loads (21 test 1)
      const gate = film?.gate() ?? null
      if (gate !== null) await gate
      // a recording waits for a form it asked for: the worker computes on wall time, the film runs on
      // its own clock, so a heavy layout never lands seconds late in the film (D-061)
      if (filmMode && landed < reqId.current) {
        const t0 = performance.now()
        while (landed < reqId.current && performance.now() - t0 < 60_000)
          await new Promise((r) => window.setTimeout(r, 20))
      }
      engine.step(dt)
      for (const other of vizIndex.filmEngines) other.step(dt)
      stepUi(dt)
      // let React commit what this step triggered (a panel opening), then draw again in the same frame
      // if the canvas changed size: a recorded frame never shows the old picture in the new box
      // (critic round 9: Off showed the inspector one frame before the picture moved)
      await new Promise((r) => window.setTimeout(r, 0))
      await new Promise((r) => window.setTimeout(r, 0))
      // while the start film runs, a transition React started in this step (the sign-in window's fade)
      // is held at its start like every other animation, instead of running on wall time between
      // two recorded frames (critic round 1: the window appeared in one frame)
      if (film?.active === true) stepUi(0)
      engine.redrawIfResized()
    }
    // test and film mode (09 §12): #demo=<name>, #motion=full|calm|off, #film = virtual clock
    const hash = new URLSearchParams(window.location.hash.slice(1))
    const demo = hash.get('demo')
    const hashMotion = hash.get('motion')
    if (hashMotion === 'full' || hashMotion === 'calm' || hashMotion === 'off')
      useViz.setState({ motion: hashMotion })
    engine.motion = useViz.getState().motion
    document.documentElement.dataset['motion'] = engine.motion
    // film: CSS animations never run on wall time; the recorder steps them (09 §11)
    if (hash.has('film')) document.documentElement.dataset['film'] = ''
    director.now = () => engine.simTime
    engine.onFrame = () => {
      director.tick()
    }
    let booted = false
    /** the start film (spec 21) while it runs: it gets the template brain, then the record's layout */
    let film: StartFilm | null = null
    /** the start is before the sign-in and a film drives it: the canvas shows the template only */
    const filmWanted = (): boolean => {
      const st = useStartFlow.getState()
      return st.filmDriven && (st.stage === 'film' || st.stage === 'signin')
    }
    // record ref → particle, for the search's hits: record oids sorted by ref, built at the first search
    // after a load (a Map of 100 k entries stood in the page's heap all the time, spec 20 §3.3)
    let byRef: Uint32Array | null = null
    const oidOfRef = (ref: number): number => {
      const refs = vizIndex.refs
      if (byRef === null) {
        const oids: number[] = []
        vizIndex.layers.forEach((l, i) => {
          if (l === 0) oids.push(i)
        })
        byRef = Uint32Array.from(oids).sort((a, b) => (refs[a] ?? 0) - (refs[b] ?? 0))
      }
      let lo = 0
      let hi = byRef.length - 1
      while (lo <= hi) {
        const mid = (lo + hi) >> 1
        const oid = byRef[mid] ?? 0
        const r = refs[oid] ?? 0
        if (r === ref) return oid
        if (r < ref) lo = mid + 1
        else hi = mid - 1
      }
      return -1
    }

    // ---- a window opened again (spec 20 §3.1): the saved picture stands at once, no boot ----
    /** the saved picture on screen, until the record has been laid out again behind it */
    let restored: LayoutSnapshot | null = null
    /** where the camera was when the window closed (set once the saved state has arrived) */
    let savedCamera: WindowState['camera'] = null
    /** what is on screen, as the next window needs it */
    let shown: (Omit<LayoutSnapshot, 'layout' | 'positions'> & { layout: Layout }) | null = null
    const boundsWith = (target: Float32Array, dataCount: number, anchors: Anchor[]): Bounds => {
      const bounds = computeBounds(target, dataCount)
      // rings of empty shells (09 §5.6) belong to the picture: frame them too (critic round 3: cut off)
      for (const an of anchors) {
        // the ANSWERS' guide lines belong to the picture too (axes, legends, rings)
        const p = an.kind === 'line' ? an.path : undefined
        if (p !== undefined)
          for (let j = 0; j + 2 < p.length; j += 3)
            for (let k = 0; k < 3; k++) {
              const v = p[j + k] ?? NaN
              if (Number.isNaN(v)) continue
              bounds.min[k] = Math.min(bounds.min[k] ?? 0, v)
              bounds.max[k] = Math.max(bounds.max[k] ?? 0, v)
            }
        const r = an.ring
        if (r === undefined) continue
        for (let k = 0; k < 3; k++) {
          bounds.min[k] = Math.min(bounds.min[k] ?? 0, (r[k] ?? 0) - r[3])
          bounds.max[k] = Math.max(bounds.max[k] ?? 0, (r[k] ?? 0) + r[3])
        }
      }
      return bounds
    }
    /** Makes a layout the picture: the engine's per-form settings and the index the overlays read. */
    const stage = (
      layout: Layout,
      src: Pick<LayoutSnapshot, 'form' | 'center' | 'anchors' | 'sentence' | 'ms'>,
      bounds: Bounds,
    ): void => {
      const viz = useViz.getState()
      // the picture is laid out from the record from here on (spec 21 test 3: the film's template before)
      if (viz.particleSource !== 'record') useViz.setState({ particleSource: 'record' })
      vizIndex.target = layout.target
      vizIndex.bounds = bounds
      engine.breathing = src.form === 'anatomy'
      engine.outlineAlpha = 0 // no mesh outline: the anatomy is drawn by its nodes
      applyLayers(engine, src.form, viz.view)
      engine.breathCenter = src.center
      engine.camera.turning = turningSpeed(src.form, viz.view)
      // the answer and Range views are planes: flat from the front, depth when tilted (spec 16 §1.1)
      engine.camera.flatPlane = isAnswerA(src.form) || isAnswerB(src.form) || isRange(src.form)
      // a chart holds still: the idle drift's shared curl field bent the Calendar's and Seals' cell
      // lattices into skewed, smeared cells (critic 5A, Calendar); a quarter of it keeps them alive
      engine.restScale = engine.camera.flatPlane ? 0.25 : 1
      const fo = flowOf(src.form)
      engine.flowMode = fo.mode
      engine.flowScale = fo.scale
      vizIndex.layout = layout
      shown = {
        form: src.form,
        center: src.center,
        anchors: src.anchors,
        sentence: src.sentence,
        ms: src.ms,
        key: layoutKey(src.form, viz.spec, viz.view),
        dataCount: layout.dataCount ?? layout.count,
        layout,
      }
    }
    /** The camera, the engine's clock and its levels go on where the closed window stopped. */
    const placeCamera = (): void => {
      const c = savedCamera
      if (c === null) return
      engine.camera.set({ ...c.at, roll: c.at.roll ?? 0 })
      engine.camera.goTo({ ...c.goal, roll: c.goal.roll ?? 0 })
      engine.exposure = c.exposure
      engine.governor.level = c.quality
    }
    /** Tells a measurement that the brain stands (one presented frame after the layout was drawn). */
    const stands = (source: 'boot' | 'snapshot' | 'worker'): void => {
      if (!isMeasured()) return
      const once = (): void => {
        engine.frameListeners.delete(once)
        requestAnimationFrame(() => {
          shellMark('brain_stands', {
            source,
            reopen: REOPENED,
            state: collectWindowState(),
            layout: layoutHash(vizIndex.target),
          })
          if (REOPENED && hash.has('shots'))
            void engine.snapshot().then((b) => (b === null ? undefined : shellShot('after', b)))
        })
      }
      engine.frameListeners.add(once)
    }
    const showSaved = (snap: LayoutSnapshot): void => {
      booted = true
      restored = snap
      if (savedCamera !== null) engine.resumeAt(savedCamera.time)
      const l = snap.layout
      stage(l, snap, boundsWith(l.target, snap.dataCount, snap.anchors))
      engine.setLayout(l, { instant: true })
      // every particle where it was, not only on its target: the first picture is the last one
      if (snap.positions !== undefined) engine.place(snap.positions)
      placeCamera()
      engine.settle()
      shellMark('picture_set')
      useViz.getState().setLayoutInfo(snap)
      window.__cortexReady = true
      stands('snapshot')
    }
    // the saved state first (form, panels, camera), then the picture; the record is only read after
    // both, so it is laid out for the form the person left and never for the default one
    const restoreReady: Promise<void> = !REOPENED
      ? Promise.resolve()
      : Promise.all([useViz.getState().loadView(), getLayoutSnapshot().catch(() => null)]).then(([, buf]) => {
          const ws = parseWindowState(savedWindowState())
          if (ws !== null) {
            // committed at once: the panels take their room before the picture is placed beside them
            flushSync(() => {
              applyWindowState(ws)
            })
            savedCamera = ws.camera
          }
          applyView()
          const snap = buf === null ? null : decodeLayoutSnapshot(buf)
          const viz = useViz.getState()
          shellMark('state_restored', { state: ws !== null, picture: snap !== null })
          if (snap !== null && snap.key === layoutKey(viz.form, viz.spec, viz.view)) showSaved(snap)
        })
    const saveSnapshot = async (): Promise<void> => {
      const sn = shown
      const l = sn?.layout
      if (sn === null || l?.group === undefined || l.flags === undefined) return
      const times = l.times ?? new Float32Array(0)
      const positions = engine.positions()
      const parts = encodeLayoutSnapshot({
        ...sn,
        layout: { ...l, group: l.group, flags: l.flags, times },
        ...(positions === null ? {} : { positions }),
      })
      await putLayoutSnapshot(parts).catch(() => undefined)
    }
    // the app calls this when the window closes: everything the next window needs is saved, then the
    // app is told that this one may go
    window.__cortexFlush = () => {
      void (async () => {
        try {
          if (SCRIPTED) return
          shellMark('flush', { state: collectWindowState(), layout: layoutHash(vizIndex.target) })
          await Promise.all([saveViewNow(), saveSnapshot()])
          if (isMeasured() && hash.has('shots')) {
            const b = await engine.snapshot()
            if (b !== null) await shellShot('before', b)
          }
        } finally {
          shellFlushed()
        }
      })()
    }
    if (!SCRIPTED) watchWindowState()
    // stored group → region (spec 16 test 13); layouts wait for it only as long as it takes to answer;
    // it names the record's spaces, so it is asked for only after the sign-in (21 §0.2)
    let assigned: Record<string, string> = {}
    const assignedReady = whenRecordOpen()
      .then(() => getAssignments())
      .then((a) => {
        assigned = a
      })
      .catch(() => undefined)
    // the layout worker (09 §1.3) lives only while there is work: it holds its own copy of the columns
    // and the atlas, so it ends after 30 s without a request and when the window is parked; the next
    // request starts a new one, which loads the snapshot again and then lays out the form asked for
    let worker: Worker | null = null
    let workerReady = false
    /** the id of the last layout that landed (a recording waits for the one it asked for) */
    let landed = 0
    const filmMode = new URLSearchParams(window.location.hash.slice(1)).has('film')
    let idleTimer = 0
    const stopWorker = (): void => {
      window.clearTimeout(idleTimer)
      worker?.terminate()
      worker = null
      workerRef.current = null
      workerReady = false
    }
    const restWorker = (): void => {
      window.clearTimeout(idleTimer)
      // film: frames are rendered slower than real time, the worker must not end between two forms
      if (!hash.has('film')) idleTimer = window.setTimeout(stopWorker, WORKER_IDLE_MS)
    }
    const startWorker = (): void => {
      const w = new Worker(new URL('./workers/viz.worker.ts', import.meta.url), { type: 'module' })
      worker = w
      workerRef.current = w
      w.onmessage = onWorker
      // the start film asks for the template only (21 §0.2): the record waits for the sign-in
      if (filmWanted()) {
        const req: WorkerRequest = { type: 'template' }
        w.postMessage(req)
      }
      // a reopened window first reads its saved state: the first layout is then the one it was left in
      void Promise.all([
        whenRecordOpen().then(() => (worker === w ? fetchBinary('/api/viz/snapshot') : null)),
        restoreReady.catch(() => undefined),
      ])
        .then(([buf]) => {
          if (worker !== w || buf === null) return
          const req: WorkerRequest = { type: 'load', buf }
          w.postMessage(req, [buf])
        })
        .catch((e: unknown) => {
          useViz.getState().setError(e instanceof Error ? e.message : 'Could not load the record')
        })
    }
    engine.onPark = stopWorker
    const onWorker = (e: MessageEvent<WorkerResponse>): void => {
      const m = e.data
      restWorker()
      const viz = useViz.getState()
      if (m.type === 'error') {
        landed = reqId.current
        viz.setError(m.message)
        return
      }
      if (m.type === 'template') {
        if (!filmWanted() || film !== null) return
        film = new StartFilm(
          {
            engine,
            restoreView: () => {
              applyView()
            },
            ended: () => {
              film = null
              booted = true
              stands('boot')
              // a demo asked for in the hash runs after the start film too (an open record with a profile)
              if (demo !== null)
                director.after(0.3, () => {
                  demoWhenReady(demo, engine)
                })
            },
          },
          {
            layout: {
              count: m.target.length / 4,
              dataCount: 0,
              target: m.target,
              color: m.color,
              size: m.size,
              group: m.group,
              flags: m.flags,
              home: engine.camera.state,
              baseSize: 2.6,
              radius: 2.4,
            },
            brainCount: m.brainCount,
            stride: m.stride,
            center: m.center,
            radius: m.radius,
            fit: m.fit,
          },
        )
        return
      }
      if (m.type === 'mesh') {
        engine.setOutline(m)
        window.__cortexMesh = true
        return
      }
      if (m.type === 'loaded') {
        workerReady = true
        vizIndex.refs = m.refs
        vizIndex.layers = m.layers
        vizIndex.t = m.t
        vizIndex.source = m.source
        vizIndex.seal = m.seal
        byRef = null
        viz.setLoaded(m.meta, m.spaces)
        requestForm(viz.form)
        // a search the person left open lights its hits again now that the particles have their ids
        if (REOPENED && useStore.getState().query.trim() !== '') void useStore.getState().search()
        return
      }
      if (m.id !== reqId.current) return // latest wins (09 §1.3)
      landed = m.id
      // the saved picture of a reopened window is on screen and the record came out the same: nothing
      // moves, the picture only gets its dates (time window) from here on
      const before = restored
      restored = null
      const quiet = before !== null && before.form === m.form && sameLayout(before.layout, m)
      const aspect = canvas.clientWidth / Math.max(1, canvas.clientHeight)
      const bounds = boundsWith(m.target, vizIndex.layers.length, m.anchors)
      const inset = lensInset(canvas)
      // the anatomy polish (phase 6): node bytes, streams, the brain's box
      vizIndex.aux = m.aux ?? null
      vizIndex.anatomyFx = m.anatomyFx ?? null
      engine.anatomy.on = m.form === 'anatomy'
      engine.setStreams(m.anatomyFx?.streams ?? [])
      if (m.anatomyFx !== undefined) engine.anatomy.box = m.anatomyFx.box
      const layout: Layout = {
        count: m.target.length / 4,
        dataCount: vizIndex.layers.length,
        target: m.target,
        ...(m.aux !== undefined ? { aux: m.aux } : {}),
        ...(m.entryGroup !== undefined ? { entryGroup: m.entryGroup } : {}),
        ...(m.flowP !== undefined && m.paths !== undefined ? { flowP: m.flowP, paths: m.paths } : {}),
        color: m.color,
        size: m.size,
        group: m.group,
        flags: m.flags,
        times: vizIndex.t,
        home: quiet
          ? before.layout.home
          : home(m.form, aspect, useViz.getState().spec.dims, bounds, inset, canvas.clientWidth, {
              ...frameInsets(canvas),
              w: canvas.clientWidth,
              h: canvas.clientHeight,
            }),
        baseSize: m.form === 'anatomy' || m.form === 'spheres' ? 2.6 : m.form === 'grid' ? 3.0 : 2.2,
        radius: m.form === 'anatomy' ? 2.4 : 1.6,
      }
      // the start film takes the record's first layout for its act E (it stages it then)
      const toFilm = film !== null && film.wantsLayout()
      if (!quiet && !toFilm) stage(layout, m, bounds)
      if (toFilm) {
        film?.takeLayout(layout, () => {
          stage(layout, m, bounds)
        })
      } else if (quiet) {
        // the engine keeps the picture it has; nothing to do
      } else if (!booted && REOPENED) {
        // no saved picture fits (none yet, or the form's settings changed): the form still stands at
        // once where the camera was, without the boot
        booted = true
        if (savedCamera !== null) engine.resumeAt(savedCamera.time)
        engine.setLayout(layout, { instant: true })
        placeCamera()
        engine.settle()
        stands('worker')
      } else if (before !== null) {
        // the record changed while the window was closed: the picture flows into the new layout and
        // the camera stays where the person left it
        director.request({
          id: 'morph',
          channel: 'major',
          priority: 1,
          run: () =>
            timed(
              engine.motion === 'off' ? 240 : engine.motion === 'calm' ? 900 : 1200,
              () => {
                useViz.getState().setMorphing(true)
                engine.setLayout(layout, { cause: [-1.6, 0.4, 0], camera: false })
              },
              () => {
                useViz.getState().setMorphing(false)
              },
            ),
        })
      } else if (!booted && demo === 'birth') {
        // the birth demo replaces the boot: the form grows from nothing (09 §9.2)
        booted = true
        engine.setLayout(layout, { instant: true })
        useViz.getState().setBootPhase('birth')
        runDemo(demo, engine)
      } else if (!booted) {
        // boot (09 §9.1): heartbeat dot 0–620 ms, then the burst into the form
        booted = true
        engine.setLayout(layout, { instant: true })
        // nothing is visible before the boot reveals it, in every motion mode: the first presented
        // frame must not show the finished picture (critic round 3: one-frame flash in Calm and Off)
        engine.setTimeWindow([1e9, 1e9], true)
        engine.hideStructure()
        director.request({
          id: 'boot',
          channel: 'major',
          priority: 1,
          run: () => {
            const full = engine.motion === 'full'
            useViz.getState().setBootPhase('pulse')
            vizIndex.bootT0 = engine.simTime
            bootScramble(engine.motion) // UI texts scramble in, counters roll (09 §9.1)
            const calm = engine.motion === 'calm'
            const t1 = director.after(full ? 0.62 : 0, () => {
              // instant: the burst (and Calm's in-place fade, Off's picture fade) are the reveal
              engine.setTimeWindow([-1e9, 1e9], true)
              useViz.getState().setBootPhase('burst')
              // Full bursts out of the heartbeat; Calm fades in place, staggered; Off fades in 200 ms
              if (full) {
                engine.burst(layout.home.target)
                engine.revealStructure(0.25, 0.95) // done at 1.82 s: the boot ends within 2,000 ms (09 §9.1)
              } else if (calm) {
                // every point (structure included) starts at α 0 and fades in at its place
                engine.appearInPlace(layout.home.target)
                engine.revealStructure(0, 0.01)
              } else {
                engine.fadeIn(0.2)
                engine.revealStructure(0, 0.01)
              }
            })
            return timed(
              full ? 1900 : calm ? 900 : 200,
              () => undefined,
              () => {
                director.cancelTimer(t1)
                engine.setTimeWindow([-1e9, 1e9], true)
                if (useViz.getState().bootPhase === 'pulse') engine.revealStructure(0, 0.18)
                useViz.getState().setBootPhase('done')
                stands('boot')
                // measurement of close and reopen (scripts/ramcheck.mjs): leave the default picture, so
                // that "everything where it was" is told apart from "everything at its default"
                const arrange = hash.get('arrange')
                if (arrange !== null && FORMS.includes(arrange))
                  director.after(0.4, () => {
                    useViz.getState().setForm(arrange as FormName)
                    useViz.getState().setDrawer(true)
                    useViz.getState().setLens({ collapsed: true })
                    director.after(2.2, () => {
                      const now = performance.now() / 1000
                      engine.camera.orbitStep(40, -18, now)
                      engine.camera.zoomBy(0.8, vizIndex.layout?.radius ?? 1.6, now)
                      cameraMoved()
                    })
                  })
                if (demo !== null)
                  director.after(0.3, () => {
                    demoWhenReady(demo, engine)
                  })
              },
            )
          },
        })
      } else {
        // morph (09 §9.3): the director lets one major sequence run; morph → morph redirects
        director.request({
          id: 'morph',
          channel: 'major',
          priority: 1,
          run: () => {
            // an undo plays the morph backwards at 1.25× tempo (09 §8.4, ai/window.ts)
            const reverse = vizIndex.reverseNext
            vizIndex.reverseNext = false
            return timed(
              morphMs(engine.motion, reverse),
              () => {
                useViz.getState().setMorphing(true)
                engine.setLayout(layout, {
                  cause: [-1.6, 0.4, 0],
                  reverse,
                  ...(reverse && engine.motion !== 'off' ? { duration: undoSeconds(engine.motion) } : {}),
                })
              },
              () => {
                useViz.getState().setMorphing(false)
              },
            )
          },
        })
      }
      if (m.assignments !== undefined) {
        const changed = m.assignments.filter(([k, id, u]) => assigned[`${k}:${id}`] !== u)
        if (changed.length > 0) {
          for (const [k, id, u] of changed) assigned[`${k}:${id}`] = u
          void saveAssignments(changed).catch(() => undefined)
        }
      }
      window.__cortexReady = true
      const info = { form: m.form, ms: m.ms, anchors: m.anchors, sentence: m.sentence }
      // Off: the labels and rings of the new form arrive with the swap, not while the old form still
      // fades out (critic round 5: old labels vanished on a lit picture, new ones popped in)
      // Full/Calm: the old labels fade out over 120 ms first; the new ones are hidden until the flight
      // lands anyway (critic round 7: all labels cut out in one frame at every morph start)
      const hadLabels = viz.anchors.length > 0
      const wait = engine.offSwapIn > 0 ? engine.offSwapIn : engine.isMorphing() && hadLabels ? 0.13 : 0
      if (wait > 0)
        director.after(wait, () => {
          viz.setLayoutInfo(info)
          useAnswerB.getState().setOverlay(m.form, m.overlay ?? null)
          useRange.getState().setOverlay(m.form, m.rangeOverlay ?? null)
          useLab.getState().setOverlay(m.form, m.labOverlay ?? null, engine.simTime)
        })
      else {
        viz.setLayoutInfo(info)
        useAnswerB.getState().setOverlay(m.form, m.overlay ?? null)
        useRange.getState().setOverlay(m.form, m.rangeOverlay ?? null)
        useLab.getState().setOverlay(m.form, m.labOverlay ?? null, engine.simTime)
      }
    }
    /** what the next request of a Range view (or Clusters by field) carries (range/store.ts) */
    let nextRange: RangeParams | undefined
    /** what the next request of an answer view carries (answers/store.ts) */
    let nextAnswer: AnswerBParams | undefined
    /** what the next request of a phase-8 view carries (lab/store.ts) */
    let nextLab: LabParams | undefined
    const requestForm = (f: FormName): void => {
      reqId.current++
      const id = reqId.current
      // the first layout waits for the stored assignment (a few ms); later ones find it loaded
      // an answer view reads what it needs besides the snapshot first (answers/store.ts), a Range view
      // its fields, bridges, transfers or lineage (range/store.ts)
      const sp0 = useViz.getState().spec
      void Promise.all([
        answerParams(f),
        rangeParams(f, sp0.groupBy, sp0.colorBy),
        labParams(f),
        assignedReady,
      ]).then(([answer, range, lab]) => {
        nextAnswer = answer
        nextRange = range
        nextLab = lab
        sendForm(f, id)
      })
    }
    // the camera is part of where the person left the window: save it when they let go of it
    const cameraMoved = (): void => {
      if (!SCRIPTED) saveViewSoon()
    }
    const sendForm = (f: FormName, id: number): void => {
      // no worker (it ended idle) or its data is still loading: once loaded it lays out the current form
      if (worker === null) startWorker()
      if (worker === null || !workerReady) return
      window.clearTimeout(idleTimer)
      const aspect = canvas.clientWidth / Math.max(1, canvas.clientHeight)
      const sp = useViz.getState().spec
      const req: WorkerRequest = {
        type: 'layout',
        id,
        form: f,
        aspect,
        order: sp.order,
        groupBy: sp.groupBy,
        colorBy: sp.colorBy,
        dims: f === 'anatomy' && sp.dims === 2 ? 2 : sp.dims,
        largest: sp.largest,
        assign: assigned,
        blend: useViz.getState().view.layoutMix,
        hideUnsorted: useViz.getState().view.hideUnsorted,
        ...(nextRange !== undefined ? { range: nextRange } : {}),
        ...(nextAnswer !== undefined ? { answer: nextAnswer } : {}),
        ...(nextLab !== undefined ? { lab: nextLab } : {}),
        api: window.__CORTEX_API__ ?? null,
        around: sp.around ?? 'hour',
        capacity: engine.capacity,
      }
      worker.postMessage(req)
    }
    useViz.getState().setRequest(requestForm)
    // the onboarding's first import: new entries arrive, the record is read again (a new worker loads
    // the snapshot) and the form on screen is laid out with them
    vizIndex.reload = () => {
      stopWorker()
      requestForm(useViz.getState().form)
    }
    // D-109: a window that got its token only at the first sign-in (the shell's trust step) reads the
    // record again — the layout asked before it had no address
    const apiReady = (): void => {
      vizIndex.reload?.()
    }
    window.addEventListener('cortex:api', apiReady)

    // search wave (09 §9.9): hits of the sidebar search light up as a front runs left to right
    const unsub = useStore.subscribe((st, prev) => {
      if (st.results === prev.results && st.query === prev.query) return
      // the result list opens on the right half; the form leans left so its hits stay in view
      const base = vizIndex.layout?.home.panX ?? 0
      const lean = st.query.trim() === '' ? base : base - 0.24 * engine.canvas.clientWidth
      if ((st.query.trim() === '') !== (prev.query.trim() === '')) engine.camera.goTo({ panX: lean })
      if (st.query.trim() === '') {
        engine.setHighlight(null)
        return
      }
      // first the page in hand, then every match from the service (a second, weaker wave in the spec)
      const light = (nums: Iterable<number>, wave: boolean): void => {
        const hits = new Uint8Array(engine.capacity)
        const oids: number[] = []
        for (const n of nums) {
          const oid = oidOfRef(n)
          if (oid >= 0) {
            hits[oid] = 255
            oids.push(oid)
          }
        }
        engine.setHighlight(hits, 0, wave)
        // recall firing (16 §2.3): in the anatomy, pulses run along the brain's paths between the
        // regions the hits lie in
        if (wave) void fireRecall(oids)
      }
      const page: number[] = []
      for (const h of st.results) if (h.num !== undefined) page.push(h.num)
      light(page, true)
      if (st.query !== prev.query || st.results !== prev.results) {
        const q = st.query
        void searchNums(q)
          .then((all) => {
            if (useStore.getState().query === q) light(all, false)
          })
          .catch(() => undefined)
      }
    })
    // VIEW drawer settings act live (08 §5.16)
    const applyView = (): void => {
      const st = useViz.getState()
      const v = st.view
      engine.motion = st.motion
      document.documentElement.dataset['motion'] = st.motion
      engine.magnet = v.magnet
      engine.speed = v.speed
      engine.sizeScale = v.pointSize
      engine.grain = v.grain
      engine.flow = v.flow
      engine.trails = v.trails
      applyLayers(engine, st.form, v)
      engine.glow = v.glow
      engine.governor.cap = v.performance ? 2 : 5
      engine.camera.turning = turningSpeed(st.form, v)
      // theme and palette (08 §2.2, §2.3): the engine re-reads the tokens after a change
      // in the same step as the change, so page and canvas switch together (critic p5 item 8)
      applyAppearance(v, undefined, () => {
        engine.refreshTheme()
      })
    }
    applyView()
    if (!REOPENED) void useViz.getState().loadView().then(applyView)
    // "Follow system" switches with macOS's appearance
    const unsubScheme = onSystemScheme(applyView)
    const unsubMotion = useViz.subscribe((st, prev) => {
      if (st.windowCount !== prev.windowCount) {
        let total = 0
        for (const l of vizIndex.layers) if (l === 0) total++
        engine.windowShare = st.windowCount === null ? 1 : st.windowCount / Math.max(1, total)
      }
      if (st.motion !== prev.motion || st.view !== prev.view) applyView()
      // the layout itself changes with the blend and with "Hide unsorted" (latest request wins)
      if (st.view.layoutMix !== prev.view.layoutMix || st.view.hideUnsorted !== prev.view.hideUnsorted)
        st.request?.(st.form)
    })
    const unsubTutorial = useTutorial.subscribe((st, prev) => {
      if (st.on !== prev.on) applyView()
    })
    engine.start()
    if (hash.has('film')) engine.step(0) // freeze on a virtual clock; the recorder advances it
    startWorker()
    // a worker that ended idle while the sign-in stood starts again when the record opens
    let disposed = false
    const armRecord = (): void => {
      void whenRecordOpen().then(() => {
        if (worker === null && !disposed) startWorker()
      })
    }
    armRecord()
    // the record locks while the window is open (21 §1): the worker and its copy of the record go, the
    // particles fly back into the template, the film's short form brings the window
    const unsubFlow = useStartFlow.subscribe((st, prev) => {
      if (st.stage !== 'film' || prev.stage === 'film' || film !== null || !st.filmDriven) return
      stopWorker()
      vizIndex.refs = new Float64Array(0)
      vizIndex.layers = new Uint8Array(0)
      vizIndex.t = new Float32Array(0)
      vizIndex.source = new Uint8Array(0)
      vizIndex.seal = new Uint8Array(0)
      byRef = null
      startWorker()
      armRecord()
    })

    // pointer (16 §1.2): magnetism, shock wave on click; drag orbits every form (⇧ or right button pans),
    // wheel and pinch zoom onto the point under the cursor, two-finger swipe orbits, rotate gesture rolls
    let drag: { x: number; y: number; t: number; moved: boolean; pan: boolean } | null = null
    let lastMove: { x: number; y: number; t: number } | null = null
    const local = (e: MouseEvent): [number, number] => {
      const r = canvas.getBoundingClientRect()
      return [e.clientX - r.left, e.clientY - r.top]
    }
    const radius = (): number => vizIndex.layout?.radius ?? 1.6
    const onDown = (e: PointerEvent): void => {
      if (film?.active === true) return // the film takes clicks itself (skip)
      const [x, y] = local(e)
      drag = { x, y, t: performance.now() / 1000, moved: false, pan: e.shiftKey || e.button === 2 }
      engine.pickAt = null
      engine.camera.beginDrag(performance.now() / 1000)
      director.input()
      canvas.setPointerCapture(e.pointerId)
    }
    const onMove = (e: PointerEvent): void => {
      if (film?.active === true) return // no hover, no magnet on the template
      const [x, y] = local(e)
      if (drag !== null) {
        const now = performance.now() / 1000
        const dx = x - drag.x
        const dy = y - drag.y
        if (Math.abs(dx) + Math.abs(dy) > 2) drag.moved = true
        if (drag.pan || e.shiftKey) engine.camera.panBy(dx, dy, now)
        else engine.camera.rotateBy(dx, dy, now, now - drag.t)
        drag = { x, y, t: now, moved: drag.moved, pan: drag.pan }
        return
      }
      // magnetism: cursor speed in px/s raises the force (09 §9.6)
      const now = performance.now()
      const speed =
        lastMove === null
          ? 0
          : Math.hypot(x - lastMove.x, y - lastMove.y) / Math.max(0.001, (now - lastMove.t) / 1000)
      lastMove = { x, y, t: now }
      engine.setPointer(engine.worldAt(x, y), speed)
      engine.pickAt = [x, y]
      vizIndex.pointer = [x, y]
    }
    const onUp = (e: PointerEvent): void => {
      if (film?.active === true) return
      const [x, y] = local(e)
      engine.camera.endDrag(performance.now() / 1000)
      if (drag !== null && !drag.moved && e.button === 0) {
        engine.shock(engine.worldAt(x, y))
        // click on a particle: select it and open the record in the inspector (08 §4.7)
        const oid = engine.hover
        engine.select(oid)
        // a click on a region or a nerve pins its card (16 §2.5)
        useAnat.getState().pin(cardFor(oid))
        if (oid >= 0 && vizIndex.layers[oid] === 0) {
          void textFor(oid).then((it) => {
            if (it !== null) void useStore.getState().select(it.id)
          })
        } else if (oid < 0) {
          void useStore.getState().select(null)
        }
      }
      engine.pickAt = [x, y]
      if (drag?.moved === true) cameraMoved()
      drag = null
    }
    const onLeave = (): void => {
      vizIndex.pointer = null
      engine.setPointer(null)
      lastMove = null
      engine.pickAt = null
    }
    const pointOf = (oid: number): [number, number, number] | null => {
      const l = vizIndex.layout
      if (l === null || oid < 0 || oid >= l.count) return null
      return [l.target[oid * 4] ?? 0, l.target[oid * 4 + 1] ?? 0, l.target[oid * 4 + 2] ?? 0]
    }
    const onWheel = (e: WheelEvent): void => {
      e.preventDefault()
      if (film?.active === true) return
      director.input()
      const [x, y] = local(e)
      const now = performance.now() / 1000
      // pinch arrives as a wheel event with ctrlKey; a trackpad swipe has fractional or sideways deltas
      const trackpad = e.deltaMode === 0 && (e.deltaX !== 0 || !Number.isInteger(e.deltaY))
      if (!e.ctrlKey && trackpad) {
        engine.camera.rotateBy(-e.deltaX, -e.deltaY, now, 1 / 60)
        cameraMoved()
        return
      }
      const factor = Math.exp(e.deltaY * (e.ctrlKey ? 0.01 : 0.00113))
      engine.camera.zoomAt(factor, pointOf(engine.hover) ?? engine.worldAt(x, y), radius(), now)
      cameraMoved()
    }
    // WebKit gestures (the Tauri window): rotate rolls, scale zooms
    let gestureRot = 0
    let gestureScale = 1
    const onGestureStart = (e: Event): void => {
      e.preventDefault()
      gestureRot = 0
      gestureScale = 1
    }
    const onGestureChange = (e: Event): void => {
      e.preventDefault()
      const g = e as Event & { rotation?: number; scale?: number }
      const now = performance.now() / 1000
      const rot = ((g.rotation ?? 0) * Math.PI) / 180
      engine.camera.rollBy(rot - gestureRot, now)
      gestureRot = rot
      const sc = g.scale ?? 1
      if (sc > 0) engine.camera.zoomBy(gestureScale / sc, radius(), now)
      gestureScale = sc
      cameraMoved()
    }
    const onDouble = (e: MouseEvent): void => {
      // on an object: fly there and come closer; on empty space: back to the start view (16 §1.1)
      const p = pointOf(engine.hover)
      if (p !== null && vizIndex.layers[engine.hover] !== undefined) engine.camera.focus(p)
      else engine.camera.resetToHome()
      cameraMoved()
      e.preventDefault()
    }
    canvas.addEventListener('dblclick', onDouble)
    canvas.addEventListener('gesturestart', onGestureStart)
    canvas.addEventListener('gesturechange', onGestureChange)
    canvas.addEventListener('contextmenu', (e) => {
      e.preventDefault()
    })
    // keyboard (16 §1.2): arrows orbit 15° (⇧ 90°), 0 start view, F focus selection, T turning, ⌥1–6 views
    const onKey = (e: KeyboardEvent): void => {
      const el = document.activeElement
      if (
        el instanceof HTMLInputElement ||
        el instanceof HTMLTextAreaElement ||
        el instanceof HTMLSelectElement
      )
        return
      if (e.metaKey || e.ctrlKey || film?.active === true) return
      const now = performance.now() / 1000
      const step = e.shiftKey ? 90 : 15
      const views: FixedView[] = ['front', 'back', 'left', 'right', 'top', 'bottom']
      const digit = /^Digit([1-6])$/.exec(e.code)
      if (e.altKey && digit !== null) {
        const v = views[Number(digit[1]) - 1]
        if (v !== undefined) {
          engine.camera.fixedView(v, useViz.getState().form === 'anatomy')
          useViz.getState().setCameraNote(v)
        }
      } else if (e.key === 'ArrowLeft') engine.camera.orbitStep(-step, 0, now)
      else if (e.key === 'ArrowRight') engine.camera.orbitStep(step, 0, now)
      else if (e.key === 'ArrowUp') engine.camera.orbitStep(0, -step, now)
      else if (e.key === 'ArrowDown') engine.camera.orbitStep(0, step, now)
      else if (e.key === '0' && !e.altKey) {
        engine.camera.resetToHome()
        useViz.getState().setCameraNote('home')
      } else if (e.key === 'f' || e.key === 'F') {
        const p = pointOf(engine.selected)
        if (p !== null) engine.camera.focus(p)
      } else if (e.key === 't' || e.key === 'T') {
        const v = useViz.getState().view
        useViz.getState().setView({ turning: !v.turning })
      } else if ((e.key === 'x' || e.key === 'X') && useViz.getState().form === 'anatomy') {
        // the explosion view (16 §2.5): lobes, cerebellum, brainstem and cord apart, and back
        useAnat.getState().toggleExplode()
      } else return
      director.input()
      cameraMoved()
      e.preventDefault()
    }
    window.addEventListener('keydown', onKey)
    // hidden (minimised, covered, screen off): the loop stands; after 5 s the engine lets go of its
    // targets and the worker ends; back: they are built again in the first frame (spec 20 §2, §3.3)
    const onVisibility = (): void => {
      engine.setHidden(document.hidden)
    }
    onVisibility()
    canvas.addEventListener('pointerdown', onDown)
    canvas.addEventListener('pointermove', onMove)
    canvas.addEventListener('pointerup', onUp)
    canvas.addEventListener('pointerleave', onLeave)
    canvas.addEventListener('wheel', onWheel, { passive: false })
    document.addEventListener('visibilitychange', onVisibility)
    // the tutorial swapped the record behind the service (08 §5.17): load the other record's points
    const onRecordSwitched = (): void => {
      stopWorker()
      startWorker()
    }
    window.addEventListener(RECORD_SWITCHED, onRecordSwitched)
    return () => {
      window.removeEventListener(RECORD_SWITCHED, onRecordSwitched)
      canvas.removeEventListener('pointerdown', onDown)
      canvas.removeEventListener('pointermove', onMove)
      canvas.removeEventListener('pointerup', onUp)
      canvas.removeEventListener('pointerleave', onLeave)
      canvas.removeEventListener('wheel', onWheel)
      canvas.removeEventListener('dblclick', onDouble)
      canvas.removeEventListener('gesturestart', onGestureStart)
      canvas.removeEventListener('gesturechange', onGestureChange)
      window.removeEventListener('keydown', onKey)
      document.removeEventListener('visibilitychange', onVisibility)
      unsub()
      window.removeEventListener('cortex:api', apiReady)
      vizIndex.reload = null
      unsubMotion()
      unsubTutorial()
      unsubScheme()
      unsubFlow()
      disposed = true
      offPressure()
      offAnat()
      offAlive()
      delete window.__cortexFlush
      stopWorker()
      engine.dispose()
      engineRef.current = null
    }
  }, [])

  // form or view spec changes from the lens panel
  const spec = useViz((st) => st.spec)
  useEffect(() => {
    if (useViz.getState().meta !== null) useViz.getState().request?.(form)
  }, [form, spec])

  // the canvas's own overlays belong to the app: none of them shows while the start film runs (critic
  // round 1: the histogram and the view cube stood in the welcome)
  const started = useStartFlow((st) => st.stage === 'app')
  // the first start's birth (09 §9.2): nothing stands before the brain is born from the record's points
  const birthHeld = useBirthHold((st) => st.held)
  // a record with no entries: the anatomy's structure alone is not a brain of the person's; nothing
  // stands until the first entry arrives (critic 7A round 2: a full brain beside "0 entries"; D-119)
  const emptyRecord = useStore((st) => st.status !== null && st.status.counts.records === 0)
  const held = birthHeld || (started && emptyRecord)
  return (
    <>
      <canvas
        ref={ref}
        className={s.canvas}
        aria-label="Your record as particles"
        style={held ? { opacity: 0 } : undefined}
        data-held={birthHeld ? 'birth' : held ? 'empty' : undefined}
      />
      {started && !held ? (
        <>
          <Watermark />
          <Fx />
          <Searchlight />
          <Sparks />
          <AiLayer />
          <TutorialPanel />
          <Rings />
          <RangeLines />
          <LabLines />
          <AnswerLines />
          <FlowMotion />
          <ViewCube />
          <Labels />
          <Histogram />
          <Tooltip />
          <RegionPin />
          <AliveOverlay />
        </>
      ) : null}
    </>
  )
}
