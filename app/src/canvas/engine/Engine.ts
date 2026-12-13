// Engine facade (09 §1.1): owns the WebGL2 backend, the particle state, the camera and the frame loop.
// React talks only to this class (and later the Director), never to shaders.
import { Camera, type CameraState } from './camera/Camera'
import { noteContext, releaseContext } from './contexts'
import { GlError, texBytes, texture, uploadRows, type Tex } from './gl'
import { clamp, type Vec3 } from './math'
import { backgroundOf, crtFor, paletteRow, parseColor, themeLook, type ThemeLook } from './palette'
import { Post } from './post/Post'
import { Governor, LEVELS, type FrameStats } from './quality/Governor'
import { Picker } from './pick/Picker'
import { Outline } from './render/Outline'
import { Tissue, type TissueData } from './render/Tissue'
import { Points, type AnatUniforms, type PointUniforms } from './render/Points'
import { STREAM_STRIDE, Streams } from './render/Streams'
import {
  Fade,
  explodeSpring,
  lodGoal,
  weakStep,
  polyAt,
  polyLength,
  sectionPlane,
  streamPositions,
  type SectionAxis,
  type StreamPath,
  type V3 as FxV3,
} from '../layouts/anatomyFx'
import { damping, Sim, SPRINGS, TEX_W, type SimUniforms } from './sim/Sim'

/** Flag of a hub (Points: 2.2× light) and of a point that was one before the running morph. */
const HUB_FLAG = 512
const WAS_HUB_FLAG = 2048

export type Motion = 'full' | 'calm' | 'off'
export type Flow = 'off' | 'gentle' | 'strong'

/** Trails (VIEW → MOTION → Trails, D-116): whether the flow's tracers leave fading comet trails. They
 *  belong to Flow Strong at the Full motion level; Gentle, Calm and Off have none. */
export function trailsOn(trails: boolean, flow: Flow, motion: Motion): boolean {
  return trails && flow === 'strong' && motion === 'full'
}

/** The share of a trail's light that stays after `dt` seconds: a trail of `tau` seconds (e^{−dt/τ}).
 *  A camera that moves (`camMove`, the view matrix's relative change this frame) shortens it, and a cut
 *  (camMove ≥ 0.05) clears it, so a comet never smears across a new framing. */
export function trailKeep(dt: number, tau: number, camMove = 0): number {
  if (camMove >= 0.05 || tau <= 1e-4) return 0
  if (dt <= 0) return 1
  return Math.exp(-dt / (tau / (1 + camMove * 300)))
}

/** The share of the points that travel at a flow strength: a few percent (Strong 5 %, Gentle 2.75 %,
 *  Calm a third of that), and in a large record at most about 1,500 signals, so the form reads exactly
 *  as at rest (D-115). `n`: the data points of the form. */
export function flowShareOf(fl: number, n = 0): number {
  if (fl <= 0) return 0
  return 0.05 * Math.min(1, fl) * Math.min(1, 30_000 / Math.max(1, n))
}

/** Flow strength 0–1 for a setting and a motion level. */
export function flowLevel(flow: Flow, motion: Motion): number {
  const f = flow === 'strong' ? 1 : flow === 'gentle' ? 0.55 : 0
  return f * (motion === 'full' ? 1 : motion === 'calm' ? 0.3 : 0)
}

/** One form's result for every particle (09 §1.4, reduced to what the engine consumes). */
export interface Layout {
  count: number
  /** data nodes (the rest are structure nodes of the anatomy); the density rule counts only these */
  dataCount?: number
  /** 4 floats per particle: x, y, z, alpha (0 = parked) */
  target: Float32Array
  /** palette index per particle */
  color: Uint8Array
  /** size multiplier per particle */
  size: Float32Array
  /** corpus day per particle, for the time window (09 §9.21) */
  times?: Float32Array
  /** anatomy (phase 6 polish): 4 bytes per particle — octahedral normal, part | furrow depth, region */
  aux?: Uint8Array
  /** flow paths (sim/paths.ts, D-115): per particle (path + 1, arc length of its place; 0 = none) and
   *  the paths, PATH_N points each; the anatomy's cord and nerve branches */
  flowP?: Float32Array
  paths?: Float32Array
  /** flags per particle (render/Points FLAG) */
  flags?: Uint16Array
  /** anatomy: per original, the region (anchor `g`) whose label counts it; 0xffffffff = none (D-119) */
  entryGroup?: Uint32Array
  /** stagger group per particle; groups leave in order of distance to the cause (09 §3.3) */
  group?: Uint32Array
  home: CameraState
  /** base point size in CSS px (09 §1.9) */
  baseSize: number
  radius: number
}

export interface MorphOptions {
  /** cause of the morph in world space (09 §3.3); default: form centre */
  cause?: Vec3
  /** true: jump without a morph (first paint, reduced motion) */
  instant?: boolean
  /** move the camera to the new home (default true) */
  camera?: boolean
  /** play the flow backwards (undo as rewind, 09 §8.4) */
  reverse?: boolean
  /** start positions (x, y, z, alpha per particle) instead of where particles are now (birth) */
  from?: Float32Array
  /** per-particle delays in seconds instead of the stagger from the cause (birth) */
  delays?: Float32Array
  /** sizes the particles start from (with `from`): they ease to the new form's sizes with the flight
   *  instead of switching in one frame (the start film's act E) */
  fromSize?: Float32Array
  /** where the particles are at the start (with `from`, which is then only the anchors they fly from):
   *  a morph that starts from a picture at rest keeps every particle's small offset from its anchor
   *  instead of snapping it onto the anchor in the first frames (the start film's act E) */
  fromPos?: Float32Array
  /** velocities the particles start with (with `from`; default at rest): a morph that starts from
   *  where the particles are keeps their motion, so the first frame does not change every streak */
  fromVel?: Float32Array
  /** palette colours the particles start from (with `from`): they ease into the new form's colours
   *  with the colour mix instead of starting in them (the start film's act E: no colour pop) */
  fromColor?: Uint8Array
  /** how long the sequence runs before it counts as done, seconds (default 1.6) */
  duration?: number
  /** rate of the flight's anchor curve (1/s; default Full 9, Calm 10): lower starts softer — the start
   *  film's act E eases its morph in over about six frames instead of jumping off (critic round 3) */
  omega?: number
  /** internal: the Off swap after its 120 ms fade-out */
  offSwap?: boolean
}

export interface Clock {
  now(): number // seconds
}

/** What a scene layer (the start film, spec 21 §6) draws with: the frame's camera and target size. */
export interface SceneFrame {
  gl: WebGL2RenderingContext
  viewProj: Float32Array
  view: Float32Array
  eye: Vec3
  /** render target size in device px */
  width: number
  height: number
  /** device px per CSS px (with the quality's render scale) */
  dpr: number
  time: number
}

const realClock: Clock = { now: () => performance.now() / 1000 }

const MOTION = {
  full: {
    restScale: 1,
    morphAmp: 0.3,
    stretch: 1,
    twinkle: 0.12,
    flash: 1 / 4000,
    chroma: 2,
    breath: 0.01,
    sway: 1,
  },
  calm: {
    restScale: 0.35,
    morphAmp: 0,
    stretch: 0.4,
    twinkle: 0.05,
    flash: 0,
    chroma: 0,
    breath: 0.005,
    sway: 0.4,
  },
  off: { restScale: 0, morphAmp: 0, stretch: 0, twinkle: 0, flash: 0, chroma: 0, breath: 0, sway: 0 },
} as const

const hf = new Float32Array(1)
const hu = new Uint32Array(hf.buffer)

/** float → IEEE half bits (for packHalf2x16 in meta.z); no allocation (runs per particle per frame
 *  while sizes morph). */
export function toHalf(f: number): number {
  hf[0] = f
  const x = hu[0] ?? 0
  const sign = (x >> 16) & 0x8000
  let e = ((x >> 23) & 0xff) - 127 + 15
  let m = x & 0x7fffff
  if (e <= 0) {
    if (e < -10) return sign
    m = (m | 0x800000) >> (1 - e)
    return sign | ((m + 0x1000) >> 13)
  }
  if (e >= 31) return sign | 0x7c00
  m += 0x1000
  if (m & 0x800000) {
    m = 0
    e += 1
  }
  return sign | (e << 10) | (m >> 13)
}

const f32 = new Float32Array(1)
const u32 = new Uint32Array(f32.buffer)
const EMPTY_F32 = new Float32Array(0)
const EMPTY_U32 = new Uint32Array(0)
/** how long the window is hidden before the engine lets go of its targets (spec 20 §2: after 5 s) */
const PARK_AFTER_MS = 5000
/** frames without a pointer over the canvas before the ID target is freed (≈ 3 s) */
const PICK_HOLD_FRAMES = 180

export class Engine {
  readonly gl: WebGL2RenderingContext
  readonly camera: Camera
  readonly governor: Governor
  private sim: Sim
  private points: Points
  private picker: Picker
  private frameNo = 0
  /** CSS-pixel position to pick at (pointer over the canvas), null = no picking */
  pickAt: [number, number] | null = null
  /** called when the particle under the cursor changes (-1 = none) */
  onPick: ((oid: number) => void) | null = null
  private post: Post
  private palette: Tex
  private count = 0
  private layout: Layout | null = null
  private meta: Uint32Array
  private time = 0
  private morphT0 = -1e6
  private morphEnd = -1e6
  private curlSign = 1
  private acc = 0
  private lastFrame = -1
  private raf = 0
  private running = false
  private bg: [number, number, number] = [0, 0, 0]
  private textColor: [number, number, number] = [1, 1, 1]
  private outline: Outline | null = null
  private outlineNow = 0
  private tissue: Tissue | null = null
  private tissueNow = 0
  private mindNow = 1
  /** spec 16: opacity of the tissue layer (0 = none) and the share of the particles ("Mind") */
  tissueAlpha = 0
  mind = 1
  /** visibility of the anatomy's structure nodes (owner: the anatomy is made only of nodes) */
  structure = 1
  /** seconds a change of `structure` takes in Full (S-curve); the start film settles slower in act E */
  structureEase = 0.45
  private structureNow = 1
  private sFrom = 1
  private sGoal = 1
  private sT0 = -1e9
  /** boot gate of the structure: hidden during the heartbeat, grows in with the crown */
  private gateT0 = -1e9
  private gateDur = 1

