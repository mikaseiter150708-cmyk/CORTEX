// The signature `startfilm` (spec 21 §2, §6, §7): the cold start of CORTEX. Act A — real code lines of
// CORTEX write themselves along the contours of the template brain in 3D, nodes flash where paths meet,
// the camera turns 12° and pushes in 6 %. Act B — every character becomes a particle that flies onto a
// hub of the template, the brain's nodes come out of the lines, and the brain stands as a net: hubs,
// fibres between them that draw themselves, impulses hopping along the fibres, a heartbeat. Act C —
// sparks fly from the hubs along rays onto the sign-in window's frame and the letters of its wordmark,
// which the real window then fades in over; the brain dims to 35 % and rises 8 %, thinking on. Act D —
// the window bursts outward into the brain, "Welcome, {name}" writes itself in code (scramble, block
// cursor, side streams; drawn after the bloom, crisp) and its letters fly into the brain while the record
// loads. Act E — the particles morph from the template into the last view with the real data, colours
// easing in, the cord growing down from the stem, the camera gliding into the app's view; the panels
// draw in as in the boot (09 §9.1 from 620 ms). Everything runs on the engine clock (film mode records it
// frame-exactly), in the one graphics context, in the director's `major` channel.
//
// Before the sign-in nothing of the record is asked for or drawn: the brain is the atlas template from
// the layout worker, and `useViz.particleSource` says so (21 §0.2, test 3). After act E the film's glyph
// atlas, path buffers, plans and code lines are released (spec 20; `window.__cortexMemory().film`).
import { flushSync } from 'react-dom'
import { bootScramble } from '../lib/bootScramble'
import { director, mark, type SequenceHandle } from '../canvas/director/Director'
import { hash01, staggerDelays, type Engine, type Layout } from '../canvas/engine/Engine'
import { Camera, type CameraState } from '../canvas/engine/camera/Camera'
import { project, type Vec3 } from '../canvas/engine/math'
import { parseColor } from '../canvas/engine/palette'
import { useViz } from '../canvas/vizStore'
import { recordOpen, registerFilm, useStartFlow, type Rect } from './flow'
import { useLock } from './lockStore'
import { FilmLayer, type FilmUniforms } from './filmLayer'
import {
  actAInstances,
  glyphIndex,
  hubNet,
  Instances,
  KIND,
  netFibres,
  netImpulses,
  netTwinkles,
  parseBrainPaths,
  pathPoint,
  planPaths,
  SCRAMBLE,
  seeded,
  T,
  warp,
  type BrainPaths,
  type Fit,
  type GlyphMeta,
  type HubNet,
  type PathPlan,
} from './filmPlan'
import codelinesUrl from './codelines.txt?url'
import pathsUrl from './brain_paths.bin?url'
import glyphsUrl from './glyphs.png?url'
import glyphMeta from './glyphs.json'

// the film drives the start: the page mounts the canvas before the sign-in (flow.ts)
registerFilm()

const HASH =
  typeof window === 'undefined' ? new URLSearchParams() : new URLSearchParams(window.location.hash.slice(1))
/** `#demo=startfilm` (scripts/demo.mjs): the film plays without a lock service; the sign-in is simulated
 *  through the flow store (no password in a recording) with the display name "Lena". */
export const DEMO = HASH.get('demo') === 'startfilm'
if (DEMO) useStartFlow.getState().begin('cold', 'unlock')

const DEG = Math.PI / 180
/** the template brain's brightness in the film (it carries the picture alone: no data nodes) */
const FULL = 1.3
const DIM = 0.35
/** Points FLAG.HUB: the worker marks the template's hubs (the app's anatomy keeps the same ones) */
const HUB = 1 << 9
/** a fibre between two hubs spans at most this share of the brain's width (critic round 5) */
const FIBRE_MAX = 0.12
/** portrait framing: the radius the camera frames across the width (brain ≈ 80 % of the width) */
const PORTRAIT_FIT = 1.12
/** the sign-in window fades in over the sparks this long in the film's hand-over (LoginPanel) */
const HANDOVER_S = 0.33

/** The template brain from the layout worker: atlas shape only, no record data. */
export interface TemplateBrain {
  layout: Layout
  brainCount: number
  /** template node t is the anatomy's structure node t · stride */
  stride: number
  center: Vec3
  radius: number
  fit: Fit
}

/** What the canvas view does for the film. */
export interface FilmHost {
  engine: Engine
  /** the engine's settings back from the VIEW drawer (structure, glow …) */
  restoreView: () => void
  /** the film is over: the canvas boots normally from here (stands, demos, labels) */
  ended: () => void
}

interface Assets {
  meta: GlyphMeta
  brain: BrainPaths
  lines: string[]
  image: HTMLImageElement
}

async function loadAssets(fit: Fit): Promise<Assets> {
  const [lines, bin, image] = await Promise.all([
    fetch(codelinesUrl).then((r) => r.text()),
    fetch(pathsUrl).then((r) => r.arrayBuffer()),
    (async () => {
      const img = new Image()
      img.decoding = 'async'
      img.src = glyphsUrl
      await img.decode()
      return img
    })(),
  ])
  return {
    meta: glyphMeta,
    brain: parseBrainPaths(bin, fit),
    lines: lines.split('\n').filter((l) => l !== ''),
    image,
  }
}

/** The point at fraction u along a window's frame, clockwise from its top left corner (page px). */
function frameAt(r: Rect, u: number): [number, number] {
  const d = u * 2 * (r.w + r.h)
  if (d < r.w) return [r.x + d, r.y]
  if (d < r.w + r.h) return [r.x + r.w, r.y + d - r.w]
  if (d < 2 * r.w + r.h) return [r.x + r.w - (d - r.w - r.h), r.y + r.h]
  return [r.x, r.y + r.h - (d - 2 * r.w - r.h)]
}

/** A camera state between two (yaw the short way round). */
function blendCamera(a: CameraState, b: CameraState, u: number): CameraState {
  const mix = (x: number, y: number): number => x + (y - x) * u
  const dy = Math.atan2(Math.sin(b.yaw - a.yaw), Math.cos(b.yaw - a.yaw))
  return {
    target: [mix(a.target[0], b.target[0]), mix(a.target[1], b.target[1]), mix(a.target[2], b.target[2])],
    distance: mix(a.distance, b.distance),
    yaw: a.yaw + dy * u,
    pitch: mix(a.pitch, b.pitch),
    fovY: mix(a.fovY, b.fovY),
    panX: mix(a.panX, b.panX),
    panY: mix(a.panY, b.panY),
    roll: mix(a.roll ?? 0, b.roll ?? 0),
  }
}

const smooth = (x: number): number => {
  const t = Math.min(1, Math.max(0, x))
  return t * t * (3 - 2 * t)
}
const pulse = (x: number, w: number): number => (x <= 0 || x >= w ? 0 : Math.sin((Math.PI * x) / w) ** 2)

type Act = 'loading' | 'A' | 'B' | 'C' | 'idle' | 'D' | 'wait' | 'E' | 'done'

declare global {
  interface Window {
    /** test hook (spec 21 tests 3, 4, 11): where the film is and what it holds */
    __cortexFilm?: () => {
      act: string
      time: number
      glyphs: number
      instances: number
      hubs: number
      fibres: number
      welcome: string | null
      source: string
      /** the record's layout for act E has arrived */
      record: boolean
    }
  }
}

export class StartFilm {
  private layer: FilmLayer | null = null
  private assets: Assets | null = null
  private plans: PathPlan[] = []
  private act: Act = 'loading'
  private t0 = 0
  private n0 = 0
  private short = false
  /** Off / reduced motion or `start.film` off: the template fades in, the window stands at once */
  private still = false
  private calm = false
  private seed: number
  private rand: () => number
  private nD = 0
  private welcomeText: string | null = null
  private instances = 0
  private held: { layout: Layout; stage: () => void } | null = null
  private loadingOn = 0
  private viewGlow = 1
  private viewPeak = 0.5
  private viewDof = true
  private unsub: (() => void) | null = null
  private finish: (r: 'completed' | 'aborted') => void = () => undefined
  private released = false
  private gateWait: (() => void) | null = null
  private colors: { text: [number, number, number]; text3: [number, number, number] } = {
    text: [1, 1, 1],
    text3: [0.38, 0.38, 0.38],
  }
  private home: CameraState
  private panel: Rect = { x: 0, y: 0, w: 360, h: 300 }
  /** --line-strong as a brightness: the sparks' frame matches the real one */
  private lineStrong = 0.35
  /** the wordmark "cortex" that stands at the seed while the first lines leave it (act A) */
  private mark: HTMLDivElement | null = null
  /** the template brain as a net: hubs (its large, bright nodes) joined by fibres (act B) */
  private net: HubNet = { idx: [], edges: [], nbr: [] }
  /** act B: where each template node comes out of the code lines (x y z per node), else its own place */
  private emerge: Float32Array | null = null
  /** sparks that draw the window's frame (their brightness on the frame depends on how many) */
  private frameSparks = 0
  /** the wordmark's box above the window, CSS px (the sparks land on its letters) */
  private word: Rect | null = null
  /** points on the wordmark's letters, fractions of its box (sampled before the film starts) */
  private wordSamples: [number, number][] | null = null

  constructor(
    private host: FilmHost,
    private template: TemplateBrain,
  ) {
    const e = host.engine
    const film = HASH.has('film')
    this.seed = film ? Number(HASH.get('seed') ?? '7') : (Date.now() ^ 0x5eed) >>> 0
    this.rand = seeded(this.seed)
    const fm = HASH.get('startfilm') ?? useLock.getState().lock?.start_film ?? 'full'
    this.short = fm === 'short'
    this.still = e.motion === 'off' || fm === 'off'
    this.calm = e.motion === 'calm'
    const w = e.canvas.clientWidth
    const h = e.canvas.clientHeight
    const fov = 35 * DEG
    const c = template.center
    this.home = {
      target: [c[0], c[1], c[2]],
      // portrait: the brain fills about 80 % of the width, never the edges (critic round 2: 9:16 cut
      // the frontal and occipital poles)
      distance:
        w < h
          ? Camera.frameDistance(template.radius * PORTRAIT_FIT, fov, w / Math.max(1, h), 1)
          : Camera.frameDistance(template.radius, fov, w / Math.max(1, h), 0.86),
      // the app's anatomy view looks from yaw −12°, pitch 0: the film turns into that angle over act A and
      // stays near it, so the brain keeps one silhouette from the first line to the app (critic round 4)
      yaw: -24 * DEG,
      pitch: -2 * DEG,
      fovY: fov,
      panX: 0,
      // the brain sits a little high: the brainstem keeps clear of the bottom edge (critic round 2)
      panY: -(w < h ? 0.02 : 0.05) * h,
    }
    const st = getComputedStyle(document.documentElement)
    const col = (name: string, fb: string): [number, number, number] => {
      const [r, g, b, a] = parseColor(st.getPropertyValue(name) || fb)
      const k = a / 255 / 255
      return [r * k, g * k, b * k]
    }
    this.colors = {
      text: col('--text', 'rgb(255,255,255)'),
      text3: col('--text-3', 'rgba(255,255,255,0.38)'),
    }
    this.lineStrong = col('--line-strong', 'rgba(255,255,255,0.35)')[0]
    this.netUp()
    // the template brain stands in the engine from the first frame, hidden until act B reveals it
    useViz.setState({ particleSource: 'template' })
    e.setLayout(template.layout, { instant: true, camera: false })
    e.hideStructure()
    // the first frame stands as it is: no aperture or bloom easing in from before (critic: f8 pop)
    e.dof = false
    e.settle()
    e.breathing = true
    e.twinkleScale = 0
    e.breathCenter = template.center
    e.outlineAlpha = 0
    e.structure = FULL
    e.mind = 1
    e.camera.turning = 0
    this.viewGlow = e.glow
    this.viewPeak = e.peakTarget
    this.viewDof = e.dof
    e.peakTarget = 0 // the glyph heads must not pull the exposure down
    e.dof = false
    e.cameraDriver = (t) => this.cameraAt(t)
    e.sceneLayer = (f) => {
      if (this.layer === null) return
      this.layer.ink = e.look.ink
      this.layer.draw(f, this.uniforms(this.nominalAt(f.time)), 0)
    }
    e.overlayLayer = (f) => {
      if (this.layer === null || (this.act !== 'D' && this.act !== 'wait' && this.act !== 'E')) return
      this.layer.ink = e.look.ink
      this.layer.draw(f, this.uniforms(this.nominalAt(f.time)), 1)
    }
    e.frameListeners.add(this.tick)
    this.unsub = useStartFlow.subscribe((st, prev) => {
      if (st.stage === prev.stage && st.panelRect === prev.panelRect) return
      if (st.stage === 'signin' && prev.stage === 'film' && st.skipped) this.skipToWindow()
      if (st.stage === 'welcome' && prev.stage !== 'welcome') this.enterD()
      if (st.panelRect !== prev.panelRect && st.panelRect !== null) this.panel = st.panelRect
    })
    const rect = useStartFlow.getState().panelRect
    if (rect !== null) this.panel = rect
    else this.panel = { x: (window.innerWidth - 360) / 2, y: (window.innerHeight - 330) / 2, w: 360, h: 330 }
    window.addEventListener('pointerdown', this.onInput, true)
    window.addEventListener('keydown', this.onInput, true)
    window.__cortexFilm = () => ({
      act: this.act,
      time: this.nominal(),
      glyphs: this.layer?.glyphs ?? 0,
      instances: this.instances,
      hubs: this.net.idx.length,
      fibres: this.net.edges.length,
      welcome: this.welcomeText,
      source: useViz.getState().particleSource,
      record: this.held !== null,
    })
    const done = new Promise<'completed' | 'aborted'>((res) => {
      this.finish = res
    })
    const handle: SequenceHandle = {
      done,
      abort: () => {
        this.finishFast()
      },
    }
    director.request({ id: 'startfilm', channel: 'major', priority: 1, run: () => handle })
    void loadAssets(template.fit).then(
      (a) => {
        if (this.released) return
        this.assets = a
        // the wordmark's letters are sampled while the page still loads: drawing the font into a canvas
        // takes about 25 ms, too long for a frame of the film
        if (!this.still && !this.calm) this.wordSamples = this.wordTargets(640)
        this.begin()
      },
      () => {
        // without its assets the film is a plain start: the template fades in, the window stands
        this.still = true
        this.begin()
      },
    )
  }

  /** The template becomes a net of nodes (critic round 2: not a starfield): hubs — one per cell, large
   *  and bright —, a middle tier, and many small faint nodes between them; fibres join each hub to its
   *  nearest hubs (drawn by the film in act B). Sizes and light only: the shape stays the atlas's. */
  private netUp(): void {
    const t = this.template
    const l = t.layout
    const rand = seeded(this.seed ^ 0x4e7)
    // the brainstem: hubs only above it, and no stray tract nodes below its end (critic round 2: the
    // stem touched the bottom edge)
    let stemTop = -Infinity
    let stemLow = Infinity
    for (let i = t.brainCount; i < l.count; i++) {
      stemTop = Math.max(stemTop, l.target[i * 4 + 1] ?? 0)
      stemLow = Math.min(stemLow, l.target[i * 4 + 1] ?? 0)
    }
    // the cerebellum's samples run down the cord as tracts: only the cerebellum itself stays (above the
    // stem's middle, behind it), so the brain has the same cerebellum and the same slim stem in every act
    // and in the app's end view (critic round 3: the anatomy changed between the acts)
    // the brain's width in the side view: a fibre spans at most 12 % of it (critic round 5: long chords
    // across the brain read as a stock plexus)
    let x0 = Infinity
    let x1 = -Infinity
    for (let i = 0; i < t.brainCount; i++) {
      x0 = Math.min(x0, l.target[i * 4] ?? 0)
      x1 = Math.max(x1, l.target[i * 4] ?? 0)
    }
    const brainWidth = Math.max(1e-3, x1 - x0)
    const stemX = (y: number): number => 0.42 + 0.03 * Math.sin((y + 0.55) * 3)
    const tract = (i: number): boolean => {
      if ((l.group?.[i] ?? 0) !== 2001) return false
      const x = l.target[i * 4] ?? 0
      const y = l.target[i * 4 + 1] ?? 0
      return y < -1.02 || (y < -0.6 && Math.abs(x - stemX(y)) < 0.16)
    }
    // the hubs are the worker's (flag HUB, one per cell): the app's anatomy keeps the same nodes as its
    // hubs, so the net the film builds is the brain the app shows (critic round 5: the end view was fog)
    this.net = hubNet(
      l.target,
      t.brainCount,
      t.radius * 0.2,
      1,
      rand,
      (i) =>
        ((l.flags?.[i] ?? 0) & HUB) !== 0 &&
        !tract(i) &&
        ((l.target[i * 4 + 1] ?? 0) > stemTop || (l.group?.[i] ?? 0) === 2001),
      FIBRE_MAX * brainWidth,
    )
    const hub = new Uint8Array(t.brainCount)
    for (const i of this.net.idx) hub[i] = 1
    for (let i = 0; i < t.brainCount; i++) {
      // the tiers from a hash of the node (the worker's `midTier`): the app's anatomy keeps the same
      // middle tier brighter, so the brain the film hands over is the one the app shows
      rand()
      const r = hash01(i * t.stride * 19 + 7)
      const lit = l.target[i * 4 + 3] ?? 1
      if ((l.target[i * 4 + 1] ?? 0) < stemLow || tract(i)) {
        l.target[i * 4 + 3] = 0
      } else if (hub[i] === 1) {
        // a clear hierarchy of hubs (critic round 3: a stock plexus of equal nodes): a few large and
        // bright, most of them smaller
        // the same size as the worker gives the app's hub (hubSize: there half of it)
        const k = hash01(i * t.stride * 11 + 2)
        l.size[i] = 2.4 + 3.4 * k * k * k
        l.target[i * 4 + 3] = 0.75 + 0.25 * k
      } else if (r < 0.22) {
        l.size[i] = 1.5 + 0.6 * rand()
        l.target[i * 4 + 3] = 0.8 + 0.2 * lit
      } else if (r < 0.62) {
        // the dust between the hubs: half of it is gone (critic round 3: the net sat on a carpet of dust)
        l.size[i] = 0.9 + 0.4 * rand()
        l.target[i * 4 + 3] = 0.34 + 0.4 * lit * rand()
      } else {
        l.target[i * 4 + 3] = 0
      }
    }
    // the stem as the app draws its cord: slim, even, small nodes (not a fuzzy trunk)
    for (let i = t.brainCount; i < l.count; i++) {
      // (about 0.55 of the brain's light, as the app's cord: critic round 5, the trunk outshone the brain)
      l.size[i] = 0.8
      l.target[i * 4 + 3] = 0.42 + 0.24 * hash01(i * 3 + 11)
    }
  }

  /** The hub nearest to a point: the node a character of act A flies onto (a grid of the hubs: one
   *  look at the neighbouring cells instead of all hubs for each of thousands of characters). */
  private nearestHub(p: [number, number, number]): [number, number, number] {
    const tg = this.template.layout.target
    const cell = this.template.radius * 0.2
    const key = (x: number, y: number, z: number): number =>
      ((Math.floor(x / cell) + 512) * 1024 + (Math.floor(y / cell) + 512)) * 1024 +
      (Math.floor(z / cell) + 512)
    if (this.hubGrid === null) {
      const g = new Map<number, number[]>()
      for (const i of this.net.idx) {
        const k = key(tg[i * 4] ?? 0, tg[i * 4 + 1] ?? 0, tg[i * 4 + 2] ?? 0)
        const l = g.get(k)
        if (l === undefined) g.set(k, [i])
        else l.push(i)
      }
      this.hubGrid = g
    }
    let best = -1
    let bd = Infinity
    for (let dx = -1; dx <= 1; dx++)
      for (let dy = -1; dy <= 1; dy++)
        for (let dz = -1; dz <= 1; dz++)
          for (const i of this.hubGrid.get(key(p[0] + dx * cell, p[1] + dy * cell, p[2] + dz * cell)) ?? []) {
            const d =
              ((tg[i * 4] ?? 0) - p[0]) ** 2 +
              ((tg[i * 4 + 1] ?? 0) - p[1]) ** 2 +
              ((tg[i * 4 + 2] ?? 0) - p[2]) ** 2
            if (d < bd) {
              bd = d
              best = i
            }
          }
    // nothing within a cell: the caller keeps the character where it is
    return best < 0
      ? [Infinity, Infinity, Infinity]
      : [tg[best * 4] ?? 0, tg[best * 4 + 1] ?? 0, tg[best * 4 + 2] ?? 0]
  }
  private hubGrid: Map<number, number[]> | null = null