  /** The real anatomy mesh (spec 16 §2.4, WebGL2 path). */
  setTissue(d: TissueData): void {
    this.tissue = new Tissue(this.gl, d)
  }
  /** brain outline strength target (09 §5.1.9: 0–100 %, default 12 %) */
  outlineAlpha = 0
  private shocks = new Float32Array(32)
  private shockParams = new Float32Array(32)
  private shockNext = 0
  private glitch = new Float32Array(24)
  private glitchUntil = -1
  motion: Motion = 'full'
  hover = -1
  selected = -1
  /** The anatomy polish (spec 16 §2.4–2.5, phase 6; nodes only, D-031). `on` follows the form. */
  readonly anatomy = {
    on: false,
    /** rim light and furrow strength */
    rim: 0.75,
    furrows: 0.7,
    section: 'off' as SectionAxis,
    /** where the cut plane stands, −1 … 1 across the brain */
    sectionPos: 0,
    explode: false,
    /** region code under the cursor (layouts/anatomyFx regionCode), 0 none */
    hoverRegion: 0,
    /** the fine level: by the camera's distance, or forced (tests, films) */
    lod: 'auto' as 'auto' | 'near' | 'far',
    /** the brain's box (the cut plane moves across it) */
    box: { min: [-1, -1, -1] as FxV3, max: [1, 1, 1] as FxV3 },
  }
  /** the idle drift's strength (1 = the motion mode's; a clock's hands stand still at 0.2) */
  restScale = 1
  /** VIEW → MOTION → Flow (09 §1.6 F_signature): points keep travelling along their form. Calm keeps a
   *  third of it, Off (and reduced motion, which is Off) none. */
  flow: Flow = 'off'
  /** the form's flow direction (Sim `flowDir`): 0 currents, 1 around the centre, 2 along x, 3 anatomy, 4 up */
  flowMode = 0
  /** the form's share of the flow (charts with cells keep less, so their lattice stays sharp) */
  flowScale = 1
  /** VIEW → MOTION → Trails (D-116): with Flow Strong at Full motion, the tracers leave fading comet
   *  trails, like light in a long exposure */
  trails = true
  /** how long a trail glows, seconds of the picture's time (its light falls to 1/e) */
  trailTau = 0.42
  /** the trail's light against the points' (1 = a tracer's head as bright as before) */
  trailGain = 0.45
  /** where the trail light's soft shoulder halves it (many crossing comets never burn out to white) */
  trailSat = 0.6
  /** how far the trails are on (eased 0 → 1 over ≈ 0.25 s; they shorten as it falls) */
  private trailNow = 0
  /** the trail target holds nothing from an older picture */
  private trailFresh = true
  private lastViewProj = new Float32Array(16)
  /** light in flight: while a particle morphs its alpha is raised by up to this share, so a swarm
   *  spread out between two pictures never reads as a dim haze (critic 5A item 10; D-061 "a morph
   *  never goes dark") */
  morphGlow = 0.8
  /** weak hardware (16 §2.4): the fine level, the rim and the depth blur stay off */
  fallback = false
  /** called once when the fallback switches on (the status line says it, 16 test 20) */
  onFallback: (() => void) | null = null
  private aux: Tex | null = null
  private auxLive = false
  private anatFade = new Fade(0, 0.45)
  private secFade = new Fade(0, 0.35)
  private lodFade = new Fade(0)
  private plane: [number, number, number, number] = [0, 0, 1, 1e6]
  private expX = 0
  private expV = 0
  private slowSince = -1
  private streams: Streams | null = null
  private streamPaths: StreamPath[] = []
  private streamBuf = new Float32Array(0)
  private streamTmp = new Float32Array(0)
  private streamPart = new Uint8Array(0)
  private fires: { route: Float32Array; len: number; t0: number; part: number }[] = []
  private accent: [number, number, number] = [1, 0.3, 0.8]
  /** the LOD cross-fade's value and goal (tests, 16 test 19) */
  get lodNow(): { value: number; goal: number } {
    return { value: this.lodFade.value, goal: this.lodFade.target }
  }
  get explodeNow(): number {
    return this.expX
  }
  get sectionNow(): number {
    return this.secFade.value
  }
  /** The stream paths of the anatomy (worker: AnatomyFxInfo.streams). */
  setStreams(paths: StreamPath[]): void {
    this.streamPaths = paths
  }
  /** Recall firing (16 §2.3): a pulse runs along `route` (x y z per point, a path of the brain's net). */
  fire(route: Float32Array, delay = 0): void {
    if (route.length < 6 || this.motion === 'off') return
    this.fires.push({ route, len: polyLength(route), t0: this.time + delay, part: 0 })
    if (this.fires.length > 24) this.fires.shift()
  }
  private selT0 = -1e9

  /** Select a particle (09 §9.5): size pops ×1.6 → 1 on the `pop` spring, brightness impulse 2.5×. */
  select(oid: number): void {
    this.selected = oid
    this.selT0 = this.time
  }

  private selPop(): [number, number] {
    const u = this.time - this.selT0
    if (u < 0 || u > 1 || this.motion === 'off') return [1, 1]
    // pop spring k 300, ζ 0.6: x(t) = 1 + 0.6·e^{−ζωt}·cos(ω_d t)
    const w = Math.sqrt(SPRINGS.pop.k)
    const z = SPRINGS.pop.zeta
    const size = 1 + 0.6 * Math.exp(-z * w * u) * Math.cos(w * Math.sqrt(1 - z * z) * u)
    return [size, 1 + 1.5 * Math.exp(-u / 0.1)]
  }
  mouse: [number, number, number, number] = [0, 0, 0, 0]
  mouseRadius = 0.25
  sizeScale = 1
  breathing = false
  /** VIEW drawer "Glow": bloom strength factor */
  glow = 1
  /** how the theme draws the particles (08 §2.2, 09 §1.9, 14 §4): read from the tokens with the palette */
  look: ThemeLook = themeLook(null)
  /** DOF on/off (tests and the VIEW drawer) */
  dof = true
  /** auto exposure: current factor and the lit-luminance target (0 = off) */
  exposure = 1
  exposureTarget = 0
  /** burn-out bar on the brightest 0.5 % of the fine bloom mip (0 = controller off) */
  peakTarget = 0.5
  /** the auto exposure's time constant, s (the start film slows it for a few seconds after its end) */
  exposureTau = 1.2
  /** Off-mode crossfade start (sim time) */
  private fadeT0 = -1e9
  private bloomNow = 1
  private pendingOff: { l: Layout; opt: MorphOptions } | null = null
  private offSwapAt = 0
  private bloomMips = 5
  private lastCenterX: number | null = null
  /** MOTION → Speed (0–2): breathing, sway and turning tempo (09 §5.1.9) */
  speed = 1
  breathCenter: Vec3 = [0, 0, 0]
  onFrame: ((t: number) => void) | null = null
  /** Drawn into the scene after the points, additive (the start film's glyphs and sparks, spec 21 §6). */
  sceneLayer: ((f: SceneFrame) => void) | null = null
  /** Drawn onto the finished picture after the post chain: no bloom, no grain (the start film's crisp
   *  welcome lettering, spec 21 act D). */
  overlayLayer: ((f: SceneFrame) => void) | null = null
  /** The crown's breathing scale of the last frame (the start film places its node lights with it). */
  breathNow = 1
  /** Scales the points' own twinkle and flashes (the start film keeps them still and twinkles its hubs
   *  itself: a twinkle tied to the particle's index would flicker when act E hands the nodes over). */
  twinkleScale = 1
  /** Sets the camera for this frame before it is updated (the start film drives its own camera). */
  cameraDriver: ((time: number) => CameraState | null) | null = null
  /** Heartbeat scale on top of the breathing (spec 21 act B: 1 → 1.04 → 1) */
  beat = 1
  /** overlays that follow the camera (tooltip, labels) */
  readonly frameListeners = new Set<() => void>()

  constructor(
    readonly canvas: HTMLCanvasElement,
    capacity: number,
    private clock: Clock = realClock,
    private styleRoot: Element = document.documentElement,
  ) {
    const gl = canvas.getContext('webgl2', {
      antialias: false,
      alpha: false,
      depth: false,
      stencil: false,
      premultipliedAlpha: true,
      preserveDrawingBuffer: false,
      powerPreference: 'high-performance',
      desynchronized: true,
    })
    if (gl === null) throw new GlError('WebGL2 is not available')
    if (gl.getExtension('EXT_color_buffer_float') === null)
      throw new GlError('EXT_color_buffer_float missing')
    this.gl = gl
    noteContext(gl)
    this.sim = new Sim(gl, capacity)
    this.points = new Points(gl)
    this.picker = new Picker(gl)
    this.post = new Post(gl)
    this.palette = texture(gl, 256, 1, 'rgba8')
    this.highlight = texture(gl, TEX_W, this.sim.rows, 'r8')
    this.meta = new Uint32Array(this.sim.capacity * 4)
    this.camera = new Camera({
      target: [0, 0, 0],
      distance: 4,
      yaw: 0,
      pitch: 0,
      fovY: 0.6,
      panX: 0,
      panY: 0,
    })
    this.governor = new Governor(() => this.isMorphing())
    // a panel opening beside the canvas resizes it between two frames: draw at once (no time passes),
    // before the browser paints, so no frame shows the old picture stretched into the new box
    // (critic round 4: a one-frame jump on click)
    this.resizeObs = new ResizeObserver(() => {
      if (this.lastFrame >= 0) this.frame()
    })
    this.resizeObs.observe(canvas)
    this.refreshTheme()
  }

  get capacity(): number {
    return this.sim.capacity
  }