  /** For a point of the record's layout, the nearest visible node of the template brain (a grid of
   *  the template, built once in act E: one look at the neighbouring cells per particle). */
  private templateGrid(): (arr: Float32Array, i: number) => number | undefined {
    const tl = this.template.layout
    const tg = tl.target
    const cell = 0.12
    const key = (x: number, y: number, z: number): number =>
      ((Math.floor(x / cell) + 512) * 1024 + (Math.floor(y / cell) + 512)) * 1024 +
      (Math.floor(z / cell) + 512)
    const grid = new Map<number, number[]>()
    for (let t = 0; t < this.template.brainCount; t++) {
      if ((tg[t * 4 + 3] ?? 0) <= 0) continue
      const k = key(tg[t * 4] ?? 0, tg[t * 4 + 1] ?? 0, tg[t * 4 + 2] ?? 0)
      const l = grid.get(k)
      if (l === undefined) grid.set(k, [t])
      else l.push(t)
    }
    return (arr, i) => {
      const x = arr[i * 4] ?? 0
      const y = arr[i * 4 + 1] ?? 0
      const z = arr[i * 4 + 2] ?? 0
      let best = -1
      let bd = Infinity
      for (let dx = -1; dx <= 1; dx++)
        for (let dy = -1; dy <= 1; dy++)
          for (let dz = -1; dz <= 1; dz++)
            for (const t of grid.get(key(x + dx * cell, y + dy * cell, z + dz * cell)) ?? []) {
              const d =
                ((tg[t * 4] ?? 0) - x) ** 2 +
                ((tg[t * 4 + 1] ?? 0) - y) ** 2 +
                ((tg[t * 4 + 2] ?? 0) - z) ** 2
              if (d < bd) {
                bd = d
                best = t
              }
            }
      return best < 0 ? undefined : best
    }
  }

  /** A random hub's place (sparks leave from hubs, letters fly into them). */
  private hubAt(): [number, number, number] {
    const tg = this.template.layout.target
    const i = this.net.idx[Math.floor(this.rand() * this.net.idx.length)] ?? 0
    return [tg[i * 4] ?? 0, tg[i * 4 + 1] ?? 0, tg[i * 4 + 2] ?? 0]
  }

  /** The thinking net for the instances of an act: fibres (act B only), impulses, twinkles. */
  private thinking(inst: Instances, fibresFrom: number | null, chains: number, from: number): void {
    const tg = this.template.layout.target
    // own seeds: every act that carries the net carries the same fibres, the same chains for the same
    // start and the same twinkling hubs, so nothing pops when an act swaps the instances (critic round 4)
    const own = (salt: number): (() => number) => seeded((this.seed ^ salt) + Math.round(from * 1000))
    if (fibresFrom !== null) netFibres(inst, this.net, tg, fibresFrom, seeded(this.seed ^ 0xf1b))
    if (chains > 0) netImpulses(inst, this.net, tg, chains, from, own(0x1b5 + chains))
    if (!this.still) netTwinkles(inst, this.net, tg, seeded(this.seed ^ 0x7a1))
  }

  // ---------------------------------------------------------------- clock

  private nominalAt(engineTime: number): number {
    return this.n0 + warp(Math.max(0, engineTime - this.t0), this.short)
  }
  private nominal(): number {
    return this.nominalAt(this.host.engine.simTime)
  }

  /** Film mode: frames wait here while act E waits for the record (frame-exact recordings). */
  gate(): Promise<void> | null {
    if (this.act !== 'wait' || !HASH.has('film')) return null
    return new Promise((r) => {
      this.gateWait = r
    })
  }

  // ---------------------------------------------------------------- acts

  private begin(): void {
    const e = this.host.engine
    const flow = useStartFlow.getState()
    const a = this.assets
    if (a !== null) {
      this.layer = new FilmLayer(e.gl, a.image, a.meta, a.brain, SCRAMBLE.map(glyphIndex(a.meta)))
      // no paths planned yet (Off and the short forms plan none): the layer still draws the welcome
      // (critic round 5: Off never showed its 800 ms "Welcome, …")
      this.layer.setPlans([])
      a.image.src = '' // the decoded picture is on the GPU now
    }
    window.__cortexReady = true
    if (DEMO) this.demo()
    // skipped or signed in while the assets were still loading: the film goes on from where it is
    if (this.act !== 'loading') return
    this.t0 = e.simTime
    this.act = 'A'
    mark('startfilm', 'A')
    this.showMark()
    if (flow.kind === 'locked_reopen' || flow.kind === 'locked_in_place') {
      // the short form (21 §1): the template stands dimmed at once, the thoughts gather in 300 ms
      this.n0 = T.bEnd
      this.reveal(true)
      this.enterC(true)
    } else if (this.still || a === null) {
      // Off, reduced motion, `start.film` off (21 §7): the template fades in in 200 ms, the window at once
      this.n0 = T.cEnd
      e.fadeIn(0.2)
      this.reveal(true)
      this.act = 'idle'
      this.toWindow()
    } else {
      this.planA(a)
    }
  }

  private planA(a: Assets): void {
    const e = this.host.engine
    // the camera at the start of act A: what the planning measures sizes and directions with
    e.camera.set(this.cameraAt(e.simTime))
    e.camera.update(0, performance.now() / 1000, e.canvas.clientWidth, e.canvas.clientHeight)
    const m = e.camera.viewProj
    const st = this.home
    const pxPerUnit = e.canvas.clientHeight / (2 * st.distance * Math.tan(st.fovY / 2))
    const b = a.brain
    const sx = (p: [number, number, number]): number => {
      const q = project(m, p)
      return q[3] > 0 ? q[0] / q[3] : 0
    }
    const dx = (p: number): number => sx(pathPoint(b, p, (b.n[p] ?? 1) - 1)) - sx(pathPoint(b, p, 0))
    // the front's radius on screen: from the seed (the first path's first point) outward
    const scr = (p: [number, number, number]): [number, number] => {
      const q = project(m, p)
      return q[3] > 0
        ? [q[0] / q[3], q[1] / q[3] / Math.max(1e-6, e.canvas.clientWidth / e.canvas.clientHeight)]
        : [0, 0]
    }
    const s0 = scr(pathPoint(b, 0, 0))
    const rs = Array.from({ length: b.count }, (_, p) => {
      const q = scr(pathPoint(b, p, 0))
      return Math.hypot(q[0] - s0[0], q[1] - s0[1])
    })
    const rMax = Math.max(1e-6, ...rs)
    this.plans = planPaths(
      b,
      this.calm ? 90 : 180,
      a.lines,
      this.rand,
      pxPerUnit,
      dx,
      (p) => (rs[p] ?? 0) / rMax,
    )
    // every character flies onto the hub nearest to its place on the path in act B (the critic: glyphs
    // must visibly fly onto nodes, not fade where they stand)
    // (far from any hub — the brainstem — it becomes a node where it stands: no pile of light on the
    // lowest hubs)
    const reach = 0.16 * this.template.radius
    const inst = actAInstances(this.plans, glyphIndex(a.meta), this.rand, (path, arc) => {
      const p = pathPoint(b, path, Math.round(arc / Math.max(1e-6, b.spacing[path] ?? 1)))
      const h = this.nearestHub(p)
      return Math.hypot(h[0] - p[0], h[1] - p[1], h[2] - p[2]) > reach ? p : h
    })
    this.thinking(inst, T.fibres, this.calm ? 12 : 34, T.beat + 0.1)
    this.layer?.setPlans(this.plans)
    this.setInstances(inst)
  }

  /** For every template node the nearest point of a written line: act B lets the node come out of the
   *  code there and fly to its place (the cloud does not fade up in place, critic round 2). */
  private emergence(b: BrainPaths): Float32Array {
    const l = this.template.layout
    const tg = l.target
    const cell = this.template.radius * 0.14
    const key = (x: number, y: number, z: number): number =>
      ((Math.floor(x / cell) + 512) * 1024 + (Math.floor(y / cell) + 512)) * 1024 +
      (Math.floor(z / cell) + 512)
    // a coarse grid as well: a node far from every line (the interior) still comes out of the nearest
    // line instead of fading up in place (critic round 3: the interior filled in place at f87-90)
    const coarse = cell * 3
    const keyC = (x: number, y: number, z: number): number =>
      ((Math.floor(x / coarse) + 512) * 1024 + (Math.floor(y / coarse) + 512)) * 1024 +
      (Math.floor(z / coarse) + 512)
    const grid = new Map<number, number[]>()
    const gridC = new Map<number, number[]>()
    const pts: number[] = []
    const put = (g: Map<number, number[]>, k: number, at: number): void => {
      const c = g.get(k)
      if (c === undefined) g.set(k, [at])
      else c.push(at)
    }
    for (const pl of this.plans) {
      const n = b.n[pl.path] ?? 0
      for (let j = 0; j < n; j++) {
        const q = pathPoint(b, pl.path, j)
        const at = pts.length / 3
        pts.push(q[0], q[1], q[2])
        put(grid, key(q[0], q[1], q[2]), at)
        if (j % 3 === 0) put(gridC, keyC(q[0], q[1], q[2]), at)
      }
    }
    const out = new Float32Array(l.count * 3)
    for (let i = 0; i < l.count; i++) {
      const x = tg[i * 4] ?? 0
      const y = tg[i * 4 + 1] ?? 0
      const z = tg[i * 4 + 2] ?? 0
      let best = -1
      let bd = Infinity
      for (const [g, c0, kf] of [
        [grid, cell, key],
        [gridC, coarse, keyC],
      ] as const) {
        if (best >= 0) break
        for (let dx = -1; dx <= 1; dx++)
          for (let dy = -1; dy <= 1; dy++)
            for (let dz = -1; dz <= 1; dz++) {
              const c = g.get(kf(x + dx * c0, y + dy * c0, z + dz * c0))
              if (c === undefined) continue
              for (const j of c) {
                const d =
                  ((pts[j * 3] ?? 0) - x) ** 2 +
                  ((pts[j * 3 + 1] ?? 0) - y) ** 2 +
                  ((pts[j * 3 + 2] ?? 0) - z) ** 2
                if (d < bd) {
                  bd = d
                  best = j
                }
              }
            }
      }
      out[i * 3] = best < 0 ? x : (pts[best * 3] ?? x)
      out[i * 3 + 1] = best < 0 ? y : (pts[best * 3 + 1] ?? y)
      out[i * 3 + 2] = best < 0 ? z : (pts[best * 3 + 2] ?? z)
    }
    return out
  }

  /** The wordmark at the seed: the first lines leave from it (21 act A). 44 px in --text — the sign-in
   *  window's size — for 0.5 s, typed in and settling from a slight zoom, instead of 13 px in --text-3
   *  for 0.3 s: the critic could not read the small one (round 2), found the first frames standing still
   *  (round 3) and the 26 px mark timid (round 4). */
  private showMark(): void {
    if (this.still) return
    const el = document.createElement('div')
    el.setAttribute('aria-hidden', 'true')
    // the letters type themselves in over the first six frames (critic round 3: frames 0-11 stood still)
    el.innerHTML =
      '<b style="font-weight:700"><span>c</span><span>o</span><span>r</span></b><span>t</span><span>e</span><span>x</span>'
    Object.assign(el.style, {
      position: 'fixed',
      left: '0',
      top: '0',
      zIndex: 'calc(var(--z-boot) + 1)',
      font: '400 44px/48px var(--font-ui)',
      letterSpacing: '-0.02em',
      color: 'var(--text)',
      pointerEvents: 'none',
      opacity: '1',
      whiteSpace: 'nowrap',
    })
    document.body.appendChild(el)
    this.mark = el
  }

  private placeMark(n: number): void {
    const el = this.mark
    if (el === null) return
    const a = this.assets
    if (n > 0.75 || a === null) {
      el.remove()
      this.mark = null
      return
    }
    const e = this.host.engine
    const q = project(e.camera.viewProj, pathPoint(a.brain, this.plans[0]?.path ?? 0, 0))
    const box = e.canvas.getBoundingClientRect()
    const x = box.left + ((q[0] / q[3]) * 0.5 + 0.5) * box.width
    const y = box.top + (1 - ((q[1] / q[3]) * 0.5 + 0.5)) * box.height
    const typed = Math.min(6, 1 + Math.floor(n / 0.035))
    el.querySelectorAll('span').forEach((c, k) => {
      c.style.visibility = k < typed ? 'visible' : 'hidden'
    })
    // centred over the seed, the first lines leave from just below it; it settles from 112 % to 100 %
    // while it types, and lifts a little as it fades
    const z = 1.12 - 0.12 * smooth(n / 0.45)
    const lift = 10 * smooth((n - 0.4) / 0.35)
    el.style.transformOrigin = '50% 100%'
    el.style.transform = `translate(${String(x - el.offsetWidth / 2)}px, ${String(y - 52 - lift)}px) scale(${z.toFixed(4)})`
    el.style.opacity = String(1 - smooth((n - 0.45) / 0.25))
  }

  private setInstances(inst: Instances): void {
    this.layer?.setInstances(inst)
    this.instances = inst.count
  }

  /** Act B: the template's nodes appear where the characters collapse, from the outside in. */
  private reveal(instant: boolean): void {
    const e = this.host.engine
    const l = this.template.layout
    // the nodes come in over six frames (critic round 3: a dotted layer switched on in one frame at f74)
    e.revealStructure(0, instant ? 0.12 : 0.2)
    if (instant) return
    const n = l.count
    const from = new Float32Array(n * 4)
    from.set(l.target.subarray(0, n * 4))
    const delays = new Float32Array(n)
    const [cx, cy, cz] = this.template.center
    const R = this.template.radius
    const span = this.short ? 0.4 / 1.4 : 1
    // where each node comes out of the lines (computed here, not on the film's first frame)
    if (this.emerge === null && this.assets !== null) this.emerge = this.emergence(this.assets.brain)
    const em = this.emerge
    for (let i = 0; i < n; i++) {
      // the node comes out of the nearest written line and flies to its place (faint at first)
      if (em !== null) from.set([em[i * 3] ?? 0, em[i * 3 + 1] ?? 0, em[i * 3 + 2] ?? 0], i * 4)
      from[i * 4 + 3] = em === null ? 0 : 0.12
      const r = Math.min(
        1,
        Math.hypot(
          (l.target[i * 4] ?? 0) - cx,
          (l.target[i * 4 + 1] ?? 0) - cy,
          (l.target[i * 4 + 2] ?? 0) - cz,
        ) / R,
      )
      // the same front as the characters' collapse (filmLayer `collapse`): a node leaves its line when the
      // characters there have become particles and start to fly
      const front = T.release * (1 - r)
      delays[i] = span * Math.max(0, front + 0.06 * hash01(i * 13 + 5))
    }
    e.setLayout(l, { from, delays, duration: 1.2 * span, camera: false })
  }

  private enterC(short = false): void {
    const flow = useStartFlow.getState()
    // every act draws from its own seeded stream: how many numbers the page used before (the wordmark's
    // sampling races the page's layout) must not change the sparks (two recordings, one film)
    this.rand = seeded(this.seed ^ 0xc0c0)
    this.act = 'C'
    mark('startfilm', 'C')
    this.host.engine.structure = FULL * DIM
    const inst = new Instances(2400)
    // the brain thinks on while the window forms and stands: the same impulses and twinkles as in act B,
    // and act B's fibres fading out over eight frames (critic round 4: they popped off at f121)
    this.thinking(inst, short ? null : T.fibres, this.calm ? 12 : 34, T.beat + 0.1)
    // the sparks draw the window (Full only; Calm and a start without the window have none): fewer and
    // longer than before, one flow from the hubs to the window (critic round 2: not TV snow)
    if (!this.calm && flow.withWindow && this.net.idx.length > 0) {
      const N = short ? 360 : 520
      // a share builds the wordmark above the window, after the frame: each spark lands on a pixel of
      // the letters, so the sparks resolve into the real wordmark before it takes over
      const word = this.wordSamples ?? this.wordTargets(640)
      if (short) word.length = Math.min(word.length, 360)
      this.wordBox()
      // the wordmark's sparks gather from a small cloud round each letter pixel, a little more from below
      // (the brain): points of light condensing, not rays across the screen (critic round 3: from
      // straight above a sheaf of hay; round 4: from all round a bow-tie spray)
      word.forEach(([x, y]) => {
        const ang = 2 * Math.PI * this.rand()
        const rad = 16 + 40 * this.rand()
        const ox = Math.cos(ang) * rad
        const oy = Math.sin(ang) * rad * 0.7 + 18
        const arrive = short ? T.bEnd + 0.25 : T.wordmark - 0.05 + 0.25 * this.rand()
        const depart = short ? T.bEnd + 0.05 : arrive - 0.32 - 0.12 * this.rand()
        inst.push([KIND.spark, ox, oy, 0], [depart, arrive, 10, this.rand()], [0, x, y])
      })
      // the frame draws like a pen in one stroke, clockwise from the top left corner: the pen's head and
      // the line behind it, and sparks from the brain just outside the frame that pour into the head
      // where it passes (critic round 4: the edges stood dotted while sparks raced along the others)
      const penFrom = short ? T.bEnd + 0.15 : T.sparksLand
      const penDur = short ? 0.15 : 0.4
      for (let edge = 0; edge <= 4; edge++) inst.push([KIND.pen, edge, 0, 0], [penFrom, penDur, 0, 0])
      const pr = this.panel
      for (let k = 0; k < N; k++) {
        const u = (k + this.rand()) / N
        // from just outside the edge, a little behind the pen: they stream along with the stroke into
        // its head (screen offsets in CSS px; y down)
        const d = u * 2 * (pr.w + pr.h)
        const [ox, oy, tx, ty] =
          d < pr.w
            ? [0, -1, 1, 0]
            : d < pr.w + pr.h
              ? [1, 0, 0, 1]
              : d < 2 * pr.w + pr.h
                ? [0, 1, -1, 0]
                : [-1, 0, 0, -1]
        // close to the frame and well behind the head: they run along the stroke into the head, not
        // across it (critic round 5: a comb of diagonal bristles along each edge)
        const out = 2 + 7 * this.rand()
        const back = 28 + 40 * this.rand()
        const arrive = penFrom + penDur * u + 0.01 * this.rand()
        const depart = short ? T.bEnd + 0.05 * this.rand() : arrive - 0.15 - 0.05 * this.rand()
        inst.push(
          [KIND.spark, ox * out - tx * back, oy * out - ty * back, 0],
          [depart, arrive, u, this.rand()],
          [0, 0, 0, 1],
        )
      }
      this.frameSparks = N
    }
    this.setInstances(inst)
    // the sign-in window stands at once in Calm (it fades in itself, 300 ms) and without sparks
    if (this.calm || !flow.withWindow || this.layer === null) this.toWindow()
  }

  /** The wordmark's box above the window now (page px; the window may have moved since the sampling). */
  private wordBox(): Rect | null {
    const el = document.querySelector<HTMLElement>('[data-cx-wordmark]')
    if (el === null) return null
    const r = el.getBoundingClientRect()
    const w = Math.ceil(r.width)
    const h = Math.ceil(r.height)
    if (w < 4 || h < 4) return null
    this.word = { x: r.left, y: r.top, w, h }
    return this.word
  }