  /** Re-read palette and background from the CSS tokens (theme or palette change). */
  refreshTheme(): void {
    uploadRows(this.gl, this.palette, 0, 1, paletteRow(this.styleRoot))
    this.bg = backgroundOf(this.styleRoot)
    this.look = themeLook(this.styleRoot)
    const [r, g, b] = parseColor(
      getComputedStyle(this.styleRoot).getPropertyValue('--text') || 'rgb(255, 255, 255)',
    )
    this.textColor = [r / 255, g / 255, b / 255]
    const cs = getComputedStyle(this.styleRoot)
    const [ar, ag, ab] = parseColor(
      cs.getPropertyValue('--magenta') || cs.getPropertyValue('--pink') || 'rgb(255, 80, 200)',
    )
    this.accent = [ar / 255, ag / 255, ab / 255]
  }

  isMorphing(): boolean {
    return this.time < this.morphEnd
  }

  /** Apply a form: first call places particles directly, later calls morph (09 §3). */
  setLayout(l: Layout, opt: MorphOptions = {}): void {
    // Off (09 §8.5): one 240 ms crossfade — out for 120 ms, swap, in for 120 ms; the camera snaps
    if (this.layout !== null && opt.instant !== true && this.motion === 'off' && opt.offSwap !== true) {
      // a second layout while the picture is still fading back in (a follow-up request of the same
      // change) swaps at once instead of dipping to black again (critic round 3: Off flicker)
      if (this.pendingOff === null && this.time - this.fadeT0 < 0.24 && this.time - this.fadeT0 >= 0.12) {
        this.setLayout(l, { ...opt, offSwap: true })
        return
      }
      if (this.pendingOff === null) {
        this.fadeT0 = this.time
        this.offSwapAt = this.time + 0.12
      }
      this.pendingOff = { l, opt }
      return
    }
    const n = Math.min(l.count, this.sim.capacity)
    const first = this.layout === null
    this.morphOmega = opt.omega ?? 0
    const prevCount = this.count
    this.layout = l
    this.count = Math.max(n, prevCount)
    // delays: distance rank from the cause, ≤ 350 ms, with ±40 ms jitter (09 §3.3)
    const cause = opt.cause ?? [0, 0, 0]
    const delays = opt.delays ?? staggerDelays(l, n, cause, opt.reverse === true)
    // Calm (09 §8.5): the whole morph within ≈ 900 ms — a short stagger (≤ 140 ms) before the 0.75 s flight
    if (opt.delays === undefined && this.motion === 'calm')
      for (let i = 0; i < n; i++) delays[i] = (delays[i] ?? 0) * 0.4
    // sizes morph with the flight (each point on its own delay and the anchor curve), so the new form's
    // point sizes do not switch in one frame (critic round 8: cord +46 %, crown −32 % at morph start)
    const plain =
      !first &&
      opt.instant !== true &&
      (opt.from === undefined || opt.fromSize !== undefined) &&
      this.motion !== 'off'
    if (this.sizeShown.length < this.count) {
      const grown = new Float32Array(this.count)
      grown.set(this.sizeShown)
      this.sizeShown = grown
    }
    this.sizeFrom = this.sizeShown.slice(0, n)
    this.sizeTo = new Float32Array(n)
    this.sizeDelay = new Float32Array(n)
    // sprites beyond the new count keep their size while they fade out
    let sizeMax = this.count > n ? this.sizeMax : 0
    for (let i = 0; i < n; i++) {
      const o = i * 4
      const flags = l.flags?.[i] ?? 0
      const colorB = l.color[i] ?? 0
      // start from the colour on screen: the previous target colour (byte 1), not the previous start
      // (particles beyond the previous count had no colour yet: they start in their own)
      const colorA = opt.fromColor?.[i] ?? (i < prevCount ? ((this.meta[o + 1] ?? 0) >> 8) & 255 : colorB)
      // a hub of the form on screen keeps its light until its own flight starts (flag 2048, Points)
      const wasHub = plain && i < prevCount && (((this.meta[o + 1] ?? 0) >>> 16) & HUB_FLAG) !== 0
      this.meta[o] = i
      this.meta[o + 1] =
        (first ? colorB : colorA) | (colorB << 8) | ((flags | (wasHub ? WAS_HUB_FLAG : 0)) << 16)
      const sTo = l.size[i] ?? 1
      const sFrom =
        opt.fromSize !== undefined
          ? (opt.fromSize[i] ?? sTo)
          : plain && i < prevCount
            ? (this.sizeFrom[i] ?? sTo)
            : sTo
      this.sizeTo[i] = sTo
      this.sizeFrom[i] = sFrom
      sizeMax = Math.max(sizeMax, sTo, sFrom)
      this.sizeDelay[i] = delays[i] ?? 0
      // what is drawn from now on (meta below): a size morph starts from it. Set it for every point —
      // a sequence with its own start sizes (the start film's hand-over) left the points whose size
      // did not change at a stale value, and the next morph started them there: the nerve branches
      // shrank to nothing and the twig tips swelled to thick white marks in one frame (critic round 3)
      this.sizeShown[i] = sFrom
      this.meta[o + 2] = toHalf(sFrom) | (toHalf(delays[i] ?? 0) << 16)
      // structure nodes (beyond the data) carry no date: NaN is never outside the time window
      f32[0] = l.times?.[i] ?? (i >= (l.dataCount ?? l.count) ? NaN : 0)
      this.meta[o + 3] = u32[0] ?? 0
    }
    // particles beyond the new count fade out where they are (zero targets); a layout of the full count
    // is uploaded as it is, without a copy
    let target = l.target.subarray(0, n * 4)
    if (this.count > n) {
      target = new Float32Array(this.count * 4)
      target.set(l.target.subarray(0, n * 4))
    }
    if (first || opt.instant === true || this.motion === 'off') {
      this.sim.writeTargets('A', target)
      this.sim.writeTargets('B', target)
      // Off (09 §8.5): no particle flight — the new form is placed at once and fades in over 240 ms
      const offSwitch = !first && opt.instant !== true
      if (first || offSwitch) this.sim.writeState(target, null)
      this.morphT0 = this.time - 10
      this.morphEnd = this.time
    } else if (opt.from !== undefined) {
      // a sequence with its own start (birth): particles begin at `from`, invisible until their delay
      let from = opt.from.subarray(0, this.count * 4)
      if (from.length < this.count * 4) {
        from = new Float32Array(this.count * 4)
        from.set(opt.from)
      }
      let vel: Float32Array | null = null
      if (opt.fromVel !== undefined) {
        vel = new Float32Array(this.count * 4)
        vel.set(opt.fromVel.subarray(0, Math.min(opt.fromVel.length, this.count * 4)))
      }
      let pos = from
      if (opt.fromPos !== undefined) {
        pos = new Float32Array(this.count * 4)
        pos.set(opt.fromPos.subarray(0, Math.min(opt.fromPos.length, this.count * 4)))
      }
      this.sim.writeState(pos, vel)
      this.sim.writeTargets('A', from)
      this.sim.writeTargets('B', target)
      this.morphT0 = this.time
      this.morphEnd = this.time + (opt.duration ?? 1.6)
    } else {
      this.sim.positionsToTargetA()
      this.sim.writeTargets('B', target)
      this.morphT0 = this.time
      // Calm ends with its shorter morph (≈ 0.9 s), Full after 1.6 s
      this.morphEnd = this.time + (opt.duration ?? (this.motion === 'calm' ? 0.95 : 1.6))
    }
    this.sizeMax = sizeMax
    this.sizeMorph = plain
    if (plain) {
      const ch: number[] = []
      for (let i = 0; i < n; i++)
        if (Math.abs((this.sizeFrom[i] ?? 1) - (this.sizeTo[i] ?? 1)) > 1e-3) ch.push(i)
      this.sizeChanged = Uint32Array.from(ch)
      if (ch.length === 0) this.endSizeMorph()
    } else this.endSizeMorph()
    this.curlSign = opt.reverse === true ? -1 : 1
    this.uploadAux(l.aux, n)
    this.sim.writePaths(l.flowP ?? null, l.paths ?? null)
    this.sim.writeMeta(this.meta.subarray(0, this.count * 4))
    // Off has no colour transition: the new colours are there when the picture fades back in
    this.colorMixT0 = this.motion === 'off' ? this.time - 1 : this.time
    if (opt.camera !== false) {
      if (first || opt.instant === true || opt.offSwap === true) this.camera.set(l.home)
      this.camera.goTo(l.home, true) // the form's readable view is the start view (16 §1.1)
      this.camera.hull = l.radius
    }
  }

  /** The anatomy's per-node bytes (phase 6): made on the first anatomy, zeroed when a form has none. */
  private uploadAux(aux: Uint8Array | undefined, n: number): void {
    if (aux === undefined && !this.auxLive) return
    const gl = this.gl
    const rows = this.sim.rows
    if (this.aux === null) this.aux = texture(gl, TEX_W, rows, 'rgba8')
    const all = new Uint8Array(TEX_W * rows * 4)
    if (aux !== undefined) all.set(aux.subarray(0, Math.min(aux.length, n * 4, all.length)))
    uploadRows(gl, this.aux, 0, rows, all)
    this.auxLive = aux !== undefined
  }

  /** ANSWERS Flow (09 §6.2): new targets for the first `data.length / 4` particles while no morph
   *  runs; the particles follow them on their springs, so a path that moves on reads as a flow. */
  drift(data: Float32Array): void {
    if (this.layout === null || this.isMorphing() || this.pendingOff !== null) return
    this.sim.writeTargets('B', data)
  }

  private colorMixT0 = -1e6
  private sizeShown = EMPTY_F32
  private sizeFrom = EMPTY_F32
  private sizeTo = EMPTY_F32
  private sizeDelay = EMPTY_F32
  private sizeMorph = false
  /** the largest size multiplier on screen (the point renderer's bound, render/Points `spriteBound`) */
  private sizeMax = 1
  private sizeChanged = EMPTY_U32
  private bFrom = -1
  private bGoal = -1
  private bT0 = -1e9

  /** The form's base point size eases with the morph (S-curve, 0.6 s; Off at once): it switched in one
   *  frame and every point lost 15 % of its size at a morph start (critic round 8). */
  private baseSizeNow(goal: number): number {
    if (this.bGoal < 0 || this.motion === 'off') {
      this.bFrom = goal
      this.bGoal = goal
      this.bT0 = -1e9
      return goal
    }
    if (goal !== this.bGoal) {
      const u0 = clamp((this.time - this.bT0) / 0.6, 0, 1)
      this.bFrom = this.bFrom + (this.bGoal - this.bFrom) * u0 * u0 * (3 - 2 * u0)
      this.bGoal = goal
      this.bT0 = this.time
    }
    const u = clamp((this.time - this.bT0) / 0.6, 0, 1)
    return this.bFrom + (this.bGoal - this.bFrom) * u * u * (3 - 2 * u)
  }
  private apertureNow = 0