  /** For a point the sparks fly to (page px), a hub on the same ray from the window's centre: every
   *  spark then flies along its own ray, and the sparks flow onto the window without crossing (critic
   *  round 2: streaks in every direction read as TV snow). */
  private rays(
    origin: [number, number] | null = null,
  ): (x: number, y: number, beyond?: boolean, hop?: number) => [number, number, number] {
    const e = this.host.engine
    const tg = this.template.layout.target
    const box = e.canvas.getBoundingClientRect()
    const cx = origin?.[0] ?? this.panel.x + this.panel.w / 2
    const cy = origin?.[1] ?? this.panel.y + this.panel.h / 2
    const m = e.camera.viewProj
    const hubs = this.net.idx.map((i) => {
      const P: [number, number, number] = [tg[i * 4] ?? 0, tg[i * 4 + 1] ?? 0, tg[i * 4 + 2] ?? 0]
      const q = project(m, P)
      const x = box.left + ((q[0] / q[3]) * 0.5 + 0.5) * box.width
      const y = box.top + (1 - ((q[1] / q[3]) * 0.5 + 0.5)) * box.height
      return { P, a: Math.atan2(y - cy, x - cx), r: Math.hypot(x - cx, y - cy) }
    })
    // the hubs in 90 bins of their angle: a spark looks only at the bins of its own ray (one frame)
    const BINS = 90
    const binOf = (ang: number): number => Math.floor(((ang + Math.PI) / (2 * Math.PI)) * BINS) % BINS
    const bins: (typeof hubs)[] = Array.from({ length: BINS }, () => [])
    for (const h of hubs) bins[binOf(h.a)]?.push(h)
    const gap = (p: number, q: number): number => Math.abs(Math.atan2(Math.sin(p - q), Math.cos(p - q)))
    // beyond: only hubs farther out than the point (act D: the window bursts outward into the brain)
    return (x, y, beyond = false, hop = Infinity) => {
      const a = Math.atan2(y - cy, x - cx)
      const r = Math.hypot(x - cx, y - cy)
      const b0 = binOf(a)
      let near: typeof hubs = []
      for (let k = -3; k <= 3; k++)
        for (const h of bins[(b0 + k + BINS) % BINS] ?? []) if (gap(h.a, a) < 0.14) near.push(h)
      if (beyond) {
        const out = near.filter((h) => h.r > r + 12)
        if (out.length > 0) near = out
        else {
          // nothing farther out on this ray (the window's lower edge): the farther-out hubs closest in angle
          for (let k = 4; k <= BINS / 2 && near.length < 6; k++)
            for (const j of [b0 + k, b0 - k])
              for (const h of bins[(j + BINS) % BINS] ?? []) if (h.r > r + 12) near.push(h)
          near = near.filter((h) => h.r > r + 12)
        }
        // a short hop: a hub just outside the frame (the sparks pour into the pen from close by)
        const close = near.filter((h) => h.r < r + hop)
        if (close.length > 0) near = close
      }
      if (near.length === 0) return hubs[Math.floor(this.rand() * hubs.length)]?.P ?? this.hubAt()
      // one of the three hubs nearest in angle: neighbouring targets keep neighbouring sources, so the
      // sparks never cross where hubs are few (critic round 3: a criss-crossed bundle bottom left)
      near.sort((p, q) => gap(p.a, a) - gap(q.a, a))
      return near[Math.floor(this.rand() * Math.min(3, near.length))]?.P ?? this.hubAt()
    }
  }

  /** Points on the letters of the real wordmark above the window (LoginPanel, `data-cx-wordmark`),
   *  as fractions of its box: drawn once with its own font into a small canvas and sampled. */
  private wordTargets(n: number): [number, number][] {
    const el = document.querySelector<HTMLElement>('[data-cx-wordmark]')
    if (el === null) return []
    const r = this.wordBox()
    if (r === null) return []
    const { w, h } = r
    const cv = document.createElement('canvas')
    cv.width = w
    cv.height = h
    const ctx = cv.getContext('2d', { willReadFrequently: true })
    if (ctx === null) return []
    const cs = getComputedStyle(el)
    const size = parseFloat(cs.fontSize) || 44
    const ls = parseFloat(cs.letterSpacing) || 0
    const lh = parseFloat(cs.lineHeight) || size
    ctx.fillStyle = cs.color
    let x = 0
    for (const [part, weight] of [
      ['cor', 700],
      ['tex', 400],
    ] as const) {
      ctx.font = `${String(weight)} ${String(size)}px ${cs.fontFamily}`
      const m = ctx.measureText('cortex')
      const base = (lh - (m.fontBoundingBoxAscent + m.fontBoundingBoxDescent)) / 2 + m.fontBoundingBoxAscent
      for (const ch of part) {
        ctx.fillText(ch, x, base)
        x += ctx.measureText(ch).width + ls
      }
    }
    const px = ctx.getImageData(0, 0, w, h).data
    const on: number[] = []
    for (let i = 0; i < w * h; i++) if ((px[i * 4 + 3] ?? 0) > 150) on.push(i)
    cv.width = 0
    const out: [number, number][] = []
    const rnd = seeded(this.seed ^ 0x3017)
    for (let k = 0; k < n && on.length > 0; k++) {
      const i = on[Math.floor(rnd() * on.length)] ?? 0
      out.push([((i % w) + 0.5) / w, (Math.floor(i / w) + 0.5) / h])
    }
    return out
  }

  private toWindow(): void {
    const flow = useStartFlow.getState()
    if (flow.stage === 'film') flow.setStage('signin')
    if (this.act === 'C' || this.act === 'A' || this.act === 'B') this.act = 'idle'
    else if (this.act === 'loading') this.act = 'idle'
  }

  /** A click or key in acts A–C (flow.skip): the window stands within 180 ms; the brain is the template,
   *  dimmed, at once. */
  private skipToWindow(): void {
    if (this.act !== 'A' && this.act !== 'B' && this.act !== 'C' && this.act !== 'loading') return
    const e = this.host.engine
    this.t0 = e.simTime
    this.n0 = T.cEnd
    this.short = false
    e.setLayout(this.template.layout, { instant: true, camera: false })
    e.revealStructure(0, 0.12)
    e.structure = FULL * DIM
    e.beat = 1
    const inst = new Instances(64)
    if (this.assets !== null) this.thinking(inst, null, this.calm ? 0 : 10, this.nominal())
    this.setInstances(inst)
    this.act = 'idle'
    this.mark?.remove()
    this.mark = null
    mark('startfilm', 'skip')
  }

  private onInput = (ev: Event): void => {
    if (ev instanceof KeyboardEvent && (ev.metaKey || ev.ctrlKey || ev.key === 'Tab')) return
    const stage = useStartFlow.getState().stage
    if (stage === 'film' && (this.act === 'A' || this.act === 'B' || this.act === 'C')) {
      useStartFlow.getState().skip()
    } else if (this.act === 'D' || this.act === 'wait' || this.act === 'E') {
      this.finishFast()
    }
  }

  /** Act D: the window decays into sparks, the brain brightens, the welcome writes itself. */
  private enterD(): void {
    if (this.act === 'D' || this.act === 'E' || this.act === 'done') return
    const e = this.host.engine
    this.rand = seeded(this.seed ^ 0xd0d0)
    if (this.act === 'loading') {
      // signed in before the film could even start: straight on
      this.t0 = e.simTime
    }
    this.nD = this.nominal()
    this.act = 'D'
    mark('startfilm', 'D')
    e.structure = FULL
    const name = useStartFlow.getState().displayName ?? ''
    this.welcomeText = `Welcome, ${name}`
    const cb = e.canvas.getBoundingClientRect()
    this.welcomeBox = { x: cb.left, y: cb.top, w: e.canvas.clientWidth, h: e.canvas.clientHeight }
    const a = this.assets
    const inst = new Instances(1600)
    if (a !== null) {
      const g = glyphIndex(a.meta)
      const text = Array.from(this.welcomeText)
      const len = text.length
      const per = (T.dWritten - T.dWrite) / Math.max(1, len)
      text.forEach((ch, k) => {
        const gi = g(ch)
        if (ch === ' ' || gi < 0) return
        const tStart = this.still ? 0 : T.dWrite + k * per
        // three or four code characters before it locks: the whole name stands by T.dHold
        const tLock = this.still ? 0 : tStart + (3 + Math.floor(this.rand() * 2)) * 0.045
        // each letter flies into a hub of the brain when the welcome dissolves (left to right)
        const P = this.hubAt()
        const tDiss = this.still ? 0.8 : T.dDissolve + 0.12 * (k / len)
        inst.push([KIND.welcome, k, 0, gi], [tStart, tLock, this.rand(), 0], [P[0], P[1], P[2], tDiss])
        // a little dust follows it (Full only)
        if (!this.still && !this.calm)
          for (let q = 0; q < 6; q++) {
            const Q = this.hubAt()
            inst.push(
              [KIND.dust, k, this.rand() - 0.5, (this.rand() - 0.3) * 1.2],
              [tDiss + 0.03 + 0.08 * this.rand(), this.rand()],
              [Q[0], Q[1], Q[2]],
            )
          }
      })
      if (!this.still) {
        const cur = g('▌')
        if (cur >= 0) inst.push([KIND.cursor, len, 0, cur], [T.dWrite, 0, 0, 0])
      }
      if (!this.still && !this.calm) {
        // the window decays into sparks that fly back into the brain
        if (useStartFlow.getState().withWindow) {
          const ray = this.rays()
          const pr = this.panel
          for (let k = 0; k < 450; k++) {
            const u = this.rand()
            const [fx, fy] = frameAt(pr, u)
            const P = ray(fx, fy, true)
            const d = this.nD + 0.1 * this.rand()
            inst.push([KIND.spark, P[0], P[1], P[2]], [d, d + 0.28 + 0.1 * this.rand(), u, this.rand()], [1])
          }
        }
        // side streams: six thin lines of real code left and right
        const W = e.canvas.clientWidth
        const H = e.canvas.clientHeight
        for (let j = 0; j < 12; j++) {
          const left = j < 6
          const row = j % 6
          const pick = (): string => a.lines[Math.floor(this.rand() * a.lines.length)] ?? ''
          const line = `${pick()}    ${pick()}`
          const y = H * 0.5 + (row - 2.5) * 26 + (this.rand() - 0.5) * 8
          const speed = (left ? -1 : 1) * (50 + 70 * this.rand())
          const x0 = left ? W * 0.36 - line.length * 6 : W * 0.64
          Array.from(line).forEach((ch, k) => {
            const gi = g(ch)
            if (ch !== ' ' && gi >= 0) inst.push([KIND.stream, k, y, gi], [x0, speed, j, this.rand()])
          })
        }
      }
      if (!this.still) this.thinking(inst, null, this.calm ? 0 : 10, this.nD)
    }
    this.setInstances(inst)
    if (this.still) e.revealStructure(0, 0.01)
  }

  /** The record's layout for the last open view has arrived (CanvasView): act E plays when it is due. */
  takeLayout(layout: Layout, stage: () => void): void {
    this.held = { layout, stage }
    if (this.released || this.act === 'wait') this.enterE()
  }

  /** Whether the canvas should hand the next layout to the film instead of booting. */
  wantsLayout(): boolean {
    return this.act !== 'done' && this.held === null
  }

  private enterE(): void {
    const h = this.held
    if (h === null) {
      if (this.act !== 'wait') {
        // the welcome's letters fly on; "Living files are loading." only if the record keeps us waiting
        // (critic round 3: the letters vanished in one frame when the record came a frame late)
        this.act = 'wait'
        this.loadingAt = this.nominal() + 0.3
      }
      return
    }
    if (this.act === 'E' || this.act === 'done') return
    const e = this.host.engine
    this.act = 'E'
    this.eT0 = e.simTime
    mark('startfilm', 'E')
    this.gateWait?.()
    this.gateWait = null
    // where every template node stands right now, read back once from the GPU: the morph starts from
    // there, rest motion and breathing included (critic round 3: starting from the template's targets
    // moved every particle by its rest offset in the first frame of act E, a jolt)
    const bc = [e.breathCenter[0], e.breathCenter[1], e.breathCenter[2]]
    const bs = e.breathNow
    const state = e.state()
    h.stage()
    // the app's structure light (its view's layers): the film eases the template's light into it over
    // act E; the film's own settings (glow, exposure peak, depth of field, still camera) stay until the end
    const film = { glow: e.glow, peak: e.peakTarget, dof: e.dof, turning: e.camera.turning }
    this.host.restoreView()
    this.appStructure = e.structure
    e.glow = film.glow
    e.peakTarget = film.peak
    e.dof = film.dof
    e.camera.turning = film.turning
    e.structure = FULL
    const real = h.layout
    // the sim breathes every anchor about the new layout's centre: the template's anchors are carried
    // into that breathing, so each particle keeps its anchor and its small offset from it (critic round
    // 3: starting every particle on its anchor moved each by its rest offset in the first frames, a jolt)
    const nc = e.breathCenter
    const tl = this.template.layout
    /** template node j's anchor now (breathing as the film drew it), carried into the new breathing */
    const anchor = (j: number, out: Float32Array, o: number, breathes = true): void => {
      for (let k = 0; k < 3; k++) {
        const shown = (bc[k] ?? 0) + ((tl.target[j * 4 + k] ?? 0) - (bc[k] ?? 0)) * bs
        out[o + k] = breathes ? (nc[k] ?? 0) + (shown - (nc[k] ?? 0)) / bs : shown
      }
    }
    // the template's structure nodes are the real layout's structure nodes (same atlas, same order):
    // they stay where they are; the record's own particles start from the template
    const n = real.count
    const nData = real.dataCount ?? 0
    const from = new Float32Array(n * 4)
    const fromSize = new Float32Array(n)
    const fromVel = new Float32Array(n * 4)
    const delays = new Float32Array(n)
    // where every particle is at the start: template nodes where they are now, the rest on their anchor
    const fromPos = new Float32Array(n * 4)
    const moved = new Uint8Array(n)
    /** particle i goes on from where template node j is now, with its motion */
    const keep = (i: number, j: number): void => {
      if (state === null || j * 4 + 3 >= state.pos.length) return
      fromPos.set(state.pos.subarray(j * 4, j * 4 + 4), i * 4)
      fromVel.set(state.vel.subarray(j * 4, j * 4 + 4), i * 4)
      moved[i] = 1
    }
    const anatomy = useViz.getState().form === 'anatomy'
    const stride = this.template.stride
    const brain = this.template.brainCount
    const stem = tl.count - brain
    const yOf = (arr: Float32Array, i: number): number => arr[i * 4 + 1] ?? 0
    const placed = new Uint8Array(n)
    if (anatomy && stem > 0) {
      // the cord grows down from the template's stem (critic round 2: a solid white bar): the template's
      // stem nodes move onto the top of the cord, the entries below them light up from the top down
      const cord: number[] = []
      const roots = new Map<number, number[]>()
      for (let i = 0; i < nData; i++) {
        const g = real.group?.[i] ?? 0
        if (g === 1000) cord.push(i)
        else if (g > 1000 && g < 2000) {
          const l = roots.get(g)
          if (l === undefined) roots.set(g, [i])
          else l.push(i)
        }
      }
      cord.sort((x, y) => yOf(real.target, y) - yOf(real.target, x))
      const stemNodes = Array.from({ length: stem }, (_, k) => brain + k).sort(
        (x, y) => yOf(tl.target, y) - yOf(tl.target, x),
      )
      const top = cord.length > 0 ? yOf(real.target, cord[0] ?? 0) : 0
      const low = cord.length > 0 ? yOf(real.target, cord[cord.length - 1] ?? 0) : 0
      const cordDelay = (y: number): number =>
        0.05 + 0.6 * Math.min(1, Math.max(0, (top - y) / Math.max(1e-3, top - low)))
      // each cord entry starts on the template's trunk node at its own height (the template's trunk is the
      // same cord, critic round 4: one anatomy): the trunk thickens where it stands, it is not rebuilt
      const stemY = stemNodes.map((j) => yOf(tl.target, j))
      const stemAt = (y: number): number | undefined => {
        if (stemY.length === 0 || y < (stemY[stemY.length - 1] ?? 0) - 0.02) return undefined
        let lo = 0
        let hi = stemY.length - 1
        while (lo < hi) {
          const mid = (lo + hi) >> 1
          if ((stemY[mid] ?? 0) > y) lo = mid + 1
          else hi = mid
        }
        // a neighbour a few ranks away: the entries of one height spread over the trunk's width
        const k = Math.min(stemY.length - 1, Math.max(0, lo + Math.floor((hash01(lo * 7 + 1) - 0.5) * 6)))
        return stemNodes[k]
      }
      cord.forEach((i) => {
        placed[i] = 1
        const j = stemAt(yOf(real.target, i))
        if (j !== undefined) {
          // on the stem now (the cord sways, it does not breathe: no unbreathing)
          anchor(j, from, i * 4, false)
          keep(i, j)
          from[i * 4 + 3] = tl.target[j * 4 + 3] ?? 0
          fromSize[i] = tl.size[j] ?? 1
          delays[i] = 0
          return
        }
        from.set(real.target.subarray(i * 4, i * 4 + 3), i * 4)
        from[i * 4 + 1] = yOf(real.target, i) + 0.12
        from[i * 4 + 3] = 0
        fromSize[i] = real.size[i] ?? 1
        delays[i] = cordDelay(yOf(real.target, i)) + 0.05 * hash01(i * 7 + 3)
      })
      // the roots grow out of the cord (critic round 3: they faded in as a whole tree): each branch from
      // where it leaves the cord to its tips, its particles sliding out from a little nearer the root and
      // lighting up as the front passes; a branch starts when the cord's front has reached it
      for (const list of roots.values()) {
        let ri = list[0] ?? 0
        let rd = Infinity
        for (const i of list) {
          // the root: the particle nearest to the cord's axis line (x of the cord, same height)
          const d = Math.abs((real.target[i * 4] ?? 0) - 0.42)
          if (d < rd) {
            rd = d
            ri = i
          }
        }
        const R = [real.target[ri * 4] ?? 0, real.target[ri * 4 + 1] ?? 0, real.target[ri * 4 + 2] ?? 0]
        const dist = list.map((i) =>
          Math.hypot(
            (real.target[i * 4] ?? 0) - (R[0] ?? 0),
            (real.target[i * 4 + 1] ?? 0) - (R[1] ?? 0),
            (real.target[i * 4 + 2] ?? 0) - (R[2] ?? 0),
          ),
        )
        const dmax = Math.max(1e-3, ...dist)
        const d0 = cordDelay(R[1] ?? 0)
        list.forEach((i, k) => {
          placed[i] = 1
          const f = (dist[k] ?? 0) / dmax
          for (let c = 0; c < 3; c++) {
            const T0 = real.target[i * 4 + c] ?? 0
            from[i * 4 + c] = T0 + ((R[c] ?? 0) - T0) * 0.25
          }
          from[i * 4 + 3] = 0
          fromSize[i] = real.size[i] ?? 1
          delays[i] = d0 + 0.08 + 0.55 * Math.sqrt(f) + 0.03 * hash01(i * 11 + 1)
        })
      }
    }
    const stagger = staggerDelays(real, n, this.template.center, false)
    const nearest = this.templateGrid()
    for (let i = 0; i < n; i++) {
      if (placed[i] === 1) continue
      if (i >= nData) {
        // structure: the template's own nodes stay where they are and keep their light while the record's
        // particles spread (they shrink into the app's nodes after them: no dip in light, critic round 3);
        // the nodes between them light up where they are
        const j = i - nData
        if (j % stride === 0 && j / stride < brain) {
          const t = j / stride
          anchor(t, from, i * 4)
          keep(i, t)
          from[i * 4 + 3] = tl.target[t * 4 + 3] ?? 0
          fromSize[i] = tl.size[t] ?? 1
          // the hubs keep their size and light into the app's view and settle last (critic round 4: the
          // sparkling net became a grey cloud within 0.4 s)
          delays[i] = 0.25 + hash01(i * 5 + 2)
        } else {
          from.set(real.target.subarray(i * 4, i * 4 + 3), i * 4)
          from[i * 4 + 3] = 0
          fromSize[i] = real.size[i] ?? 1
          delays[i] = 0.15 + 0.35 * hash01(i * 3 + 1)
        }
        continue
      }
      // the record's own particles leave from the template node nearest their place, a little nearer the
      // centre, invisible at first: they light up as they spread out onto the same brain (critic round 4:
      // from random nodes the silhouette was rebuilt in act E)
      const j = nearest(real.target, i) ?? Math.floor(hash01(i * 31 + 7) * brain)
      anchor(j, from, i * 4)
      for (let k = 0; k < 3; k++) {
        const c = this.template.center[k] ?? 0
        from[i * 4 + k] = c + ((from[i * 4 + k] ?? 0) - c) * 0.9
      }
      from[i * 4 + 3] = 0
      // at its own size: a record particle that took a hub's size flared up as a coloured blob (a
      // saturation spike, critic round 4)
      fromSize[i] = real.size[i] ?? 1
      delays[i] = (stagger[i] ?? 0) * 0.5
    }
    for (let i = 0; i < n; i++)
      if (moved[i] === 0) {
        fromPos.set(from.subarray(i * 4, i * 4 + 4), i * 4)
      } else fromPos[i * 4 + 3] = from[i * 4 + 3] ?? 0
    // every particle starts in the template's neutral colour and takes on its region's colour with the
    // engine's colour mix (critic round 2: the colour switched on in one frame at f235)
    const fromColor = new Uint8Array(n).fill(tl.color[0] ?? 12)
    // the camera glides from the film's view into the app's start view on an eased curve that starts
    // at rest (the camera's own spring set off at full pull: a jump in the first frame of act E)
    const camFrom = e.camera.state
    const boxFrom = e.canvas.getBoundingClientRect()
    // a portrait window frames the brain and the top of its roots across the width instead of the whole
    // figure down to the feet (critic round 3: in 9:16 the brain was 40 % of the width)
    const portrait = window.innerWidth < window.innerHeight
    const camTo: CameraState =
      portrait && anatomy
        ? {
            ...real.home,
            target: [nc[0], nc[1] - 0.45, nc[2]],
            distance: Camera.frameDistance(
              this.template.radius,
              real.home.fovY,
              Math.max(0.3, (window.innerWidth - 48) / Math.max(1, window.innerHeight)),
              1,
            ),
            panX: 0,
            panY: 0,
          }
        : real.home
    let camT0 = -1
    const camDur = e.motion === 'full' ? T.eMorph : 0
    this.camTo = camTo
    e.cameraDriver =
      camDur > 0
        ? (time) => {
            if (camT0 < 0) {
              camT0 = time
              // the app's panels have just taken their room and the canvas moved: the picture stays where
              // it is on the page and glides from there
              const b = e.canvas.getBoundingClientRect()
              camFrom.panX += boxFrom.left + boxFrom.width / 2 - (b.left + b.width / 2)
              camFrom.panY += boxFrom.top + boxFrom.height / 2 - (b.top + b.height / 2)
            }
            // it holds the app's view until the film ends (the camera's own spring must not take over
            // while the brain still settles)
            const u = smooth((time - camT0) / camDur)
            return blendCamera(camFrom, camTo, u)
          }
        : null
    e.beat = 1
    const dur = e.motion === 'off' ? 0.24 : e.motion === 'calm' ? 0.9 : T.eMorph
    useViz.getState().setMorphing(true)
    // Off: no dip to black between the template and the app (critic round 5): the template's nodes
    // stand where the app's structure nodes are (same atlas) and hand their light over in place, the rest
    // of the app's points light up where they stand — one 240 ms crossfade at an even brightness
    const offFrom = new Float32Array(e.motion === 'off' ? n * 4 : 0)
    const offSize = new Float32Array(e.motion === 'off' ? n : 0)
    if (e.motion === 'off')
      for (let i = 0; i < n; i++) {
        offFrom.set(real.target.subarray(i * 4, i * 4 + 3), i * 4)
        offSize[i] = real.size[i] ?? 1
        const j = i - nData
        if (j >= 0 && j % stride === 0 && j / stride < brain) {
          offFrom[i * 4 + 3] = tl.target[(j / stride) * 4 + 3] ?? 0
          offSize[i] = tl.size[j / stride] ?? 1
        }
      }
    e.setLayout(
      real,
      e.motion === 'off'
        ? { from: offFrom, fromSize: offSize, delays: new Float32Array(n), duration: 0.24, offSwap: true }
        : // Full eases in softer (velocity peaks after about five frames, critic round 3: a jolt at f235)
          {
            from,
            fromPos,
            fromSize,
            fromVel,
            fromColor,
            delays,
            // Full: the morph's mode lasts past the film's end, so the hubs' sizes ease out on their own
            // curve (at the morph's end every size snaps to its goal: a step at 1.1 s, critic round 4)
            duration: e.motion === 'full' ? T.eSettle + 0.5 : dur,
            omega: e.motion === 'full' ? 5.5 : 0,
          },
    )
    // the welcome's last letters are still flying into the brain (Full): the film draws them until they
    // have landed, then lets go of everything it holds
    if (this.still || this.calm || this.layer === null) {
      e.sceneLayer = null
      e.overlayLayer = null
      this.releaseFilm()
    }
    // the panels draw in and their texts scramble as in the boot from 620 ms (09 §9.1); they are
    // committed first, so the scramble finds their texts
    this.openApp()
    director.after(e.motion === 'full' ? Math.max(dur, T.eSettle) : dur, () => {
      useViz.getState().setMorphing(false)
      useViz.getState().setBootPhase('done')
      this.end('completed')
    })
  }