  /** the morph's own anchor rate (0: the motion mode's) */
  private morphOmega = 0
  private omegaNow(): number {
    return this.morphOmega > 0 ? this.morphOmega : this.motion === 'calm' ? 10 : 9
  }

  /** During a morph: each point's size eases from the old to the new form's on the sim's anchor curve. */
  private stepSizes(omega: number): void {
    if (!this.sizeMorph) return
    const done = this.time >= this.morphEnd
    // only the points whose size differs between the two forms (the structure nodes never do)
    for (const i of this.sizeChanged) {
      const tau = Math.max(0, this.time - this.morphT0 - (this.sizeDelay[i] ?? 0))
      const a = done ? 1 : 1 - (1 + omega * tau) * Math.exp(-omega * tau)
      const from = this.sizeFrom[i] ?? 1
      const sz = from + ((this.sizeTo[i] ?? 1) - from) * a
      this.sizeShown[i] = sz
      const o = i * 4
      this.meta[o + 2] = toHalf(sz) | ((this.meta[o + 2] ?? 0) & 0xffff0000)
    }
    this.sim.writeMeta(this.meta.subarray(0, this.count * 4))
    if (done) this.endSizeMorph()
  }

  /** The size morph's work arrays (from, to, delay per point) are only read while it runs. */
  private endSizeMorph(): void {
    this.sizeMorph = false
    this.sizeFrom = EMPTY_F32
    this.sizeTo = EMPTY_F32
    this.sizeDelay = EMPTY_F32
    this.sizeChanged = EMPTY_U32
  }

  /** How much of the picture shows (Off crossfade × boot fade): overlays fade with it. */
  get pictureFade(): number {
    return this.offFade()
  }

  /** Seconds until a waiting Off swap lands (0: none waits). */
  get offSwapIn(): number {
    return this.pendingOff === null ? 0 : Math.max(0, this.offSwapAt - this.time)
  }

  /** Off crossfade factor (1 → 0 over 120 ms, swap, 0 → 1 over 120 ms) times the boot fade-in */
  private offFade(): number {
    const t = this.time - this.fadeT0
    const cross = t < 0.12 ? clamp(1 - t / 0.12, 0, 1) : clamp((t - 0.12) / 0.12, 0, 1)
    return cross * clamp((this.time - this.fadeInT0) / this.fadeInDur, 0, 1) * this.burstExposure()
  }

  private fadeInT0 = -1e9
  private fadeInDur = 1

  /** Hide the structure nodes until `revealStructure` (boot heartbeat, 09 §9.1). */
  hideStructure(): void {
    this.gateT0 = 1e9
  }

  /** Let the structure grow in after `delay` over `seconds` (with the crown after the burst). */
  revealStructure(delay: number, seconds: number): void {
    this.gateT0 = this.time + delay
    this.gateDur = Math.max(0.01, seconds)
  }

  private structureGate(): number {
    const t = clamp((this.time - this.gateT0) / this.gateDur, 0, 1)
    return t * t * (3 - 2 * t)
  }

  /** The burst starts with every point near the centre: keep the exposure low until it spreads. */
  private burstExposure(): number {
    const t = clamp((this.time - this.burstT0) / 0.9, 0, 1)
    return 0.45 + 0.55 * t * t * (3 - 2 * t)
  }

  /** The whole picture fades in from black (boot in Off: 200 ms, 09 §9.1). */
  fadeIn(seconds: number): void {
    this.fadeInT0 = this.time
    this.fadeInDur = Math.max(0.01, seconds)
  }

  /** Boot in Calm (09 §9.1): no burst — every point fades in at its own place, staggered from the
   *  centre outwards over 900 ms. */
  appearInPlace(center: Vec3, seconds = 0.9): void {
    const l = this.layout
    if (l === null) return
    const n = this.count
    const from = new Float32Array(n * 4)
    from.set(l.target.subarray(0, Math.min(l.target.length, n * 4)))
    for (let i = 0; i < n; i++) from[i * 4 + 3] = 0
    const d = staggerDelays(l, n, center, false)
    // the last point starts after `seconds − 0.55 s` and needs ≈ 0.5 s to fade in (ω 10): all within
    // `seconds` (the fade ran to 1.2 s; 09 §9.1 gives Calm 900 ms)
    const spread = Math.max(0, seconds - 0.55) / 0.35
    for (let i = 0; i < n; i++) d[i] = (d[i] ?? 0) * spread
    this.setLayout(l, { from, delays: d, duration: seconds, camera: false })
  }

  /** Brain mesh for the outline layer (built once in the worker). */
  setOutline(mesh: { positions: Float32Array; normals: Float32Array; indices: Uint32Array }): void {
    this.outline = new Outline(this.gl, mesh)
  }

  /** Click shock wave (09 §9.5): front r(t) = 220 px (1 - e^{-t/140 ms}), push 900 px/s² in an
   *  18-px band, spring back with `shock`. Up to 8 at once, the oldest is replaced. */
  shock(at: Vec3): void {
    if (this.motion === 'off') return
    const s = this.shockNext % 8
    this.shockNext++
    const wpp = this.camera.worldPerPixel()
    const calm = this.motion === 'calm'
    this.shocks.set([at[0], at[1], at[2], this.time], s * 4)
    this.shockParams.set([220 * wpp * (calm ? 0.5 : 1), calm ? 0 : 900 * wpp, 18 * wpp, 0.6], s * 4)
    this.shockStarts.push({ at, t: this.time })
    if (this.shockStarts.length > 8) this.shockStarts.shift()
  }

  /** screen-space rings of recent clicks, for the overlay (09 §9.5) */
  readonly shockStarts: { at: Vec3; t: number }[] = []

  /** Magnetism (09 §9.6): repel within 90 px, (1 - d/R)², stronger with cursor speed, at most
   *  6 px (Calm 2 px), 30 % during morphs. `null` = pointer gone. */
  setPointer(at: Vec3 | null, speedPxPerS = 0): void {
    if (at === null || this.magnet === 'off') {
      this.mouse = [0, 0, 0, 0]
      return
    }
    this.camera.noteInput(this.clock.now())
    const wpp = this.camera.worldPerPixel()
    const maxPx = this.magnet === 'attract' ? 4 : this.motion === 'calm' ? 2 : 6
    const speed = 0.4 + 0.6 * clamp(speedPxPerS / 800, 0, 1)
    // steady-state deflection = F / k_hold, so F = maxPx · wpp · k_hold
    const m = maxPx * wpp * SPRINGS.hold.k * speed * (this.isMorphing() ? 0.3 : 1)
    this.mouse = [at[0], at[1], at[2], this.magnet === 'attract' ? m : -m]
    this.mouseRadius = 90 * wpp
  }

  magnet: 'repel' | 'attract' | 'off' = 'repel'
  /** VIEW → Film grain */
  grain = true

  // ---------- search highlight and time window ----------
  private highlight: Tex
  private searchOn = 0
  /** the search state as drawn: Full switches with the wave front, Calm eases over 120 ms, Off at once;
   *  ending a search eases out in 120 ms (critic round 9: a one-frame 50 % cut in Calm) */
  private searchNow = 0
  private waveT0 = -1e6
  private waveX0 = 0
  /** share of the entries inside the time window (set by the view with the count) */
  windowShare = 1
  private tw: [number, number] = [-1e9, 1e9]
  private twPrev: [number, number] = [-1e9, 1e9]
  private twT0 = -1e9

  /** Scrubbing window in corpus days (09 §9.21); a change animates over 120 ms in the shader. */
  get timeWindow(): [number, number] {
    return this.tw
  }

  set timeWindow(w: [number, number]) {
    this.setTimeWindow(w)
  }

  /** `instant`: no transition (hiding everything before the boot). Changes within 120 ms of the last
   *  transition join it, so a continuous scrub runs in 120-ms batches. */
  setTimeWindow(w: [number, number], instant = false): void {
    if (w[0] === this.tw[0] && w[1] === this.tw[1]) return
    if (instant) {
      this.tw = [w[0], w[1]]
      this.twPrev = [w[0], w[1]]
      this.twT0 = -1e9
      return
    }
    if (this.time - this.twT0 >= 0.12) {
      this.twPrev = this.tw
      this.twT0 = this.time
    }
    this.tw = [w[0], w[1]]
  }

  /** Search hits (09 §9.9): one byte per particle; the state switches as the wave front passes
   *  from the search field (x0 in CSS px) to the right at 2,400 px/s. `null` ends the search;
   *  `wave = false` swaps the hits without a new front (the complete result after the first page). */
  setHighlight(hits: Uint8Array | null, x0Css = 0, wave = true, strength = 1): void {
    if (hits === null) {
      this.searchOn = 0
      return
    }
    const rows = this.sim.rows
    const pad = new Uint8Array(rows * TEX_W)
    pad.set(hits.subarray(0, pad.length))
    uploadRows(this.gl, this.highlight, 0, rows, pad)
    if (wave || this.searchOn === 0) {
      this.waveT0 = this.time
      this.waveX0 = x0Css
    }
    // how far the search state applies: 1 for a search (the rest steps back to 35 %); the AI's
    // reading keeps the view running behind its hits (09 §9.7, §9.16: a soft darkening, not a blackout)
    this.searchOn = Math.min(1, Math.max(0.05, strength))
  }

  // ---------- boot (09 §9.1) ----------
  private burstT0 = -1e6

  /** springs after the burst: 0 → 1 with a smoothstep over 0.9 s, so the form gathers instead of
   *  snapping in (critic, phase 2) */
  private springRamp(): number {
    const t = clamp((this.time - this.burstT0) / 0.9, 0, 1)
    return t * t * (3 - 2 * t)
  }

  /** Burst: every particle starts in the centre and flies out towards its target, springs ramp
   *  from 0 to full over 900 ms. Calm: points fade in at their targets; Off: instant. */
  burst(center: Vec3 = [0, 0, 0]): void {
    if (this.layout === null) return
    const n = this.count
    const tgt = this.layout.target
    if (this.motion !== 'full') return
    const pos = new Float32Array(n * 4)
    const vel = new Float32Array(n * 4)
    for (let i = 0; i < n; i++) {
      const tx = (tgt[i * 4] ?? 0) - center[0]
      const ty = (tgt[i * 4 + 1] ?? 0) - center[1]
      const tz = (tgt[i * 4 + 2] ?? 0) - center[2]
      const tl = Math.hypot(tx, ty, tz) || 1
      const rx = hash01(i * 3 + 1) * 2 - 1
      const ry = hash01(i * 3 + 2) * 2 - 1
      const rz = hash01(i * 3 + 3) * 2 - 1
      const rl = Math.hypot(rx, ry, rz) || 1
      let dx = 0.7 * (tx / tl) + 0.3 * (rx / rl)
      let dy = 0.7 * (ty / tl) + 0.3 * (ry / rl)
      let dz = 0.7 * (tz / tl) + 0.3 * (rz / rl)
      const dl = Math.hypot(dx, dy, dz) || 1
      dx /= dl
      dy /= dl
      dz /= dl
      const sp = 1.9 * (0.6 + 0.8 * hash01(i * 7 + 5))
      // start in a small ball, not one point, and with a mild glow: all particles on one pixel burnt
      // out into a white disc (critic, phase 2)
      const r0 = 0.16 * Math.cbrt(hash01(i * 11 + 3))
      // written one by one: an array literal per particle was 340 k short-lived arrays at every boot
      // (36 MB of garbage, the page's heap grew on it — spec 20 §3.3)
      pos[i * 4] = center[0] + dx * r0
      pos[i * 4 + 1] = center[1] + dy * r0
      pos[i * 4 + 2] = center[2] + dz * r0
      pos[i * 4 + 3] = tgt[i * 4 + 3] ?? 1
      vel[i * 4] = dx * sp
      vel[i * 4 + 1] = dy * sp
      vel[i * 4 + 2] = dz * sp
      vel[i * 4 + 3] = 0.35
    }
    this.sim.writeState(pos, vel)
    this.burstT0 = this.time
    this.morphT0 = this.time - 10
    this.morphEnd = this.time + 1.3
    this.shock(center)
  }

  /** Short glitch bands on the particle layer (09 §9.19, ≤ 250 ms). */
  glitchNow(seed = 1): void {
    if (this.motion !== 'full') return
    let x = seed * 9301 + 49297
    const rnd = (): number => {
      x = (x * 9301 + 49297) % 233280
      return x / 233280
    }
    const n = 3 + Math.floor(rnd() * 4)
    const h = Math.max(1, this.canvas.height)
    for (let i = 0; i < 6; i++) {
      if (i >= n) {
        this.glitch.set([0, 0, 0, 0], i * 4)
        continue
      }
      const y0 = rnd()
      const hh = (2 + rnd() * 12) / h
      const dx = ((rnd() < 0.5 ? -1 : 1) * (2 + rnd() * 6)) / Math.max(1, this.canvas.width)
      this.glitch.set([y0, y0 + hh, dx, 0.04], i * 4)
    }
    this.glitchUntil = this.time + 0.25
  }

  /** World point under a canvas pixel, on the plane through the camera target. */
  worldAt(xPx: number, yPx: number): Vec3 {
    const st = this.camera.state
    const w = this.canvas.clientWidth
    const h = this.canvas.clientHeight
    const wpp = this.camera.worldPerPixel()
    const v = this.camera.view
    const right: Vec3 = [v[0] ?? 1, v[4] ?? 0, v[8] ?? 0]
    const up: Vec3 = [v[1] ?? 0, v[5] ?? 1, v[9] ?? 0]
    const dx = (xPx - w / 2 - st.panX) * wpp
    const dy = -(yPx - h / 2 - st.panY) * wpp
    return [
      st.target[0] + right[0] * dx + up[0] * dy,
      st.target[1] + right[1] * dx + up[1] * dy,
      st.target[2] + right[2] * dx + up[2] * dy,
    ]
  }

  start(): void {
    if (this.running) return
    this.running = true
    const loop = (): void => {
      if (!this.running) return
      this.frame()
      this.raf = requestAnimationFrame(loop)
    }
    this.raf = requestAnimationFrame(loop)
  }

  stop(): void {
    this.running = false
    cancelAnimationFrame(this.raf)
    this.lastFrame = -1
  }

  stats(): FrameStats {
    return this.governor.stats()
  }

  /** The anatomy polish of this frame (16 §2.4–2.5): eased switches, the explosion's spring, the
   *  level of detail, the fallback on weak hardware; undefined when nothing of it shows. */
  private anatomyFrame(dt: number): AnatUniforms | undefined {
    const a = this.anatomy
    const t = this.time
    const instant = this.snap || this.motion === 'off'
    this.anatFade.set(a.on && this.auxLive ? 1 : 0, t, this.snap)
    const on = this.anatFade.at(t)
    // weak hardware (16 §2.4, test 20): the governor at its lowest two levels for 3 s in the anatomy
    const level = LEVELS.findIndex((l) => l.name === this.governor.current.name)
    const w = weakStep({ since: this.slowSince, weak: this.fallback }, a.on, level, t)
    this.slowSince = w.since
    if (w.weak && !this.fallback) {
      this.fallback = true
      this.onFallback?.()
    }
    this.secFade.set(a.on && a.section !== 'off' ? 1 : 0, t, instant)
    const sec = this.secFade.at(t)
    if (a.section !== 'off') this.plane = sectionPlane(a.section, a.sectionPos, a.box)
    // the explosion springs out and back (Full: a slight overshoot, Calm: none, Off: at once)
    const goal = a.on && a.explode ? 1 : 0
    ;[this.expX, this.expV] = explodeSpring(this.expX, this.expV, goal, dt, instant ? 'off' : this.motion)
    // the fine level: by the camera's distance against the start view (or forced)
    const home = this.layout?.home.distance ?? this.camera.state.distance
    const want = this.fallback
      ? 0
      : a.lod === 'near'
        ? 1
        : a.lod === 'far'
          ? 0
          : lodGoal(this.camera.state.distance, home, this.lodFade.target)
    this.lodFade.set(a.on ? want : 0, t, this.snap)
    const lod = this.lodFade.at(t)
    if (on <= 0.001 && sec <= 0.001 && Math.abs(this.expX) < 1e-4) return undefined
    const eye = this.camera.eye
    return {
      eye: [eye[0], eye[1], eye[2]],
      look: [a.rim * (this.fallback ? 0.5 : 1), a.furrows, lod, on],
      section: this.plane,
      sectionOn: [sec, 0.07],
      explode: this.expX,
      hoverRegion: a.hoverRegion,
      zoomGain: clamp(home / Math.max(1e-3, this.camera.state.distance), 1, 3),
    }
  }

  /** The anatomy's streams and recall pulses of this frame (16 §2.3), drawn after the points. */
  private drawStreams(an: AnatUniforms, dpr: number): void {
    if (this.look.ink || an.look[3] <= 0.01) return
    if (this.streams === null) {
      if (this.streamPaths.length === 0 && this.fires.length === 0) return
      this.streams = new Streams(this.gl)
    }
    const want = 8192
    if (this.streamBuf.length < want * STREAM_STRIDE) {
      this.streamBuf = new Float32Array(want * STREAM_STRIDE)
      this.streamTmp = new Float32Array(want * 4)
      this.streamPart = new Uint8Array(want)
    }
    const buf = this.streamBuf
    const tmp = this.streamTmp
    // streams run on the engine clock; Off shows them standing (no motion), Calm at half speed
    const st = this.motion === 'off' ? 0 : this.motion === 'calm' ? 0.5 : 1
    const n = streamPositions(this.streamPaths, this.time * st * this.speed, tmp, 18, this.streamPart)
    const on = an.look[3]
    let k = 0
    for (let i = 0; i < n; i++) {
      buf.set(
        [
          tmp[i * 4] ?? 0,
          tmp[i * 4 + 1] ?? 0,
          tmp[i * 4 + 2] ?? 0,
          (tmp[i * 4 + 3] ?? 0) * 0.55 * on,
          0,
          this.streamPart[i] ?? 8,
        ],
        k * STREAM_STRIDE,
      )
      k++
    }
    // recall pulses: a bright head with a short fading tail runs the route in about a second
    const q: FxV3 = [0, 0, 0]
    this.fires = this.fires.filter((f) => this.time - f.t0 < Math.max(0.6, f.len / 2.4) + 0.6)
    for (const f of this.fires) {
      const dur = Math.max(0.6, f.len / 2.4)
      const age = this.time - f.t0
      if (age < 0) continue
      const head = Math.min(1, age / dur) * f.len
      const fade = age > dur ? Math.max(0, 1 - (age - dur) / 0.6) : 1
      for (let j = 0; j < 24 && k < want; j++) {
        const s = head - j * 0.035
        if (s < 0) break
        polyAt(f.route, s, q)
        buf.set([q[0], q[1], q[2], 2.6 * Math.exp(-j / 7) * fade, 1, f.part], k * STREAM_STRIDE)
        k++
      }
      // the end lights up as the pulse arrives
      if (age > dur * 0.9 && k < want) {
        polyAt(f.route, f.len, q)
        buf.set([q[0], q[1], q[2], 4 * fade, 1, f.part], k * STREAM_STRIDE)
        k++
      }
    }
    const tc = this.textColor
    this.streams.draw(buf, k, {
      viewProj: this.camera.viewProj,
      time: this.time,
      sway: this.breathing ? MOTION[this.motion].sway : 0,
      swaySpeed: this.speed,
      dpr,
      explode: an.explode,
      section: an.section,
      sectionOn: an.sectionOn,
      stream: [tc[0] * 0.75, tc[1] * 0.85, tc[2]],
      fire: this.accent,
    })
  }