  private opened = false
  /** the canvas's box when the welcome was written (page px): the letters stay where they are on the page */
  private welcomeBox: Rect | null = null
  /** nominal time "Living files are loading." shows while act E waits for the record (-1: shown / none) */
  private loadingAt = -1
  /** act E: the app's structure light, set when the record's particles have spread */
  private appStructure: number | null = null
  /** act E's camera goal: the app's start view (the glide is finished towards it if the film ends first) */
  private camTo: CameraState | null = null
  /** engine time act E started */
  private eT0 = 0
  /** act B's nodes have started to come out of the lines */
  private revealed = false
  /** The app's panels mount (stage `app`) and draw in like the boot from 620 ms. */
  private openApp(): void {
    if (this.opened) return
    this.opened = true
    // the panels wipe in one after the other once the brain is under way (base.css, data-boot-film)
    document.documentElement.dataset['bootFilm'] = ''
    flushSync(() => {
      useStartFlow.getState().setStage('app')
      useViz.getState().setBootPhase('burst')
    })
    bootScramble(this.host.engine.motion)
  }

  /** Skip in D/E (21 §2): the app is usable within 180 ms. */
  private finishFast(): void {
    if (this.act === 'done') return
    if (this.act === 'D' || this.act === 'wait') {
      if (this.held !== null) {
        this.enterE()
        return
      }
      // the record is not there yet: the app opens now, the layout boots when it arrives
      this.releaseFilm()
      const e = this.host.engine
      e.cameraDriver = null
      e.sceneLayer = null
      e.overlayLayer = null
      this.openApp()
      this.act = 'wait'
      this.released = true
      return
    }
    if (this.act === 'E') {
      useViz.getState().setBootPhase('done')
      this.end('aborted')
    }
  }

  private loading(): void {
    // "Living files are loading." above the brain until the record is there (21 §2 act E)
    const a = this.assets
    if (a === null) return
    const g = glyphIndex(a.meta)
    const text = 'Living files are loading.'
    const inst = new Instances(64)
    Array.from(text).forEach((ch, k) => {
      const gi = g(ch)
      if (ch !== ' ' && gi >= 0) inst.push([KIND.loading, k, 0, gi], [text.length])
    })
    this.thinking(inst, null, this.calm ? 0 : 10, this.nominal())
    this.setInstances(inst)
    this.loadingOn = this.host.engine.simTime
  }

  /** Glyph atlas, path textures, plans, code lines and the template's arrays go (spec 20). */
  private releaseFilm(): void {
    this.layer?.dispose()
    this.layer = null
    this.assets = null
    this.plans = []
    this.emerge = null
    this.wordSamples = null
    this.net = { idx: [], edges: [], nbr: [] }
    this.hubGrid = null
    window.removeEventListener('pointerdown', this.onInput, true)
    window.removeEventListener('keydown', this.onInput, true)
  }

  private end(r: 'completed' | 'aborted'): void {
    if (this.act === 'done') return
    this.act = 'done'
    mark('startfilm', 'end')
    delete document.documentElement.dataset['bootFilm']
    const e = this.host.engine
    e.frameListeners.delete(this.tick)
    e.glow = this.viewGlow
    e.exposure = 1
    e.structureEase = 0.45
    e.twinkleScale = 1
    this.mark?.remove()
    this.mark = null
    e.peakTarget = this.viewPeak
    e.dof = this.viewDof
    if (r === 'completed' && e.motion === 'full') this.afterglow()
    e.cameraDriver = null
    if (this.camTo !== null) e.camera.goTo(this.camTo)
    e.sceneLayer = null
    e.overlayLayer = null
    this.unsub?.()
    this.releaseFilm()
    this.host.restoreView()
    this.host.ended()
    this.finish(r)
    if (DEMO && window.__cortexDemo !== undefined)
      director.after(0.2, () => {
        if (window.__cortexDemo !== undefined) window.__cortexDemo.done = true
      })
  }

  /** The brain stays alive after the film (critic round 5: "the app starts" read as "the brain dies"):
   *  the points twinkle and flash at 1.8× for 2 s, easing back over a second, and the auto exposure
   *  drifts to its goal over seconds instead of pulling the brain down at once. Holds nothing of the film. */
  private afterglow(): void {
    const e = this.host.engine
    const t0 = e.simTime
    const tau = e.exposureTau
    e.exposureTau = 3.5
    e.twinkleScale = 1.8
    const glow = (): void => {
      const t = e.simTime - t0
      e.twinkleScale = 1 + 0.8 * (1 - smooth((t - 2) / 1))
      if (t < 6) return
      e.twinkleScale = 1
      e.exposureTau = tau
      e.frameListeners.delete(glow)
    }
    e.frameListeners.add(glow)
  }

  /** Bytes the film holds now (0 after act E): GPU textures and buffers, CPU copies. */
  memory(): { gpu: Record<string, number>; cpu: Record<string, number> } {
    const a = this.assets
    return {
      gpu: this.layer?.bytes() ?? {},
      cpu:
        a === null
          ? {}
          : {
              'film path points (page frame)': a.brain.pts.byteLength,
              'film code lines': a.lines.reduce((s, l) => s + l.length * 2, 0),
            },
    }
  }

  get active(): boolean {
    return this.act !== 'done' && !this.released
  }

  // ---------------------------------------------------------------- per frame