  /** One frame: fixed 1/120 s substeps (max 4 caught up), camera, points, post (09 §1.6). */
  frame(): void {
    const now = this.clock.now()
    const dt = this.lastFrame < 0 ? 1 / 60 : now - this.lastFrame
    this.lastFrame = now
    if (this.governor.onFrame(dt * 1000, now * 1000)) this.applyQuality()
    const h = 1 / 120
    this.acc = Math.min(this.acc + Math.max(0, dt), 4 * h)
    const gl = this.gl
    const dpr = window.devicePixelRatio || 1
    const q = this.governor.current
    const cw = Math.max(1, this.canvas.clientWidth)
    const ch = Math.max(1, this.canvas.clientHeight)
    const rw = Math.max(1, Math.round(cw * dpr * q.renderScale))
    const rh = Math.max(1, Math.round(ch * dpr * q.renderScale))
    if (this.canvas.width !== rw || this.canvas.height !== rh) {
      this.canvas.width = rw
      this.canvas.height = rh
    }
    // bloom never switches hard: it fades over 1.2 s, and its chain stays up while it fades out
    // light themes and a theme without glow draw no bloom (09 §1.9): its chain is not even made
    const bloomGoal = q.bloom && !this.look.ink && this.look.glow > 0 ? 1 : 0
    this.bloomNow += (bloomGoal - this.bloomNow) * (1 - Math.exp(-Math.max(0, Math.min(dt, 0.1)) / 0.4))
    if (this.snap) this.bloomNow = bloomGoal
    if (q.bloom) this.bloomMips = q.bloomMips
    const bloomLive = this.bloomNow > 0.01
    // a panel opening beside the canvas (inspector, search) changes its width: keep the picture where
    // it was on screen and let the pan spring it back to the centre instead of jumping
    const box = this.canvas.getBoundingClientRect()
    const centerX = box.left + box.width / 2
    if (this.snap) this.lastCenterX = null // a restored picture stands where its camera says
    if (this.lastCenterX !== null && Math.abs(centerX - this.lastCenterX) > 0.5) {
      if (this.motion !== 'off') this.camera.nudgePan(this.lastCenterX - centerX)
    }
    this.lastCenterX = centerX
    this.camera.inertia = this.motion === 'full' ? 1 : this.motion === 'calm' ? 0.5 : 0
    // Off: no camera flights either — every camera change lands at once (09 §8.5)
    this.camera.instant = this.motion === 'off'
    this.camera.panStiffness = this.motion === 'calm' ? 160 : 40
    // the Off swap lands before the camera update, so its frame draws the new form with the new camera
    if (this.pendingOff !== null && this.time + this.acc >= this.offSwapAt) {
      const { l, opt } = this.pendingOff
      this.pendingOff = null
      this.setLayout(l, { ...opt, offSwap: true })
    }
    const driven = this.cameraDriver?.(this.time + this.acc) ?? null
    if (driven !== null) this.camera.set(driven)
    this.camera.update(Math.min(dt, 1 / 20), now, cw, ch)

    const mo = MOTION[this.motion]
    const morphing = this.isMorphing()
    // Calm: particles follow the eased anchor closely, without overshoot (09 §8.5)
    const spring = morphing ? (this.motion === 'calm' ? SPRINGS.snap : SPRINGS.morph) : SPRINGS.hold
    const wpp = this.camera.worldPerPixel()
    const rows = Math.ceil(this.count / TEX_W)
    const breath =
      (this.breathing ? 1 + mo.breath * Math.sin((2 * Math.PI * this.time * this.speed) / 6) : 1) * this.beat
    this.breathNow = breath
    const vm = this.camera.view
    const viewDir: [number, number, number] = [vm[2] ?? 0, vm[6] ?? 0, vm[10] ?? 1]
    const fl = flowLevel(this.flow, this.motion) * this.flowScale
    const radius = this.layout?.radius ?? 1
    const flowCenter: [number, number, number] = this.layout?.home.target ?? [0, 0, 0]
    // Trails (D-116): eased in and out; they need tracers (a flow) and a picture that is drawn. With
    // trails fewer points travel (each leaves a long streak, so the many would fill the form with light)
    const trailGoal = trailsOn(this.trails, this.flow, this.motion) && fl > 0 && this.count > 0 ? 1 : 0
    this.trailNow += (trailGoal - this.trailNow) * (1 - Math.exp(-Math.max(0, Math.min(dt, 0.1)) / 0.25))
    if (this.snap) this.trailNow = trailGoal
    const trailLive = this.trailNow > 0.01 && fl > 0 && this.count > 0
    if (!trailLive) this.trailFresh = true
    // a few percent of the points are signals (the owner: "it should stay in the model": no fog of
    // moving points over the form); the rest hold it exactly as at rest
    const flowShare = flowShareOf(fl, this.layout?.dataCount ?? this.count)
    let steps = 0
    while (this.acc >= h - 1e-6 && steps < 4) {
      this.time += h
      this.acc -= h
      steps++
      if (this.count === 0) continue
      const u: SimUniforms = {
        time: this.time,
        morphT0: this.morphT0,
        k: spring.k,
        c: damping(spring),
        friction: 0.6,
        restAmp: 0.65 * wpp * SPRINGS.hold.k * mo.restScale * this.restScale,
        restFreq: 1.8,
        restTime: this.motion === 'calm' ? 0.03 : 0.05,
        morphAmp: mo.morphAmp,
        morphFreq: 0.9,
        morphTime: 0.25,
        curlSign: this.curlSign,
        mouse: this.motion === 'off' ? [0, 0, 0, 0] : this.mouse,
        mouseRadius: this.mouseRadius,
        shocks: this.shocks,
        shockParams: this.shockParams,
        shockCount: Math.min(8, this.shockNext),
        breath,
        springScale: this.springRamp(),
        omega: this.omegaNow(), // Calm: ≤ 140 ms stagger + ≈ 0.65 s flight < 900 ms
        mouseDir: viewDir,
        // a flowing picture flocks more in a morph: the swarm bends further on its way
        bow: this.motion === 'full' ? 0.14 + 0.1 * fl : 0,
        glow: this.motion === 'off' ? 0 : this.morphGlow,
        breathCenter: this.breathCenter,
        sway: this.breathing ? mo.sway : 0,
        swaySpeed: this.speed,
        // tracers: a share of the points travels a long way along the form, the rest hold it
        flowAmt: Math.min(1, fl * 1.4),
        flowShare,
        // a long, calm way: each signal goes somewhere and arrives
        flowLen: (0.5 + 0.5 * fl) * radius,
        flowSpeed: (0.15 + 0.35 * fl) * radius * this.speed,
        flowMode: this.flowMode,
        flowCenter,
      }
      this.sim.step(h, u, rows)
    }

    this.stepSizes(this.omegaNow())
    // DOF (09 §1.10): 3D only — aperture follows the field of view (2D uses 1.2°), so the dimension
    // morph fades it in and out; dropped from Q2 down (§1.15)
    const st3 = this.camera.state
    const deg = (st3.fovY * 180) / Math.PI
    const dofLevel = LEVELS.findIndex((l) => l.name === q.name) >= 3
    // no DOF while particles fly (they would blur into fog); it blends back in as the morph settles
    const settle = clamp((this.time - (this.morphEnd - 0.6)) / 0.5, 0, 1)
    // ink (light themes) has no DOF: its blur would carry colour without coverage onto the paper
    const apertureGoal =
      dofLevel && this.dof && !this.look.ink && !(this.fallback && this.anatomy.on)
        ? 0.6 * clamp((deg - 5) / 25, 0, 1) * settle
        : 0
    // the aperture eases (τ 0.15 s) instead of snapping shut when a morph starts (critic round 8: a
    // one-frame brightness step in the crown)
    this.apertureNow += (apertureGoal - this.apertureNow) * (1 - Math.exp(-Math.max(0, dt) / 0.15))
    // a settled picture has no aperture easing in (the start film's first frames were blurred, critic)
    if (this.snap) this.apertureNow = apertureGoal
    const aperture = this.apertureNow
    // tissue layer of the real anatomy (spec 16): drawn first, writes depth
    const ease = this.snap ? 1 : Math.min(1, Math.max(0, dt) * 4)
    this.tissueNow += (this.tissueAlpha - this.tissueNow) * ease
    this.mindNow += (this.mind - this.mindNow) * ease
    {
      const k = Math.max(0, dt) / 0.12
      if (this.searchOn > this.searchNow)
        this.searchNow = this.motion === 'calm' ? Math.min(this.searchOn, this.searchNow + k) : this.searchOn
      else if (this.searchOn < this.searchNow)
        this.searchNow = this.motion === 'off' ? 0 : Math.max(0, this.searchNow - k)
    }
    // scrubbing (09 §9.21): with a narrowed time window the dateless structure steps back, so the
    // entries left in the window carry the picture (critic: the crown stayed lit with 1 entry)
    // the structure steps back as far as the window leaves entries out: a window holding nearly all
    // keeps the brain as it is, a window with a handful leaves it at 25 % (critic round 6)
    const scrub = this.timeWindow[0] > -1e8 || this.timeWindow[1] < 1e8
    const share = scrub ? clamp(this.windowShare, 0, 1) : 1
    // Calm finishes its morph within 900 ms: the structure fades faster there
    // an S-curve from where it is to the new goal (450 ms, Calm 250 ms): an exponential ease takes its
    // biggest step in the first frame (critic round 8: −12 % crown in one frame at morph start)
    const goal = this.structure * (0.25 + 0.75 * share)
    if (this.snap) {
      this.structureNow = goal
      this.sGoal = goal
      this.sT0 = -1e9
      this.sFrom = goal
    }
    if (Math.abs(goal - this.sGoal) > 1e-4) {
      this.sFrom = this.structureNow
      this.sGoal = goal
      this.sT0 = this.time
    }
    const su = clamp((this.time - this.sT0) / (this.motion === 'calm' ? 0.25 : this.structureEase), 0, 1)
    this.structureNow = this.sFrom + (this.sGoal - this.sFrom) * su * su * (3 - 2 * su)
    const tissueOn = this.tissue !== null && this.tissueNow > 0.002
    // draw: the frame's targets are made here — only those a pass of this frame reads (spec 20 §3.3)
    this.post.prepare(rw, rh, {
      mips: bloomLive ? this.bloomMips : 0,
      dof: aperture > 0.01,
      depth: tissueOn,
      trail: trailLive,
    })
    this.post.beginScene()
    if (tissueOn)
      this.tissue?.draw({
        viewProj: this.camera.viewProj,
        view: this.camera.view,
        alpha: this.tissueNow,
        exposure: this.exposure * this.offFade(),
        breath,
        breathCenter: this.breathCenter,
      })
    this.post.rebind()
    this.outlineNow += (this.outlineAlpha - this.outlineNow) * (this.snap ? 1 : Math.min(1, dt * 4))
    if (!tissueOn)
      this.outline?.draw(
        this.camera.viewProj,
        this.camera.eye,
        this.breathCenter,
        breath,
        this.textColor,
        this.outlineNow,
        this.look.ink,
      )
    const anat = this.anatomyFrame(dt)
    if (this.count > 0 && this.layout !== null) {
      const nVis = this.layout.dataCount ?? this.count
      const st = this.camera.state
      // flat views (fov ≈ 1.2°) have no depth to stack light in: they get 1.5× the density opacity
      // (critic round 3: 2D Clusters far dimmer than 3D)
      const flat = st.fovY < 5 * (Math.PI / 180)
      const alpha0 = clamp(0.85 * Math.sqrt(20_000 / Math.max(1, nVis)) * (flat ? 1.5 : 1), 0.18, 0.85)
      const colorMix = clamp((this.time - this.colorMixT0) / 0.6, 0, 1)
      const pu: PointUniforms = {
        viewProj: this.camera.viewProj,
        viewport: [rw, rh],
        dpr: dpr * q.renderScale,
        baseSize: this.baseSizeNow(this.layout.baseSize) * this.look.size,
        stretch: mo.stretch,
        time: this.time,
        morphT0: this.morphT0,
        alpha0,
        focal: st.distance,
        twinkle: mo.twinkle * this.twinkleScale,
        flash: mo.flash * this.twinkleScale,
        colorMix,
        lessonPulse: this.motion === 'off' ? 0 : 1,
        timeWindow: this.tw,
        timeWindowPrev: this.twPrev,
        windowMix: clamp((this.time - this.twT0) / 0.12, 0, 1),
        windowMode: this.motion === 'full' ? 0 : this.motion === 'calm' ? 1 : 2,
        searchOn: this.searchNow,
        waveX: (this.waveX0 + 2400 * (this.time - this.waveT0)) * dpr * q.renderScale,
        waveOn: this.searchOn > 0 && this.motion === 'full' && this.time - this.waveT0 < 2 ? 1 : 0,
        sizeScale: this.sizeScale,
        hover: this.hover,
        selected: this.selected,
        selPop: this.selPop(),
        tissueOcc: tissueOn ? this.tissueNow : 0,
        mind: this.mindNow,
        // nodes keep their pixel size, so zooming out packs them tighter: structure dims with the
        // visible height (reference 9 units) to keep the density constant instead of burning out
        structure:
          this.structureNow *
          this.structureGate() *
          clamp(
            9 / Math.max(1e-3, this.camera.state.distance * 2 * Math.tan(this.camera.state.fovY / 2)),
            0.3,
            1,
          ),
        sizeMax: this.sizeMax,
        ink: this.look.ink ? 1 : 0,
        ...(anat !== undefined ? { anat } : {}),
        flowShare,
      }
      this.points.draw(
        this.count,
        {
          pos: this.sim.posTex,
          vel: this.sim.velTex,
          meta: this.sim.meta,
          tA: this.sim.targetA,
          tB: this.sim.targetB,
          palette: this.palette,
          highlight: this.highlight,
          tissueDepth: tissueOn ? this.post.depthTex : null,
          aux: this.auxLive ? this.aux : null,
        },
        pu,
      )
      if (trailLive) this.drawTrails(steps * h, pu)
      if (anat !== undefined) this.drawStreams(anat, dpr * q.renderScale)
      // ID pass for hover: every second frame while the pointer is over the canvas (09 §1.12)
      this.frameNo++
      if (this.picker.poll()) this.onPick?.(this.picker.result)
      if (this.pickAt !== null && this.frameNo % 2 === 0) {
        this.picker.pick(
          this.pickAt[0],
          this.pickAt[1],
          cw,
          ch,
          this.count,
          {
            pos: this.sim.posTex,
            vel: this.sim.velTex,
            meta: this.sim.meta,
            aux: this.auxLive ? this.aux : null,
          },
          pu,
        )
        this.post.rebind()
      } else if (this.pickAt === null && this.picker.result !== -1) {
        this.picker.result = -1
        this.onPick?.(-1)
      }
      // the ID target goes when the pointer has been away for a while
      this.pickIdle = this.pickAt === null ? this.pickIdle + 1 : 0
      if (this.pickIdle === PICK_HOLD_FRAMES) this.picker.release()
    }
    if (this.sceneLayer !== null) {
      this.post.rebind()
      this.sceneLayer({
        gl,
        viewProj: this.camera.viewProj,
        view: this.camera.view,
        eye: this.camera.eye,
        width: rw,
        height: rh,
        dpr: dpr * q.renderScale,
        time: this.time,
      })
    }
    // chromatic offset only during transitions (09 §3.5: 450–650 ms)
    const tm = (this.time - this.morphT0) * 1000
    const chroma = q.chroma && tm > 450 && tm < 650 ? mo.chroma * Math.sin((Math.PI * (tm - 450)) / 200) : 0
    const glitchOn = this.time < this.glitchUntil
    // auto exposure (09 §1.9, D-026): the mean cannot see burn-out with additive points, so the
    // controller follows the brightest 0.5 % of a fine bloom mip. Forms measure 0.20–0.35 there and stay
    // at 1; a locally dense form (Shells: 0.90) is brought down, at most to 0.6. τ = 1.2 s. It only ever
    // lowers the exposure, and not while a boot or morph is building the picture.
    const peak = this.post.peakLuminance
    // not during a search either: the lit hits are meant to stand out, and lowering the exposure for
    // them darkened the context to 13 % instead of the 35 % of D-036 (critic round 9)
    if (peak > 0 && this.peakTarget > 0 && !this.isMorphing() && this.searchNow < 0.01) {
      const want = clamp(this.peakTarget / peak, 0.6, 1)
      this.exposure += (want - this.exposure) * (1 - Math.exp(-Math.max(0, dt) / this.exposureTau))
    }
    // the trails' light in the bloom and the composite (none while they are off)
    this.post.trailGain = trailLive ? this.trailGain * Math.min(1, this.trailNow * 2) : 0
    this.post.trailSat = this.trailSat
    this.post.finish(
      {
        bloom: bloomLive,
        bloomIntensity:
          (this.motion === 'full' ? 0.32 : this.motion === 'calm' ? 0.22 : 0.15) *
          this.glow *
          this.bloomNow *
          this.look.glow,
        bloomRadius: 0.85,
        bloomMips: this.bloomMips,
        chroma,
        grain: q.grain && this.grain ? 0.015 * this.look.grain : 0,
        time: this.time,
        exposure: this.exposure * this.offFade(),
        aperture,
        focus: st3.distance,
        bg: this.bg,
        glitch: this.glitch,
        glitchCount: glitchOn ? 6 : 0,
        ink: this.look.ink,
        crt: this.crtNow(),
        // the AgX-like tone curve of the anatomy (16 §2.4): highlights roll off instead of burning out
        tone: anat?.look[3] ?? 0,
      },
      rw,
      rh,
    )
    if (this.overlayLayer !== null) {
      gl.bindFramebuffer(gl.FRAMEBUFFER, null)
      gl.viewport(0, 0, rw, rh)
      this.overlayLayer({
        gl,
        viewProj: this.camera.viewProj,
        view: this.camera.view,
        eye: this.camera.eye,
        width: rw,
        height: rh,
        dpr: dpr * q.renderScale,
        time: this.time,
      })
    }
    gl.flush()
    this.snap = false
    this.onFrame?.(this.time)
    for (const f of this.frameListeners) f()
    // a frame drawn while the window is hidden (a resize, an export) built the targets again: let go
    // of them once more after the same wait
    if (this.hidden) this.armPark()
  }

  /** Trails (D-116): fade the trail target by this frame's step, draw the tracers into it as streaks
   *  over their way since the last frame, and add it onto the picture (before the bloom). The camera's
   *  change this frame shortens the trails; a cut or a restored picture clears them. */
  private drawTrails(simDt: number, pu: PointUniforms): void {
    const vp = this.camera.viewProj
    let diff = 0
    let big = 1e-6
    for (let i = 0; i < 16; i++) {
      diff = Math.max(diff, Math.abs((vp[i] ?? 0) - (this.lastViewProj[i] ?? 0)))
      big = Math.max(big, Math.abs(vp[i] ?? 0))
    }
    this.lastViewProj.set(vp)
    const camMove = this.trailFresh || this.snap ? 1 : diff / big
    this.trailFresh = false
    const keep = trailKeep(simDt, this.trailTau * this.trailNow, camMove)
    const size = this.post.trailSize
    if (size === null || !this.post.beginTrail(keep)) return
    // the trail target is half the picture's size: the same streaks at half the scale (their heads
    // stay sharp: every point, tracers too, is drawn at full size in the picture itself)
    const k = size[0] / Math.max(1, pu.viewport[0])
    this.points.draw(
      this.count,
      {
        pos: this.sim.posTex,
        vel: this.sim.velTex,
        meta: this.sim.meta,
        tA: this.sim.targetA,
        tB: this.sim.targetB,
        palette: this.palette,
        highlight: this.highlight,
        // the tissue's depth is full size: the half-size trail pass does not test against it
        tissueDepth: null,
        aux: this.auxLive ? this.aux : null,
      },
      {
        ...pu,
        viewport: size,
        dpr: pu.dpr * k,
        tissueOcc: 0,
        tracer: 2,
        trailDt: simDt,
        trailFloor: 1 - keep,
      },
    )
    this.post.rebind()
  }

  /** CRT post effects of this frame (14 §4.2), gated by the motion mode */
  crtNow(): [number, number, number, number] {
    return crtFor(this.look, this.motion)
  }