  private tick = (): void => {
    const e = this.host.engine
    const n = this.nominal()
    // the nodes start to come out of the lines with the characters' collapse, a little before act B
    // (no dim valley between the code and the first heartbeat, critic round 2)
    if (this.act === 'A' && n >= T.collapse && !this.revealed) {
      this.revealed = true
      this.reveal(false)
    }
    if (this.act === 'A' && n >= T.aEnd) {
      this.act = 'B'
      mark('startfilm', 'B')
    }
    if (this.act === 'B' && n >= T.bEnd) this.enterC()
    if (this.act === 'C' && n >= T.handover) this.toWindow()
    if (this.act === 'D' && n >= this.nD + (this.still ? 0.8 : T.dEnd)) this.enterE()
    if (this.act === 'wait' && this.loadingAt >= 0 && n >= this.loadingAt) {
      this.loadingAt = -1
      this.loading()
    }
    if (this.act === 'E') {
      const te = e.simTime - this.eT0
      // the template's light gives way to the app's slowly, over 1.3 s from when the record's particles
      // start to spread (critic round 4: a step at 0.45 s took 87 % of the bright pixels in 0.4 s)
      // (one goal, one long S-curve of the engine's: a goal moved every frame restarts its curve each
      // frame, lags, and dropped the rest in the last 0.45 s)
      if (this.appStructure !== null && te >= (e.motion === 'full' ? 0.04 : 0.45)) {
        if (e.motion === 'full') e.structureEase = T.eSettle - 0.08
        e.structure = this.appStructure
        this.appStructure = null
      }
      // the app's depth of field comes in while the camera still glides (its 150 ms ease after the film
      // ended read as a blur settling on a still picture)
      if (te >= 0.8 && e.dof !== this.viewDof) e.dof = this.viewDof
      if (this.layer !== null && te >= T.eLanded) {
        e.sceneLayer = null
        e.overlayLayer = null
        this.releaseFilm()
      }
    }
    // the points' own twinkle comes back with act E's morph
    // (from the morph's end at 1.8×: the afterglow after the film goes on from there)
    const sinceE = e.simTime - this.eT0
    e.twinkleScale =
      this.act === 'E'
        ? smooth(sinceE / T.eMorph) *
          (1 + (e.motion === 'full' ? 0.8 : 0) * smooth((sinceE - T.eMorph + 0.3) / 0.3))
        : 0
    this.placeMark(n)
    // heartbeat once the node brain stands (lub-dub at 3.25 and 3.5 s) and the success pulse of the
    // sign-in (one beat): scale through the camera, light through the exposure — both exact, no spring
    e.exposure = 1 + 0.4 * this.beatAt(n)
    e.glow = this.viewGlow * (1 + 0.8 * this.beatAt(n) + 0.3 * this.climax())
  }

  /** 0 … 1: act E's sparkle — the hubs twinkle and impulses run while the record flows into the brain,
   *  rising in 0.3 s, settling over a second (Full only; critic round 4: the climax deflated). */
  private climax(): number {
    if (this.act !== 'E' || this.calm || this.still) return 0
    const te = this.host.engine.simTime - this.eT0
    return smooth(te / 0.3) * (1 - smooth((te - 0.45) / 1.05))
  }

  /** 0 … 1: the heartbeat's strength at nominal time n (Calm half, Off none). */
  private beatAt(n: number): number {
    const amp = this.still ? 0 : this.calm ? 0.5 : 1
    let b = 0
    if (this.act === 'B' || this.act === 'C')
      b = pulse(n - T.beat, 0.22) + 0.75 * pulse(n - T.beat - 0.27, 0.22)
    if (this.act === 'D') b = pulse(n - this.nD - 0.05, 0.3)
    return amp * b
  }

  private cameraAt(engineTime: number): CameraState {
    const n = this.nominalAt(engineTime)
    const h = this.home
    const a = Math.min(1, n / T.aEnd)
    // 12° over act A, then on, slowing, and the idle drift while the window stands (21 act A–C)
    let yaw = 12 * a
    if (n > T.aEnd) yaw += 1.6 * (1 - Math.exp(-(n - T.aEnd) / 1.2))
    if (n > T.bEnd) yaw += (this.still ? 0 : 0.3) * (n - T.bEnd)
    if (this.still) yaw = 12
    const push = 1 - 0.06 * smooth(n / T.aEnd)
    // act C: up by 8 % of the height; back down in act D
    const H = this.host.engine.canvas.clientHeight
    let rise = smooth((n - T.bEnd) / 0.5)
    if (this.act === 'D' || this.act === 'wait') rise *= 1 - smooth((n - this.nD) / 0.6)
    if (this.act === 'idle' || this.act === 'C' || this.still) rise = Math.max(rise, this.still ? 1 : 0)
    return {
      ...h,
      target: [h.target[0], h.target[1], h.target[2]],
      yaw: h.yaw + yaw * DEG,
      distance: (h.distance * push) / (1 + 0.04 * this.beatAt(n)),
      panY: h.panY - 0.08 * H * rise,
    }
  }

  /** A landed spark's brightness so that the frame's pixels carry --line-strong, like the real frame. */
  private sparkLine(p: Rect): number {
    const dpr = window.devicePixelRatio || 1
    const perimeter = 2 * (p.w + p.h) * dpr
    const perPx = Math.max(1, this.frameSparks) / Math.max(1, perimeter)
    return this.lineStrong / Math.max(1, perPx * 0.75)
  }

  private uniforms(n: number): FilmUniforms {
    // the window's frame is in page pixels; the canvas starts below the title bar
    const box = this.host.engine.canvas.getBoundingClientRect()
    const p = { ...this.panel, x: this.panel.x - box.left, y: this.panel.y - box.top }
    const flow = useStartFlow.getState()
    const e = this.host.engine
    // the welcome stands where it was written on the page: when act E gives the app's panels their room
    // the canvas moves, its letters in flight must not move with it (critic round 3: a jump at f235)
    const wb = this.welcomeBox ?? {
      x: box.left,
      y: box.top,
      w: e.canvas.clientWidth,
      h: e.canvas.clientHeight,
    }
    const W = wb.w
    const H = wb.h
    const len = this.welcomeText?.length ?? 0
    const size = Math.min(88, Math.max(40, 0.06 * W))
    const per = (T.dWritten - T.dWrite) / Math.max(1, len)
    const dWelcome = n - this.nD
    // the welcome fades as act E takes over (and at once in Off after its 800 ms)
    let welcomeA = 1
    // B → C/idle → D/wait → E: the net's light as the acts change, eased (no act switches it in a frame)
    const cl = this.climax()
    const think = (b: number, c: number, d: number, peak: number): number => {
      if (this.act === 'A' || this.act === 'B') return b
      const toC = b + (c - b) * smooth((n - T.bEnd) / 0.5)
      if (this.act === 'C' || this.act === 'idle' || this.act === 'loading') return toC
      const toD = c + (d - c) * smooth(dWelcome / 0.5)
      if (this.act !== 'E') return toD
      const te = e.simTime - this.eT0
      return Math.max(d * (1 - smooth((te - 0.2) / 1.1)), peak * cl)
    }
    if (this.still) welcomeA = dWelcome < 0.8 ? 1 : 0
    else if (this.calm) welcomeA = smooth(dWelcome / 0.25)
    return {
      time: n,
      center: this.template.center,
      radius: this.template.radius,
      glow: this.calm || this.still ? 0 : 1,
      mode: this.calm ? 1 : this.still ? 2 : 0,
      collapse: [T.collapse, T.release],
      panel: [p.x, p.y, p.w, p.h],
      // the sparks give way to the real window as it fades in over them (LoginPanel: 330 ms in the film's
      // hand-over); without one the frame stays
      sparkFade: [T.handover, flow.panelRect === null ? 0.6 : 0, HANDOVER_S],
      welcome: [wb.x - box.left + W / 2 - (len * 0.6 * size) / 2, wb.y - box.top + H * 0.5, size, this.nD],
      // solid while it runs with the head and while the finished line stands, out once 8 frames before
      // the first letter leaves (critic round 4: an 8 Hz blink read as a stutter)
      cursor: [len, per, T.blinkOff, T.dDissolve],
      welcomeA,
      // the impulses and the hubs' twinkles ease from act to act (critic round 4: they switched off in
      // one frame at f121), stay on, softer, behind the window and the welcome, and flare up once more
      // while the record flows in (act E)
      impulseA: think(1, 0.4, 0.3, 1),
      hubA: think(n < T.bEnd ? smooth((n - 3.0) / 0.3) : 1, 0.6, 0.45, 1.1),
      breath: [e.breathCenter[0], e.breathCenter[1], e.breathCenter[2], e.breathNow],
      layerA: 1,
      loading: this.act === 'wait' ? smooth((e.simTime - this.loadingOn) / 0.15) : 0,
      // the fibres between the hubs while the brain thinks; gone early in act C (only nodes stay, D-031)
      // (they fade over about eight frames into the first sparks: critic round 5 measured four)
      fibreA: (this.calm ? 0.6 : 1) * smooth((n - T.fibres) / 0.2) * (1 - smooth((n - T.bEnd + 0.05) / 0.5)),
      sparkLine: this.sparkLine(p),
      lineStrong: this.lineStrong,
      word:
        this.word === null
          ? [p.x + p.w / 2 - 66, p.y - 28 - 40, 132, 34]
          : [this.word.x - box.left, this.word.y - box.top, this.word.w, this.word.h],
      text: this.colors.text,
      text3: this.colors.text3,
    }
  }

  // ---------------------------------------------------------------- demo (scripts/demo.mjs startfilm)

  private demo(): void {
    const e = this.host.engine
    const signin = (): void => {
      // the name is typed into the window (a name is no secret), then eight dots appear in the password
      // field (a placeholder only: the recording signs in through the flow store, no password ever passes
      // through a recording; critic round 2: an empty field at "Sign in" read as a broken login)
      const name = document.querySelector<HTMLInputElement>('input[autocomplete="username"]')
      const pw = document.querySelector<HTMLInputElement>('input[autocomplete="current-password"]')
      Array.from('lena').forEach((_, k) => {
        director.after(0.5 + 0.09 * k, () => {
          if (name !== null) name.value = 'lena'.slice(0, k + 1)
        })
      })
      for (let k = 0; k < 8; k++)
        director.after(0.93 + 0.03 * k, () => {
          if (pw !== null) pw.value = '•'.repeat(k + 1)
        })
      director.after(1.2, () => {
        useStartFlow.getState().signedIn('Lena')
      })
    }
    window.__cortexDemo = { name: 'startfilm', seconds: 12, done: false }
    // a portrait recording starts with the lens folded to its head: the brain gets the width
    if (window.innerWidth < window.innerHeight) useViz.getState().setLens({ collapsed: true })
    e.governor.resetStats()
    if (useStartFlow.getState().stage === 'signin') signin()
    else {
      const stop = useStartFlow.subscribe((st) => {
        if (st.stage !== 'signin') return
        stop()
        signin()
      })
    }
  }
}

/** Whether the page may ask for record data — a re-export for the canvas (flow.ts). */
export { recordOpen }