  // ---------- hidden window (spec 20 §2, §3.3) ----------
  private pickIdle = 0
  private hidden = false
  private parkTimer = 0
  /** true while the targets are released (tests and `memory()`) */
  parked = false
  /** called when the engine parks, so the view can let go of its own helpers (the layout worker) */
  onPark: (() => void) | null = null

  /** The window is hidden (minimised, covered, screen off) or back. Hidden: the loop stands at once;
   *  after 5 s every post-effect target, the ID target and the canvas's own buffer are released (the
   *  particle state stays, so nothing has to be computed again). Back: one frame is drawn before this
   *  returns — its `prepare` builds the targets again — and the loop runs on. */
  setHidden(hidden: boolean): void {
    if (hidden === this.hidden) return
    this.hidden = hidden
    if (hidden) {
      this.resume = this.running
      this.stop()
      this.armPark()
      return
    }
    window.clearTimeout(this.parkTimer)
    if (this.parked) {
      this.parked = false
      // film and tests drive the frames themselves (virtual clock): they draw the first one
      if (this.vt < 0) this.frame()
    }
    if (this.resume) this.start()
  }

  private resume = false

  private armPark(): void {
    window.clearTimeout(this.parkTimer)
    this.parkTimer = window.setTimeout(() => {
      if (this.hidden) this.park()
    }, PARK_AFTER_MS)
  }

  /** The system is short of memory (spec 20 §3.6). "warn": give back what one frame can build again
   *  (post-effect targets, the ID target). "critical": the same, and one quality level lower for as
   *  long as it lasts — it comes back by itself. Nothing else changes: no effect is switched off. */
  memoryPressure(level: 'normal' | 'warn' | 'critical'): void {
    this.governor.pressureDrop = level === 'critical' ? 1 : 0
    if (level === 'normal') return
    this.post.release()
    this.picker.release()
    this.pickIdle = PICK_HOLD_FRAMES
  }

  /** Release what only a visible picture needs. The next `frame()` builds it again. */
  park(): void {
    this.post.release()
    this.picker.release()
    this.pickIdle = PICK_HOLD_FRAMES
    // the canvas's drawing buffer too: WebKit keeps up to three surfaces of the canvas's size for it
    this.canvas.width = 1
    this.canvas.height = 1
    this.parked = true
    this.onPark?.()
  }

  /** What the engine holds, in bytes (spec 20 §4: counted, not guessed). `gpu` are textures of this
   *  context; `cpu` are the typed arrays the engine keeps between frames. The canvas's own buffers
   *  (WebKit: up to three surfaces of `canvas` bytes) and the layout are the browser's and the view's. */
  memory(): {
    gpu: Record<string, number>
    cpu: Record<string, number>
    canvas: number
    gpuTotal: number
    cpuTotal: number
  } {
    const gpu: Record<string, number> = {
      ...this.post.bytes(),
      'particle state (6 × rgba32f + rgba32ui)': this.sim.bytes(),
      'search highlight r8': texBytes(this.highlight),
      'palette rgba8': texBytes(this.palette),
    }
    if (this.aux !== null) gpu['anatomy node bytes rgba8'] = texBytes(this.aux)
    if (this.streams !== null) gpu['anatomy streams'] = this.streams.bytes()
    const pick = this.picker.bytes()
    if (pick > 0) gpu['id target r32ui + depth'] = pick
    const cpu: Record<string, number> = {
      'meta (read at every layout, re-uploaded per frame while sizes morph)': this.meta.byteLength,
      'sizes on screen (start of the next size morph)': this.sizeShown.byteLength,
      'size morph (from, to, delay, changed; freed when it ends)':
        this.sizeFrom.byteLength +
        this.sizeTo.byteLength +
        this.sizeDelay.byteLength +
        this.sizeChanged.byteLength,
    }
    const sum = (r: Record<string, number>): number => Object.values(r).reduce((a, b) => a + b, 0)
    return {
      gpu,
      cpu,
      canvas: this.canvas.width * this.canvas.height * 4,
      gpuTotal: sum(gpu),
      cpuTotal: sum(cpu),
    }
  }

  private applyQuality(): void {
    // particle budget changes are handled by the LOD layer (stage 2.5); here only post settings change,
    // which `frame()` reads from the governor each frame.
  }

  private vt = -1

  /** Film and test mode (09 §11, §12): stop the rAF loop, switch to a virtual clock and render one
   *  frame exactly `dt` seconds later. Deterministic regardless of how long a capture takes. */
  step(dt: number): void {
    if (this.vt < 0) {
      this.stop()
      this.vt = this.clock.now()
      this.clock = { now: () => this.vt }
    }
    // film runs at the top level (09 §11): a virtual clock at 30 fps must not read as a slow machine
    this.governor.fixed = 5
    this.vt += dt
    this.frame()
  }

  /** Render one frame and hand back the canvas as PNG (lens → Export picture). */
  snapshot(): Promise<Blob | null> {
    this.frame()
    return new Promise((resolve) => {
      this.canvas.toBlob(resolve, 'image/png')
    })
  }

  get simTime(): number {
    return this.time
  }

  /** A window opened again (spec 20 §3.1) goes on where the last one stopped: the engine's clock —
   *  and with it the breathing and every other idle motion — starts at `time` instead of zero. Only
   *  before the first layout; later the clock is not touched. */
  resumeAt(time: number): void {
    if (this.layout === null && Number.isFinite(time) && time >= 0) this.time = time
  }

  /** Where every particle is right now (x, y, z, alpha), read back from the GPU in one synchronous
   *  read: for the picture a closing window saves. Null before a layout and while a morph runs (a
   *  flight caught halfway is no picture to come back to: the next window starts at the targets). */
  positions(): Float32Array | null {
    if (this.layout === null || this.isMorphing()) return null
    return this.sim.readState().pos.subarray(0, this.count * 4)
  }

  /** Positions and velocities of every particle now (one synchronous read; the start film's act E
   *  morphs on from them). Null before a layout and while a morph runs. */
  state(): { pos: Float32Array; vel: Float32Array } | null {
    if (this.layout === null || this.isMorphing()) return null
    const s = this.sim.readState()
    return { pos: s.pos.subarray(0, this.count * 4), vel: s.vel.subarray(0, this.count * 4) }
  }

  /** Puts the particles where a saved picture had them, at rest. Call after an instant `setLayout`. */
  place(positions: Float32Array): void {
    const n = this.count * 4
    if (positions.length < n) return
    this.sim.writeState(positions.subarray(0, n), new Float32Array(n))
  }

  private snap = false

  /** The next frame shows every eased value (structure, tissue, bloom, aperture) at its goal instead
   *  of easing there from its start value, and takes the canvas box as it is (no slide from where the
   *  box was before): a restored picture stands at once. */
  settle(): void {
    this.snap = true
  }

  private resizeObs: ResizeObserver

  /** Draw again (no time passes) when the canvas box no longer matches what was last drawn. */
  redrawIfResized(): void {
    const dpr = window.devicePixelRatio || 1
    const q = this.governor.current
    const rw = Math.max(1, Math.round(Math.max(1, this.canvas.clientWidth) * dpr * q.renderScale))
    const rh = Math.max(1, Math.round(Math.max(1, this.canvas.clientHeight) * dpr * q.renderScale))
    if (this.canvas.width !== rw || this.canvas.height !== rh) this.frame()
  }

  dispose(): void {
    this.resizeObs.disconnect()
    this.stop()
    window.clearTimeout(this.parkTimer)
    // every GPU object goes now, not when the collector finds the context: a remount on the same
    // canvas gets the same context back and would otherwise sit on top of the old engine's textures
    const gl = this.gl
    this.post.dispose()
    this.picker.dispose()
    this.points.dispose()
    this.sim.dispose()
    gl.deleteTexture(this.palette.tex)
    gl.deleteTexture(this.highlight.tex)
    if (this.aux !== null) gl.deleteTexture(this.aux.tex)
    this.streams?.dispose()
    // a canvas that left the document takes its context with it at once (one context at any time)
    const canvas = this.canvas
    window.setTimeout(() => {
      if (!canvas.isConnected) releaseContext(gl)
    }, 0)
  }
}

/** Per-particle morph delay in seconds: rank by distance to the cause, (rank/N)^0.8 · 350 ms + jitter. */
export function staggerDelays(l: Layout, n: number, cause: Vec3, reverse: boolean): Float32Array {
  // rank by distance without sorting: a 4,096-bucket histogram of the squared distance gives each
  // point its rank to within one bucket in O(n) (a comparator sort of 77k points cost a visible frame)
  const d = new Float32Array(n)
  let lo = Infinity
  let hi = -Infinity
  for (let i = 0; i < n; i++) {
    const o = i * 4
    const dx = (l.target[o] ?? 0) - cause[0]
    const dy = (l.target[o + 1] ?? 0) - cause[1]
    const dz = (l.target[o + 2] ?? 0) - cause[2]
    const v = dx * dx + dy * dy + dz * dz
    d[i] = v
    if (v < lo) lo = v
    if (v > hi) hi = v
  }
  const B = 4096
  const scale = hi > lo ? (B - 1) / (hi - lo) : 0
  const hist = new Uint32Array(B + 1)
  for (let i = 0; i < n; i++) {
    const b = Math.floor(((d[i] ?? 0) - lo) * scale) + 1
    hist[b] = (hist[b] ?? 0) + 1
  }
  for (let b = 1; b <= B; b++) hist[b] = (hist[b] ?? 0) + (hist[b - 1] ?? 0)
  const out = new Float32Array(n)
  for (let i = 0; i < n; i++) {
    const r = hist[Math.floor(((d[i] ?? 0) - lo) * scale)] ?? 0 // points in nearer buckets
    const rank = reverse ? n - 1 - r : r
    const base = 0.35 * Math.pow(rank / Math.max(1, n), 0.8)
    const jitter = (hash01(i) - 0.5) * 0.08
    out[i] = clamp(base + jitter, 0, 0.35)
  }
  return out
}

export function hash01(x: number): number {
  let h = x >>> 0
  h ^= h >>> 16
  h = Math.imul(h, 0x7feb352d)
  h ^= h >>> 15
  h = Math.imul(h, 0x846ca68b)
  h ^= h >>> 16
  return (h & 0x00ffffff) / 16777216
}
