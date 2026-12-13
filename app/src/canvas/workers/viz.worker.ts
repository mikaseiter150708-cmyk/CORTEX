// Viz store and layout worker (09 §1.3–1.4): holds the columns of all objects and computes forms.
// Results go back as transferred typed arrays; requests carry a version and the latest one wins.
import { parseSnapshot, type Columns, type VizMeta } from '../data/columns'
import { anatomy, cordPoint, cordRadius, hash01, sampleCrown } from '../layouts/anatomy'
import { formFlowPaths } from '../layouts/flowPaths'
import {
  PART,
  auxBytes,
  lobeOf,
  nerveName,
  regionCode,
  type StreamPath,
  type V3 as FxV3,
} from '../layouts/anatomyFx'
import { atlasMeta, loadSamples, parseSamples, type AtlasSamples } from '../layouts/atlas'
import { brainMesh } from '../layouts/brainMesh'
import { grid } from '../layouts/grid'
import {
  clusters,
  folders,
  ribbon,
  setFieldColumn,
  setLargest,
  shells,
  spheres,
  wheel,
  type Anchor,
  type GroupBy,
} from '../layouts/forms'
import { LAYER, NONE16 } from '../data/columns'
import { NATIVE_3D } from './native3d'
import { joinFields, rangeLayout, type FieldColumn } from '../range/layouts'
import { fieldColor, isRange, type RangeName, type RangeOverlay, type RangeParams } from '../range/names'
import { labLayout } from '../lab/layouts'
import { isLab, type LabName, type LabOverlay, type LabParams } from '../lab/names'
import { answerB } from '../answers/answersB'
import { isAnswerB, type AnswerBName, type AnswerBParams, type AnswerOverlay } from '../answers/names'
import { answerA, isAnswerA, NEEDS_DAYS, type AnswerA } from '../answers'
import { loadDays, loadReturns, type ApiAccess } from '../answers/data'
import type { ReturnsTopics } from '../answers/common'
import { knowledgeColor, weakestGroup } from '../../learn/cards'
import { loadKnowledge } from '../../learn/knowledge'

export type ColorBy =
  'default' | 'none' | 'space' | 'folder' | 'kind' | 'speaker' | 'age' | 'field' | 'knowledge'

export type FormName =
  | 'anatomy'
  | 'grid'
  | 'ribbon'
  | 'wheel'
  | 'spheres'
  | 'shells'
  | 'clusters'
  | 'folders'
  | AnswerA
  | AnswerBName
  | RangeName
  | LabName

export type WorkerRequest =
  | { type: 'load'; buf: ArrayBuffer }
  | { type: 'mesh' }
  /** the start film's template brain (spec 21 §0.2): atlas shape only, no record data at all */
  | { type: 'template' }
  | {
      type: 'layout'
      id: number
      form: FormName
      aspect: number
      order: 'oldest' | 'newest' | 'size'
      groupBy: GroupBy
      colorBy: ColorBy
      dims: 2 | 3
      largest: number
      /** stored group → anatomical unit (`space:spc_…` → "Frontal lobe · left"), spec 16 test 13 */
      assign?: Record<string, string>
      /** FORM "Anatomy ↔ Layout" (08 §5.16): 1 = the form's own layout, 0 = the brain */
      blend?: number
      /** GROUPS "Hide unsorted": entries in no space and no project are hidden */
      hideUnsorted?: boolean
      /** the Range views (spec 19) and Clusters by field: what the page read for them (range/store.ts) */
      range?: RangeParams
      /** the phase-8 views (lab/store.ts) */
      lab?: LabParams
      /** the views 6.10–6.17: now, Quiet's X and the read routes they need (answers/store.ts) */
      answer?: AnswerBParams
      /** ANSWERS 6.1–6.9: "now" in ms (default the worker's clock) and where the service is (09 §6) */
      now?: number
      api?: ApiAccess | null
      around?: 'hour' | 'weekday' | 'month'
      /** particles the engine can hold: the anatomy's section nodes fill what is left (phase 6) */
      capacity?: number
    }

/** What the anatomy's polish needs beside the particles (spec 16 §2.3–2.5, phase 6). */
export interface AnatomyFxInfo {
  /** stream paths along the cord and the nerve branches, old end first (time runs along them) */
  streams: StreamPath[]
  /** the atlas → page fit (the path net of boot/brain_paths.bin is put into the page with it) */
  fit: { s: number; from: FxV3; to: FxV3 }
  /** the brain's box in the page (the cut plane moves across it) */
  box: { min: FxV3; max: FxV3 }
  /** the crown's centre */
  center: FxV3
}

export type WorkerResponse =
  | {
      type: 'loaded'
      meta: VizMeta
      ms: number
      counts: { layer: Record<number, number> }
      /** records per space in `meta.spaces` order, the last one "Not in a space" (the lens footer reads
       *  the same columns the views count, D-061) */
      spaces: number[]
      refs: Float64Array
      layers: Uint8Array
      t: Float32Array
      source: Uint8Array
      seal: Uint8Array
    }
  | {
      type: 'layout'
      id: number
      form: FormName
      ms: number
      target: Float32Array
      color: Uint8Array
      size: Float32Array
      group: Uint32Array
      flags: Uint16Array
      anchors: Anchor[]
      sentence: Record<string, number | string>
      center: [number, number, number]
      /** anatomy: the assignment used, `[group_kind, group_id, unit]` */
      assignments?: [string, string, string][]
      /** lines, boxes and marks of a Range view (range/RangeLines.tsx) */
      rangeOverlay?: RangeOverlay
      /** lines and marks of an answer view (answers/AnswerLines.tsx) */
      overlay?: AnswerOverlay
      /** threads, branches, lines and marks of a phase-8 view (lab/LabLines.tsx) */
      labOverlay?: LabOverlay
      /** anatomy: 4 bytes per particle for the shader (normal, part, furrow depth, region) */
      aux?: Uint8Array
      /** anatomy: per original, the region whose label counts it (D-119) */
      entryGroup?: Uint32Array
      /** anatomy: streams, fit and box of the polish */
      anatomyFx?: AnatomyFxInfo
      /** anatomy: flow paths (engine/sim/paths.ts) — per particle (path + 1, arc length), the paths */
      flowP?: Float32Array
      paths?: Float32Array
    }
  | { type: 'mesh'; positions: Float32Array; normals: Float32Array; indices: Uint32Array; ms: number }
  | {
      type: 'template'
      ms: number
      target: Float32Array
      color: Uint8Array
      size: Float32Array
      group: Uint32Array
      flags: Uint16Array
      /** structure nodes of the brain (cortex, cerebellum); the stem and cord follow them */
      brainCount: number
      /** template node t is the anatomy's structure node t · stride (the film's brain is a subset) */
      stride: number
      center: [number, number, number]
      radius: number
      /** the atlas → page fit (scale, atlas centre, page centre), for the film's brain paths */
      fit: { s: number; from: [number, number, number]; to: [number, number, number] }
    }
  | { type: 'error'; message: string }

let store: { meta: VizMeta; cols: Columns } | null = null
const crownCache = new Map<number, Float32Array>()

function post(msg: WorkerResponse, transfer: Transferable[] = []): void {
  ;(self as unknown as Worker).postMessage(msg, transfer)
}

// the atlas slots (spec 16): loaded once; the stylised crown stays as the fallback if they cannot load
let atlas: AtlasSamples | null = null
const atlasReady = loadSamples()
  .then((b) => {
    atlas = parseSamples(b)
  })
  .catch(() => undefined)

// what the ANSWERS 6.1–6.9 read from the service, per loaded record (answers/data.ts)
let answerDays: Int32Array | null = null
let answerReturns: ReturnsTopics | null = null
let answerLoad: Promise<void> | null = null

// Learn's forgetting map (spec/15 A6): recall per point, read again after 20 s
let knowledge: Float32Array | null = null
let knowledgeAt = 0

function answersReady(req: WorkerRequest): Promise<void> | null {
  if (
    req.type === 'layout' &&
    req.colorBy === 'knowledge' &&
    store !== null &&
    Date.now() - knowledgeAt > 20_000
  ) {
    const cols = store.cols
    knowledgeAt = Date.now()
    return loadKnowledge(req.api ?? { url: '', token: null }, cols).then((k) => {
      if (store?.cols === cols) knowledge = k ?? new Float32Array(0)
    })
  }
  if (req.type !== 'layout' || !isAnswerA(req.form) || store === null) return null
  const needDays = NEEDS_DAYS.includes(req.form) && answerDays === null
  const needReturns = req.form === 'returns' && answerReturns === null
  if (!needDays && !needReturns) return null
  if (answerLoad !== null) return answerLoad
  const api = req.api ?? { url: '', token: null }
  const cols = store.cols
  answerLoad = Promise.all([
    needDays ? loadDays(api, cols) : Promise.resolve(answerDays),
    needReturns ? loadReturns(api, cols) : Promise.resolve(answerReturns),
  ]).then(([d, r]) => {
    if (store?.cols !== cols) return
    // what could not be read counts as read: the views fall back (UTC days, projects as topics)
    answerDays = d ?? new Int32Array(0)
    answerReturns = r ?? { source: 'none', topics: [] }
    answerLoad = null
  })
  return answerLoad
}

function onMessage(e: MessageEvent<WorkerRequest>): void {
  const wait = answersReady(e.data)
  if (wait !== null) {
    void wait.then(() => {
      onMessage(e)
    })
    return
  }
  // layouts and the template wait for the atlas (a few ms after start); everything else runs at once
  if ((e.data.type === 'layout' || e.data.type === 'template') && atlas === null) {
    const ev = e
    void atlasReady.then(() => {
      handle(ev)
    })
    return
  }
  handle(e)
}
self.onmessage = onMessage

function handle(e: MessageEvent<WorkerRequest>): void {
  const req = e.data
  try {
    if (req.type === 'load') {
      const t0 = performance.now()
      store = parseSnapshot(req.buf)
      brainCache = null // new data, new brain layout for the blend
      fieldColumn = null // and the field column is joined again
      answerDays = null
      answerReturns = null
      answerLoad = null
      const layer: Record<number, number> = {}
      for (let i = 0; i < store.cols.n; i++) {
        const l = store.cols.layer[i] ?? 0
        layer[l] = (layer[l] ?? 0) + 1
      }
      // ids for hover/selection go to the main thread once (numbers only, never text)
      const spaces = new Array<number>(store.meta.spaces.length + 1).fill(0)
      for (let i = 0; i < store.cols.n; i++) {
        if (store.cols.layer[i] !== LAYER.record) continue
        const sp = store.cols.space[i] ?? NONE16
        const k = sp < store.meta.spaces.length ? sp : store.meta.spaces.length
        spaces[k] = (spaces[k] ?? 0) + 1
      }
      const refs = store.cols.ref.slice()
      const layers = store.cols.layer.slice()
      const tt = store.cols.t.slice()
      const source = store.cols.source.slice()
      const seal = store.cols.seal.slice()
      post(
        {
          type: 'loaded',
          meta: store.meta,
          ms: performance.now() - t0,
          counts: { layer },
          spaces,
          refs,
          layers,
          t: tt,
          source,
          seal,
        },
        [refs.buffer, layers.buffer, tt.buffer, source.buffer, seal.buffer],
      )
      return
    }
    if (req.type === 'mesh') {
      const t0 = performance.now()
      const m = brainMesh()
      post({ type: 'mesh', ...m, ms: performance.now() - t0 }, [
        m.positions.buffer,
        m.normals.buffer,
        m.indices.buffer,
      ])
      return
    }
    if (req.type === 'template') {
      const t0 = performance.now()
      const t = templateBrain()
      if (t === null) throw new Error('the anatomy atlas could not be loaded')
      post({ type: 'template', ms: performance.now() - t0, ...t }, [
        t.target.buffer,
        t.color.buffer,
        t.size.buffer,
        t.group.buffer,
        t.flags.buffer,
      ])
      return
    }
    if (store === null) throw new Error('no data loaded')
    const t0 = performance.now()
    const r = computeForm(store.cols, store.meta, req)
    post(
      {
        type: 'layout',
        id: req.id,
        form: req.form,
        ms: performance.now() - t0,
        target: r.target,
        color: r.color,
        size: r.size,
        group: r.group,
        flags: r.flags,
        anchors: r.anchors,
        sentence: r.sentence,
        ...(r.assignments !== undefined ? { assignments: r.assignments } : {}),
        ...(r.rangeOverlay !== undefined ? { rangeOverlay: r.rangeOverlay } : {}),
        ...(r.overlay !== undefined ? { overlay: r.overlay } : {}),
        ...(r.labOverlay !== undefined ? { labOverlay: r.labOverlay } : {}),
        ...(r.aux !== undefined ? { aux: r.aux } : {}),
        ...(r.entryGroup !== undefined ? { entryGroup: r.entryGroup } : {}),
        ...(r.anatomyFx !== undefined ? { anatomyFx: r.anatomyFx } : {}),
        ...(r.flowP !== undefined && r.paths !== undefined ? { flowP: r.flowP, paths: r.paths } : {}),
        center: r.center,
      },
      [
        r.target.buffer,
        r.color.buffer,
        r.size.buffer,
        r.group.buffer,
        r.flags.buffer,
        ...(r.aux !== undefined ? [r.aux.buffer] : []),
        ...(r.entryGroup !== undefined ? [r.entryGroup.buffer] : []),
        ...(r.flowP !== undefined && r.paths !== undefined ? [r.flowP.buffer, r.paths.buffer] : []),
      ],
    )
  } catch (err) {
    post({ type: 'error', message: err instanceof Error ? err.message : 'worker failed' })
  }
}

interface Computed {
  target: Float32Array
  color: Uint8Array
  size: Float32Array
  group: Uint32Array
  flags: Uint16Array
  anchors: Anchor[]
  sentence: Record<string, number | string>
  center: [number, number, number]
  assignments?: [string, string, string][]
  rangeOverlay?: RangeOverlay
  overlay?: AnswerOverlay
  labOverlay?: LabOverlay
  branches?: {
    g: number
    u: number
    kind: 'arm' | 'leg' | 'trunk'
    segs: { a: FxV3; b: FxV3; depth: number }[]
  }[]
  aux?: Uint8Array
  anatomyFx?: AnatomyFxInfo
  flowP?: Float32Array
  paths?: Float32Array
  entryGroup?: Uint32Array
}

/** The field column joined from the last `records.bin` (kept for Clusters by field and the colour). */
let fieldColumn: FieldColumn | null = null

function computeForm(
  cols: Columns,
  meta: VizMeta,
  req: Extract<WorkerRequest, { type: 'layout' }>,
): Computed {
  setLargest(req.largest)
  if (req.range !== undefined && req.range.bin !== null) {
    fieldColumn = joinFields(cols, req.range.bin)
    setFieldColumn(fieldColumn.field, req.range.names)
  }
  let r: Computed
  if (req.form === 'anatomy') {
    let crownN = 0
    for (let i = 0; i < cols.n; i++) if (cols.layer[i] !== 0) crownN++
    // crown size steps ×1.5 so new objects rarely force a resample (09 §5.1.2)
    let m = 64
    while (m < Math.ceil(crownN * 1.15)) m = Math.ceil(m * 1.5)
    let samples = crownCache.get(m)
    if (samples === undefined) {
      samples = sampleCrown(m)
      crownCache.set(m, samples)
    }
    // the original layout (stem, cord, a branch per source); only the brain is the real atlas brain, as
    // nodes in the old brain's place (owner, 2026-12-03: "ganz am anfang war es am besten, nur das Gehirn
    // sollte realistischer aussehen"; D-033)
    const crown = atlasCrown() ?? samples
    const a = anatomy(cols, meta, crown, req.order)
    r = { ...a, center: a.crownCenter }
  } else if (isRange(req.form) && req.range !== undefined) {
    const fc = fieldColumn ?? joinFields(cols, null)
    const f = rangeLayout(req.form, cols, meta, req.range, fc, req.dims)
    const { overlay, ...rest } = f
    r = { ...rest, flags: new Uint16Array(cols.n), center: [0, 0, 0], rangeOverlay: overlay }
  } else if (isLab(req.form) && req.lab !== undefined) {
    const { overlay, ...rest } = labLayout(req.form, cols, meta, req.lab)
    r = { ...rest, flags: new Uint16Array(cols.n), center: [0, 0, 0], labOverlay: overlay }
  } else if (isAnswerB(req.form)) {
    const p = req.answer ?? { now: Date.now(), quietDays: 30, extra: null }
    const f = answerB(req.form, cols, meta, req.groupBy, req.dims, p)
    r = { ...f, flags: new Uint16Array(cols.n), center: [0, 0, 0] }
  } else if (isAnswerA(req.form)) {
    const f = answerA(req.form, cols, meta, {
      dims: req.dims,
      groupBy: req.groupBy,
      now: req.now ?? Date.now(),
      localDay: answerDays !== null && answerDays.length === cols.n ? answerDays : null,
      returns: answerReturns,
      largest: req.largest,
      around: req.around ?? 'hour',
    })
    r = { ...f, flags: new Uint16Array(cols.n), center: [0, 0, 0] }
  } else {
    const threeD = req.dims === 3
    const f =
      req.form === 'grid'
        ? { ...grid(cols, req.aspect, req.order, req.dims === 3), anchors: [] }
        : req.form === 'ribbon'
          ? ribbon(cols, meta, req.groupBy)
          : req.form === 'wheel'
            ? wheel(cols, meta, req.groupBy)
            : req.form === 'spheres'
              ? spheres(cols, meta, req.groupBy)
              : req.form === 'shells'
                ? shells(cols, meta, req.groupBy)
                : req.form === 'clusters'
                  ? clusters(cols, meta, req.groupBy, threeD)
                  : folders(cols, meta, req.groupBy)
    r = { ...f, flags: new Uint16Array(cols.n), center: [0, 0, 0] }
  }
  applyDims(r, req.form, req.dims)
  recolor(cols, r, req.colorBy)
  const blend = req.form === 'anatomy' ? 1 : Math.min(1, Math.max(0, req.blend ?? 1))
  if (blend < 0.999) blendWithBrain(cols, meta, r, blend, req.order)
  if (req.hideUnsorted === true)
    for (let i = 0; i < cols.n; i++)
      if (cols.layer[i] === LAYER.record && cols.space[i] === NONE16 && cols.project[i] === NONE16)
        r.target[i * 4 + 3] = 0
  // the form's ways for the Flow (D-115): signals travel on the form, never over it
  if (req.form !== 'anatomy') {
    const fp = formFlowPaths(req.form, r.target, r.group, cols.n)
    if (fp !== null) r = { ...r, flowP: fp.flowP, paths: fp.paths }
  }
  return withStructure(r, cols.n, req.form, req.colorBy === 'knowledge', req.capacity)
}

let brainCache: { order: string; target: Float32Array } | null = null
/** "Anatomy ↔ Layout": the form's positions pulled towards the brain by (1 − blend). */
function blendWithBrain(
  cols: Columns,
  meta: VizMeta,
  r: Computed,
  blend: number,
  order: 'oldest' | 'newest' | 'size',
): void {
  if (brainCache === null || brainCache.order !== order) {
    const crown = atlasCrown() ?? sampleCrown(4096)
    brainCache = { order, target: anatomy(cols, meta, crown, order).target }
  }
  const a = brainCache.target
  const t = r.target
  for (let i = 0; i < cols.n * 4; i++) t[i] = (a[i] ?? 0) + ((t[i] ?? 0) - (a[i] ?? 0)) * blend
}

// ---------- the real brain in the old brain's place ----------
let brainFit: { s: number; from: [number, number, number]; to: [number, number, number] } | null = null

/** Uniform scale and offset that put the atlas cortex where the stylised brain was (same length front
 *  to back, same centre), so stem, cord and branches of the original layout still meet it. */
function fitBrain(): typeof brainFit {
  const a = atlas
  if (a === null) return null
  if (brainFit !== null) return brainFit
  const old = sampleCrown(4096)
  const lo = [Infinity, Infinity, Infinity]
  const hi = [-Infinity, -Infinity, -Infinity]
  for (let i = 0; i < old.length / 4; i++)
    for (let k = 0; k < 3; k++) {
      const v = old[i * 4 + k] ?? 0
      lo[k] = Math.min(lo[k] ?? 0, v)
      hi[k] = Math.max(hi[k] ?? 0, v)
    }
  const cx = atlasMeta.samples.sets.find((x) => x.group === 'cortex')
  if (cx === undefined) return null
  const alo = [Infinity, Infinity, Infinity]
  const ahi = [-Infinity, -Infinity, -Infinity]
  for (let s = cx.start; s < cx.start + cx.count; s++)
    for (let k = 0; k < 3; k++) {
      const v = a.positions[s * 3 + k] ?? 0
      alo[k] = Math.min(alo[k] ?? 0, v)
      ahi[k] = Math.max(ahi[k] ?? 0, v)
    }
  const sc = ((hi[0] ?? 1) - (lo[0] ?? 0)) / Math.max(1e-6, (ahi[0] ?? 1) - (alo[0] ?? 0))
  const mid = (l: number[], h: number[]): [number, number, number] => [
    ((l[0] ?? 0) + (h[0] ?? 0)) / 2,
    ((l[1] ?? 0) + (h[1] ?? 0)) / 2,
    ((l[2] ?? 0) + (h[2] ?? 0)) / 2,
  ]
  brainFit = { s: sc, from: mid(alo, ahi), to: mid(lo, hi) }
  return brainFit
}

function toOld(s: number, out: Float32Array, o: number): void {
  const f = fitBrain()
  const a = atlas
  if (f === null || a === null) return
  out[o] = f.to[0] + ((a.positions[s * 3] ?? 0) - f.from[0]) * f.s
  out[o + 1] = f.to[1] + ((a.positions[s * 3 + 1] ?? 0) - f.from[1]) * f.s
  out[o + 2] = f.to[2] + ((a.positions[s * 3 + 2] ?? 0) - f.from[2]) * f.s
}

let crownAtlas: Float32Array | null = null
/** Crown slots on the real cortex (outer gyri only), in the old frame. */
function atlasCrown(): Float32Array | null {
  const a = atlas
  if (a === null) return null
  if (crownAtlas !== null) return crownAtlas
  const cx = atlasMeta.samples.sets.find((x) => x.group === 'cortex')
  if (cx === undefined) return null
  const keep: number[] = []
  for (let s = cx.start; s < cx.start + cx.count; s++)
    if (!/sulc|fissure|lat_fis/i.test(atlasMeta.regions[a.region[s] ?? 0]?.name ?? '')) keep.push(s)
  const out = new Float32Array(keep.length * 4)
  keep.forEach((s, j) => {
    toOld(s, out, j * 4)
  })
  crownAtlas = out
  crownSrc = Int32Array.from(keep)
  return out
}

/** The atlas sample under each crown slot (same order as `crownAtlas`). */
let crownSrc: Int32Array | null = null
/** crown slot position → atlas sample: the crown's entries sit exactly on their slots */
let slotMap: Map<string, number> | null = null
const posKey = (x: number, y: number, z: number): string =>
  `${String(Math.fround(x))},${String(Math.fround(y))},${String(Math.fround(z))}`
function sampleAtSlot(x: number, y: number, z: number): number {
  const c = crownAtlas
  const src = crownSrc
  if (c === null || src === null) return -1
  if (slotMap === null) {
    slotMap = new Map()
    for (let j = 0; j < src.length; j++)
      slotMap.set(posKey(c[j * 4] ?? 0, c[j * 4 + 1] ?? 0, c[j * 4 + 2] ?? 0), src[j] ?? 0)
  }
  return slotMap.get(posKey(x, y, z)) ?? -1
}

/** Flag of the structure nodes (owner, 2026-12-02: the anatomy is made only of nodes, no mesh). */
export const STRUCT = 1 << 10
/** Flag of the hubs (Points FLAG.HUB): the template's net in the film, larger and brighter in Anatomy. */
const HUB_FLAG = 1 << 9
/** the template's radius (the hubs' cell size), once the template or an anatomy has been made */
let templateRadius: number | null = null

// structure nodes per anatomical group, taken from the atlas slots (area-random already)
const STRUCT_COUNTS: [AtlasGroupName, number][] = [
  ['cortex', 55_000],
  ['cerebellum', 10_000],
]
type AtlasGroupName = 'cortex' | 'cerebellum' | 'brainstem' | 'cord' | 'nerve' | 'spine'
const GROUP_NUM: Record<AtlasGroupName, number> = {
  cortex: 0,
  cerebellum: 1,
  brainstem: 2,
  cord: 3,
  nerve: 4,
  spine: 5,
}
interface Structure {
  pos: Float32Array
  group: Uint8Array
  /** outward normal per node (x y z) */
  nrm: Float32Array
  /** furrow depth 0 (crest) … 1 (deep), from the atlas's baked depth map */
  cav: Float32Array
  /** anatomical part (layouts/anatomyFx PART) */
  part: Uint8Array
}
let structCache: Structure | null = null
// museum key light, fixed in the world (upper front left): nodes facing it are bright, nodes in the
// sulci and on the far side dim — the folds of the cortex read through the nodes alone
const KEY = ((): [number, number, number] => {
  const v: [number, number, number] = [-0.45, 0.7, 0.55]
  const l = Math.hypot(...v)
  return [v[0] / l, v[1] / l, v[2] / l]
})()

function structureNodes(): Structure | null {
  const a = atlas
  if (a === null) return null
  if (structCache !== null) return structCache
  const total = STRUCT_COUNTS.reduce((a, [, k]) => a + k, 0)
  const pos = new Float32Array(total * 4)
  const group = new Uint8Array(total)
  const nrm = new Float32Array(total * 3)
  const cav = new Float32Array(total)
  const part = new Uint8Array(total)
  let o = 0
  for (const [g, k] of STRUCT_COUNTS) {
    const set = atlasMeta.samples.sets.find((x) => x.group === g)
    if (set === undefined) continue
    // on the cortex only the outer gyri surfaces: nodes on the inner sulcus walls blur the folds
    const ok = (s: number): boolean =>
      g !== 'cortex' || !/sulc|fissure|lat_fis/i.test(atlasMeta.regions[a.region[s] ?? 0]?.name ?? '')
    const cand: number[] = []
    for (let s = set.start; s < set.start + set.count; s++) if (ok(s)) cand.push(s)
    const kk = Math.min(k, cand.length)
    const step = cand.length / Math.max(1, kk)
    for (let j = 0; j < kk; j++) {
      const s = cand[Math.floor(j * step)] ?? set.start
      const nx = (a.normals[s * 4] ?? 0) / 127
      const ny = (a.normals[s * 4 + 1] ?? 0) / 127
      const nz = (a.normals[s * 4 + 2] ?? 0) / 127
      // wrap lighting; thin nerves are lit from both sides
      const ndl = nx * KEY[0] + ny * KEY[1] + nz * KEY[2]
      const wrap = Math.max(0, (ndl + 0.3) / 1.3)
      const lit = g === 'nerve' ? 0.55 + 0.45 * Math.abs(ndl) : wrap * wrap
      // in the old brain's place (the original layout's stem and cord meet it there)
      toOld(s, pos, o * 4)
      pos[o * 4 + 3] = 0.12 + 0.88 * lit
      group[o] = GROUP_NUM[g]
      const nl = Math.hypot(nx, ny, nz) || 1
      nrm.set([nx / nl, ny / nl, nz / nl], o * 3)
      cav[o] = (a.depth[s] ?? 0) / 255
      part[o] = g === 'cortex' ? lobeOf(atlasMeta.regions[a.region[s] ?? 0]?.name ?? '') : PART.cerebellum
      o++
    }
  }
  structCache = {
    pos: pos.slice(0, o * 4),
    group: group.slice(0, o),
    nrm: nrm.slice(0, o * 3),
    cav: cav.slice(0, o),
    part: part.slice(0, o),
  }
  return structCache
}

/** stem and cord nodes of the template brain (the brain itself is the structure nodes) */
const TEMPLATE_STEM = 3600
/** how far down the cord the template's trunk runs: past the bottom edge in every act, as the app's end
 *  view runs it (critic round 4: in the film the trunk ended in mid-air, in the app it ran off the frame) */
const TEMPLATE_CORD_U = 0.72
/** every how many structure nodes the template keeps: fewer, larger, brighter nodes with dark gaps
 *  between them read as a net of nodes, not as grain (critic round 1 of the start film) */
const TEMPLATE_STRIDE = 6

/** The brain's hubs: one structure node per cell of a fifth of the template's radius (three in four
 *  cells), among the template's nodes. The start film's net is made of them (flag HUB on the template)
 *  and the app's anatomy keeps them larger and brighter, so the brain the film hands over is the brain the
 *  app shows (critic round 5 of the start film: the sparkle died when the app arrived). Deterministic. */
let hubCache: Uint8Array | null = null
function structureHubs(st: { pos: Float32Array; group: Uint8Array }, radius: number): Uint8Array {
  if (hubCache !== null && hubCache.length === st.group.length) return hubCache
  const cell = radius * 0.2
  const best = new Map<string, [number, number]>()
  for (let j = 0; j < st.group.length; j += TEMPLATE_STRIDE) {
    const k = `${String(Math.floor((st.pos[j * 4] ?? 0) / cell))},${String(Math.floor((st.pos[j * 4 + 1] ?? 0) / cell))},${String(Math.floor((st.pos[j * 4 + 2] ?? 0) / cell))}`
    const r = hash01(j * 7 + 3)
    const b = best.get(k)
    if (b === undefined || r < b[1]) best.set(k, [j, r])
  }
  const out = new Uint8Array(st.group.length)
  for (const [j] of best.values()) if (hash01(j * 13 + 5) < 0.75) out[j] = 1
  hubCache = out
  return out
}
/** The film's middle tier of nodes (about a fifth of the template's): the app's anatomy keeps them at
 *  ×1.8 size and ×1.6 light, so about 3 % of the brain's points stay bright after the film */
export const midTier = (j: number): boolean => j % TEMPLATE_STRIDE === 0 && hash01(j * 19 + 7) < 0.22
/** A hub's size in the film (2.4–5.8; the app's anatomy keeps most of it), from a hash of its node */
export const hubSize = (j: number): number => 2.4 + 3.4 * hash01(j * 11 + 2) ** 3

/** The template brain of the start film (spec 21 §0.2, §6): the atlas's structure nodes in the old
 *  brain's place — the same shape as the anatomy of phase 2 — and a procedural brainstem and upper cord
 *  on the anatomy layout's cord. Nothing here comes from the record: no counts, no colours, no density. */
function templateBrain(): Omit<Extract<WorkerResponse, { type: 'template' }>, 'type' | 'ms'> | null {
  const st = structureNodes()
  const fit = fitBrain()
  if (st === null || fit === null) return null
  const m = Math.ceil(st.group.length / TEMPLATE_STRIDE)
  const N = m + TEMPLATE_STEM
  const target = new Float32Array(N * 4)
  for (let t = 0; t < m; t++) {
    const j = t * TEMPLATE_STRIDE
    target[t * 4] = st.pos[j * 4] ?? 0
    target[t * 4 + 1] = st.pos[j * 4 + 1] ?? 0
    target[t * 4 + 2] = st.pos[j * 4 + 2] ?? 0
    // the lit side bright, the far side still a node (no grey veil of dim points)
    target[t * 4 + 3] = 0.45 + 0.55 * (st.pos[j * 4 + 3] ?? 1)
  }
  const color = new Uint8Array(N).fill(12)
  const size = new Float32Array(N)
  const group = new Uint32Array(N)
  const flags = new Uint16Array(N).fill(STRUCT)
  const lo = [Infinity, Infinity, Infinity]
  const hi = [-Infinity, -Infinity, -Infinity]
  for (let j = 0; j < m; j++) {
    const g = st.group[j * TEMPLATE_STRIDE] ?? 0
    size[j] = 1.6
    group[j] = 2000 + g
    // the frame of the film is the cerebrum's (the cerebellum's samples include tracts far down the cord)
    if (g !== 0) continue
    for (let k = 0; k < 3; k++) {
      const v = target[j * 4 + k] ?? 0
      lo[k] = Math.min(lo[k] ?? 0, v)
      hi[k] = Math.max(hi[k] ?? 0, v)
    }
  }
  // the brainstem and the cord (u ≤ TEMPLATE_CORD_U), filled like the anatomy layout fills its cord: the
  // same trunk, the same width, the same place where the roots leave it (one anatomy, critic round 4)
  for (let k = 0; k < TEMPLATE_STEM; k++) {
    const i = m + k
    const u = TEMPLATE_CORD_U * Math.pow(k / TEMPLATE_STEM, 1.15)
    const p = cordPoint(u)
    const q = cordPoint(Math.min(1, u + 0.002))
    const tl = Math.hypot(q[0] - p[0], q[1] - p[1]) || 1
    const tx = (q[0] - p[0]) / tl
    const ty = (q[1] - p[1]) / tl
    const theta = 2 * Math.PI * hash01(i * 2 + 1)
    const rho = cordRadius(u) * Math.sqrt(hash01(i * 2 + 7))
    const ox = Math.cos(theta) * rho
    const oz = Math.sin(theta) * rho
    target[i * 4] = p[0] - ty * ox
    target[i * 4 + 1] = p[1] + tx * ox
    target[i * 4 + 2] = p[2] + oz
    target[i * 4 + 3] = 0.5 + 0.4 * hash01(i * 5 + 3)
    size[i] = 1.1
    group[i] = u < 0.12 ? 2002 : 2003
  }
  const center: [number, number, number] = [
    ((lo[0] ?? 0) + (hi[0] ?? 0)) / 2,
    ((lo[1] ?? 0) + (hi[1] ?? 0)) / 2,
    ((lo[2] ?? 0) + (hi[2] ?? 0)) / 2,
  ]
  // half the diagonal in the side view, a little lower and larger for the cerebellum and the stem
  center[1] -= 0.12
  const radius = 0.5 * Math.hypot((hi[0] ?? 0) - (lo[0] ?? 0), (hi[1] ?? 0) - (lo[1] ?? 0) + 0.3)
  templateRadius = radius
  const hubs = structureHubs(st, radius)
  for (let t = 0; t < m; t++) if (hubs[t * TEMPLATE_STRIDE] === 1) flags[t] = STRUCT | HUB_FLAG
  return { target, color, size, group, flags, brainCount: m, stride: TEMPLATE_STRIDE, center, radius, fit }
}

/** For each structure node the tinted colour (palette 18 + data colour) of the nearest crown entry within
 *  0.3 units, else 12 (neutral). A 0.15-unit hash grid keeps it linear. */
/** The tint of the brain's tissue from the entries in it. With Learn's forgetting map (`knowing`) the
 *  tissue takes the colour of the nearest entry that carries cards (bright, tint, dark) and stays grey
 *  where no card rests, so the regions being forgotten go dark (spec/15 A6). */
function regionTint(
  r: Computed,
  n: number,
  sp: Float32Array,
  knowing = false,
  nearGroup: Int32Array | null = null,
): Uint8Array {
  const m = sp.length / 4
  const out = new Uint8Array(m).fill(knowing ? 13 : 12)
  nearGroup?.fill(-1)
  const cell = 0.15
  const key = (x: number, y: number, z: number): number =>
    ((Math.floor(x / cell) + 512) * 1024 + (Math.floor(y / cell) + 512)) * 1024 + (Math.floor(z / cell) + 512)
  const grid = new Map<number, number[]>()
  for (let i = 0; i < n; i++) {
    const g = r.group[i] ?? 0
    if (g >= 1000 || (r.target[i * 4 + 3] ?? 0) <= 0) continue
    if (knowing && ![12, 17, 18].includes(r.color[i] ?? 0)) continue
    const k = key(r.target[i * 4] ?? 0, r.target[i * 4 + 1] ?? 0, r.target[i * 4 + 2] ?? 0)
    const l = grid.get(k)
    if (l === undefined) grid.set(k, [i])
    else l.push(i)
  }
  for (let j = 0; j < m; j++) {
    const x = sp[j * 4] ?? 0
    const y = sp[j * 4 + 1] ?? 0
    const z = sp[j * 4 + 2] ?? 0
    let best = 0.3 * 0.3
    let bi = -1
    for (let dx = -1; dx <= 1; dx++)
      for (let dy = -1; dy <= 1; dy++)
        for (let dz = -1; dz <= 1; dz++) {
          const l = grid.get(key(x + dx * cell, y + dy * cell, z + dz * cell))
          if (l === undefined) continue
          for (const i of l) {
            const ex = (r.target[i * 4] ?? 0) - x
            const ey = (r.target[i * 4 + 1] ?? 0) - y
            const ez = (r.target[i * 4 + 2] ?? 0) - z
            const d = ex * ex + ey * ey + ez * ez
            if (d < best) {
              best = d
              bi = i
            }
          }
        }
    if (bi >= 0) out[j] = knowing ? (r.color[bi] ?? 13) : 18 + ((r.color[bi] ?? 0) % 12)
    if (bi >= 0 && nearGroup !== null) nearGroup[j] = r.group[bi] ?? -1
  }
  return out
}

/** Data nodes first, then the structure nodes: visible in Anatomy, faded out (alpha 0) elsewhere.
 *  In Anatomy (phase 6 polish, spec 16 §2.4–2.5) the fine level of detail and the section nodes follow,
 *  and every particle gets its 4 shader bytes (normal, part, furrow depth, region). */
function withStructure(r: Computed, n: number, form: FormName, knowing = false, capacity = 0): Computed {
  const st = structureNodes()
  if (st === null) return r
  const m = st.group.length
  const anat = form === 'anatomy'
  const detail = anat ? detailNodes(r) : null
  const dn = detail === null ? 0 : detail.size.length
  const vol = anat ? volumeNodes() : null
  // the section nodes fill what the engine has left (never more than it holds)
  const room = capacity > 0 ? Math.max(0, capacity - n - m - dn) : 0
  const vn = vol === null ? 0 : Math.min(vol.col.length, room, VOLUME_MAX)
  // spread evenly over the whole inside when not all fit (the grid runs front to back)
  const pick = (k: number): number => (vol === null ? 0 : Math.floor((k * vol.col.length) / Math.max(1, vn)))
  const N = n + m + dn + vn
  const target = new Float32Array(N * 4)
  target.set(r.target.subarray(0, n * 4))
  const color = new Uint8Array(N)
  color.set(r.color.subarray(0, n))
  const size = new Float32Array(N)
  size.set(r.size.subarray(0, n))
  const group = new Uint32Array(N)
  group.set(r.group.subarray(0, n))
  const flags = new Uint16Array(N)
  flags.set(r.flags.subarray(0, n))
  // the structure's visibility is a uniform (engine.structure, eased); its alpha only carries the light
  const near = anat ? new Int32Array(m) : null
  const tint = anat ? regionTint(r, n, st.pos, knowing, near) : null
  const hubs = anat ? structureHubs(st, templateRadius ?? templateBrain()?.radius ?? 1) : null
  for (let j = 0; j < m; j++) {
    const i = n + j
    const g = st.group[j] ?? 0
    target.set(
      // alpha carries the node's lighting
      [st.pos[j * 4] ?? 0, st.pos[j * 4 + 1] ?? 0, st.pos[j * 4 + 2] ?? 0, st.pos[j * 4 + 3] ?? 1],
      i * 4,
    )
    // the cortex takes a light tint of the region it carries (09 §5.1.3: region = group colour), so the
    // regions read apart; elsewhere the structure stays neutral (--text)
    color[i] = tint?.[j] ?? 12
    size[i] = g <= 1 ? 0.62 : g === 4 ? 0.55 : g === 5 ? 0.5 : 0.6
    group[i] = 2000 + g
    flags[i] = STRUCT
    if (hubs !== null && hubs[j] !== 1 && midTier(j)) {
      size[i] *= 2.2
      target[i * 4 + 3] = 2.2 * (0.45 + 0.55 * (st.pos[j * 4 + 3] ?? 1))
    }
    if (hubs?.[j] === 1) {
      // a hub of the film's net: most of its film size, ×1.6 light (the far side a little dimmer)
      size[i] = hubSize(j)
      target[i * 4 + 3] = 1.6 * (0.6 + 0.4 * (st.pos[j * 4 + 3] ?? 1))
      flags[i] = STRUCT | HUB_FLAG
    }
  }
  if (!anat) return { ...r, target, color, size, group, flags }
  if (detail !== null) {
    const o = n + m
    target.set(detail.target, o * 4)
    color.set(detail.color, o)
    size.set(detail.size, o)
    group.set(detail.group, o)
    flags.set(detail.flags, o)
  }
  if (vol !== null && vn > 0) {
    const o = n + m + dn
    for (let k = 0; k < vn; k++) {
      const q = pick(k)
      target.set(vol.pos.subarray(q * 4, q * 4 + 4), (o + k) * 4)
      color[o + k] = vol.col[q] ?? WHITE
      size[o + k] = 1.7
      group[o + k] = 2008
      flags[o + k] = STRUCT | SECTION
    }
  }
  // the shader's bytes for every particle
  const aux = new Uint8Array(N * 4)
  const nn: FxV3 = [0, 0, 0]
  const a = atlas
  for (let i = 0; i < n; i++) {
    const g = r.group[i] ?? 0
    const y = r.target[i * 4 + 1] ?? 0
    if (g < 1000) {
      const smp = sampleAtSlot(r.target[i * 4] ?? 0, y, r.target[i * 4 + 2] ?? 0)
      if (smp >= 0 && a !== null) {
        nn[0] = (a.normals[smp * 4] ?? 0) / 127
        nn[1] = (a.normals[smp * 4 + 1] ?? 0) / 127
        nn[2] = (a.normals[smp * 4 + 2] ?? 0) / 127
        const name = atlasMeta.regions[a.region[smp] ?? 0]?.name ?? ''
        auxBytes(aux, i, nn, lobeOf(name), (a.depth[smp] ?? 0) / 255, regionCode(g))
      } else auxBytes(aux, i, null, PART.limbic, 0, regionCode(g))
    } else if (g === 1000) auxBytes(aux, i, null, y > -0.8 ? PART.brainstem : PART.cord, 0, 200)
    else auxBytes(aux, i, null, PART.nerve, 0, regionCode(g))
  }
  for (let j = 0; j < m; j++) {
    nn[0] = st.nrm[j * 3] ?? 0
    nn[1] = st.nrm[j * 3 + 1] ?? 0
    nn[2] = st.nrm[j * 3 + 2] ?? 0
    const ng = near?.[j] ?? -1
    auxBytes(aux, n + j, nn, st.part[j] ?? 0, st.cav[j] ?? 0, ng >= 0 ? regionCode(ng) : 0)
  }
  if (detail !== null)
    for (let k = 0; k < dn; k++) aux.set(detail.aux.subarray(k * 4, k * 4 + 4), (n + m + k) * 4)
  if (vol !== null)
    for (let k = 0; k < vn; k++) auxBytes(aux, n + m + dn + k, null, vol.part[pick(k)] ?? 0, 0, 0)
  // anatomical names on the anchors (hover and click, 16 §2.5)
  const anchors = r.anchors.map((an) => {
    if (an.kind === 'region' && an.g !== undefined) {
      const named = regionName(r, n, an.g)
      return { ...an, anat: named.name, part: named.part }
    }
    const br = r.branches?.find((b) => b.g === an.g)
    if (an.kind === 'branch' && br !== undefined)
      return { ...an, anat: nerveName(br.u, br.kind), part: PART.nerve }
    return an
  })
  const fit = fitBrain()
  return {
    ...r,
    anchors,
    target,
    color,
    size,
    group,
    flags,
    aux,
    anatomyFx: {
      streams: streamPaths(r, n),
      fit: fit === null ? { s: 1, from: [0, 0, 0], to: [0, 0, 0] } : { s: fit.s, from: fit.from, to: fit.to },
      box: brainBox(st),
      center: r.center,
    },
  }
}

/** Flag of the fine level's nodes (cerebellum folia, nerve fascicles): they fade in near (16 §2.4). */
export const DETAIL = 1 << 13
/** Flag of the section nodes (grey and white matter inside the brain): only on the cut plane. */
export const SECTION = 1 << 14

/** The anatomical name of a crown region: the atlas gyrus most of its entries sit on, with its lobe. */
function regionName(r: Computed, n: number, g: number): { name: string; part: number } {
  const a = atlas
  const votes = new Map<number, number>()
  if (a !== null)
    for (let i = 0; i < n; i++) {
      if (r.group[i] !== g) continue
      const smp = sampleAtSlot(r.target[i * 4] ?? 0, r.target[i * 4 + 1] ?? 0, r.target[i * 4 + 2] ?? 0)
      if (smp < 0) continue
      const reg = a.region[smp] ?? 0
      votes.set(reg, (votes.get(reg) ?? 0) + 1)
    }
  let best = -1
  let most = 0
  for (const [reg, c] of votes)
    if (c > most) {
      most = c
      best = reg
    }
  const raw = atlasMeta.regions[best]?.name ?? ''
  const part = lobeOf(raw)
  // "Cingulate gyrus and sulcus (Middle anterior part)" → "Cingulate gyrus"; the atlas's own marks go
  const gyrus = raw
    .replace(/\*/g, '')
    .replace(/\s*\(.*\)\s*/g, '')
    .replace(/ and sulcus$/i, '')
    .trim()
  const lobe = part === PART.limbic ? 'Limbic lobe' : (PART_LABEL[part] ?? '')
  return { name: gyrus === '' ? lobe : `${gyrus} · ${lobe}`, part }
}
const PART_LABEL: Record<number, string> = {
  1: 'Frontal lobe',
  2: 'Parietal lobe',
  3: 'Temporal lobe',
  4: 'Occipital lobe',
}

/** The cerebrum's box (cortex structure nodes) in the page: the cut plane moves across it. */
let boxCache: { min: FxV3; max: FxV3 } | null = null
function brainBox(st: Structure): { min: FxV3; max: FxV3 } {
  if (boxCache !== null) return boxCache
  const min: FxV3 = [Infinity, Infinity, Infinity]
  const max: FxV3 = [-Infinity, -Infinity, -Infinity]
  for (let j = 0; j < st.group.length; j++) {
    // the cerebrum only (the atlas's cerebellum set runs down the cord with its tracts)
    if ((st.group[j] ?? 0) > 0) continue
    for (let k = 0; k < 3; k++) {
      const v = st.pos[j * 4 + k] ?? 0
      min[k] = Math.min(min[k] ?? 0, v)
      max[k] = Math.max(max[k] ?? 0, v)
    }
  }
  boxCache = { min, max }
  return boxCache
}

/** The fine level (16 §2.4 "Detail beim Zoomen"): all of the cerebellum's atlas samples as small
 *  nodes (its folia), and nerve fascicles — bundles of fine fibres along the cord and the larger nerve
 *  branches. They fade in as the camera comes close (Points: flag DETAIL × the LOD cross-fade). */
function detailNodes(r: Computed): {
  target: Float32Array
  color: Uint8Array
  size: Float32Array
  group: Uint32Array
  flags: Uint16Array
  aux: Uint8Array
} | null {
  const a = atlas
  if (a === null) return null
  const pts: number[] = []
  const nrm: (FxV3 | null)[] = []
  const parts: number[] = []
  const proc: boolean[] = []
  // cerebellum folia: every sample of the atlas's cerebellum, lit like the structure
  const cb = atlasMeta.samples.sets.find((x) => x.group === 'cerebellum')
  const tmp = new Float32Array(4)
  if (cb !== undefined)
    for (let s = cb.start; s < cb.start + cb.count; s++) {
      const name = atlasMeta.regions[a.region[s] ?? 0]?.name ?? ''
      if (/tract|peduncle/i.test(name)) continue
      toOld(s, tmp, 0)
      const nx = (a.normals[s * 4] ?? 0) / 127
      const ny = (a.normals[s * 4 + 1] ?? 0) / 127
      const nz = (a.normals[s * 4 + 2] ?? 0) / 127
      const ndl = nx * KEY[0] + ny * KEY[1] + nz * KEY[2]
      const wrap = Math.max(0, (ndl + 0.3) / 1.3)
      pts.push(tmp[0] ?? 0, tmp[1] ?? 0, tmp[2] ?? 0, 0.15 + 0.85 * wrap * wrap)
      const l = Math.hypot(nx, ny, nz) || 1
      nrm.push([nx / l, ny / l, nz / l])
      parts.push(PART.cerebellum)
      proc.push(false)
    }
  // fascicles of the cord: six fibres twisting slowly around its centre line
  for (let f = 0; f < 6; f++)
    for (let u = 0.07; u <= 1; u += 0.0014) {
      const p = cordPoint(u)
      const ang = (f / 6) * Math.PI * 2 + u * 9
      const rr = cordRadius(u) * 0.72
      pts.push(p[0] + Math.cos(ang) * rr * 0.6, p[1], p[2] + Math.sin(ang) * rr, 0.8)
      nrm.push(null)
      parts.push(p[1] > -0.8 ? PART.brainstem : PART.cord)
      proc.push(true)
    }
  // fascicles of the nerve branches: three fibres along each of the first three levels
  for (const b of r.branches ?? [])
    for (const sg of b.segs) {
      if (sg.depth > 2) continue
      const len = Math.hypot(sg.b[0] - sg.a[0], sg.b[1] - sg.a[1], sg.b[2] - sg.a[2])
      const steps = Math.max(2, Math.round(len / 0.0045))
      const dx = (sg.b[0] - sg.a[0]) / (len || 1)
      const dy = (sg.b[1] - sg.a[1]) / (len || 1)
      const rr = 0.016 - 0.004 * sg.depth
      for (let f = 0; f < 3; f++)
        for (let k = 0; k <= steps; k++) {
          const t = k / steps
          const ang = (f / 3) * Math.PI * 2 + t * 5
          const ox = -dy * Math.cos(ang) * rr
          const oy = dx * Math.cos(ang) * rr
          pts.push(
            sg.a[0] + (sg.b[0] - sg.a[0]) * t + ox,
            sg.a[1] + (sg.b[1] - sg.a[1]) * t + oy,
            sg.a[2] + (sg.b[2] - sg.a[2]) * t + Math.sin(ang) * rr,
            1.1,
          )
          nrm.push(null)
          parts.push(PART.nerve)
          proc.push(true)
        }
    }
  const k = pts.length / 4
  const out = {
    target: Float32Array.from(pts),
    color: new Uint8Array(k).fill(12),
    size: new Float32Array(k),
    group: new Uint32Array(k),
    flags: new Uint16Array(k),
    aux: new Uint8Array(k * 4),
  }
  for (let j = 0; j < k; j++) {
    const cbl = parts[j] === PART.cerebellum
    out.size[j] = cbl ? 0.42 : 0.5
    out.group[j] = cbl ? 2006 : 2007
    out.flags[j] = STRUCT | DETAIL | (proc[j] === true ? 64 : 0)
    auxBytes(out.aux, j, nrm[j] ?? null, parts[j] ?? 0, 0, 0)
  }
  return out
}

/** The inside of the brain as nodes, for the cut plane (16 §2.5 "Schnittfläche zeigt graue/weisse
 *  Substanz"): a jittered grid inside the atlas's cortex and cerebellum, each node grey matter (within a
 *  cortex's thickness of the surface, or in a deep nucleus) or white matter. The atlas's normals carry no
 *  consistent side, so "inside" is a voxel test: a cell is inside when the surface lies ahead of it in
 *  all six axis directions. Deterministic, made once. */
let volCache: { pos: Float32Array; col: Uint8Array; part: Uint8Array } | null = null
export const GREY = 17
export const WHITE = 12
/** at most this many section nodes (their cost is a uniform test when no cut is on) */
const VOLUME_MAX = 40_000
function volumeNodes(): { pos: Float32Array; col: Uint8Array; part: Uint8Array } | null {
  const a = atlas
  if (a === null) return null
  if (volCache !== null) return volCache
  const surf: number[] = []
  const spart: number[] = []
  const tmp = new Float32Array(4)
  for (const g of ['cortex', 'cerebellum'] as const) {
    const set = atlasMeta.samples.sets.find((x) => x.group === g)
    if (set === undefined) continue
    for (let s = set.start; s < set.start + set.count; s++) {
      const name = atlasMeta.regions[a.region[s] ?? 0]?.name ?? ''
      if (/tract|peduncle/i.test(name)) continue
      toOld(s, tmp, 0)
      surf.push(tmp[0] ?? 0, tmp[1] ?? 0, tmp[2] ?? 0)
      spart.push(g === 'cortex' ? lobeOf(name) : PART.cerebellum)
    }
  }
  const ns = surf.length / 3
  const lo: FxV3 = [Infinity, Infinity, Infinity]
  const hi: FxV3 = [-Infinity, -Infinity, -Infinity]
  for (let i = 0; i < ns; i++)
    for (let k = 0; k < 3; k++) {
      lo[k] = Math.min(lo[k] ?? 0, surf[i * 3 + k] ?? 0)
      hi[k] = Math.max(hi[k] ?? 0, surf[i * 3 + k] ?? 0)
    }
  // the surface on a voxel grid (one cell grown, so a ray never slips between two samples)
  const h = 0.034
  const nx = Math.ceil((hi[0] - lo[0]) / h) + 1
  const ny = Math.ceil((hi[1] - lo[1]) / h) + 1
  const nz = Math.ceil((hi[2] - lo[2]) / h) + 1
  const vid = (x: number, y: number, z: number): number => (x * ny + y) * nz + z
  const occ = new Uint8Array(nx * ny * nz)
  const near = new Int32Array(nx * ny * nz).fill(-1)
  for (let i = 0; i < ns; i++) {
    const x = Math.floor(((surf[i * 3] ?? 0) - lo[0]) / h)
    const y = Math.floor(((surf[i * 3 + 1] ?? 0) - lo[1]) / h)
    const z = Math.floor(((surf[i * 3 + 2] ?? 0) - lo[2]) / h)
    near[vid(x, y, z)] = i
    for (let dx = -1; dx <= 1; dx++)
      for (let dy = -1; dy <= 1; dy++)
        for (let dz = -1; dz <= 1; dz++) {
          const X = x + dx
          const Y = y + dy
          const Z = z + dz
          if (X >= 0 && Y >= 0 && Z >= 0 && X < nx && Y < ny && Z < nz) occ[vid(X, Y, Z)] = 1
        }
  }
  // six scans: is there surface before (−) and after (+) each cell along each axis
  const ahead = new Uint8Array(nx * ny * nz)
  const scan = (len: number, at: (i: number) => number, bit: number, back: boolean): void => {
    let seen = false
    for (let k = 0; k < len; k++) {
      const v = at(back ? len - 1 - k : k)
      if (seen) ahead[v] = (ahead[v] ?? 0) | bit
      if (occ[v] === 1) seen = true
    }
  }
  for (let y = 0; y < ny; y++)
    for (let z = 0; z < nz; z++) {
      scan(nx, (x) => vid(x, y, z), 1, false)
      scan(nx, (x) => vid(x, y, z), 2, true)
    }
  for (let x = 0; x < nx; x++)
    for (let z = 0; z < nz; z++) {
      scan(ny, (y) => vid(x, y, z), 4, false)
      scan(ny, (y) => vid(x, y, z), 8, true)
    }
  for (let x = 0; x < nx; x++)
    for (let y = 0; y < ny; y++) {
      scan(nz, (z) => vid(x, y, z), 16, false)
      scan(nz, (z) => vid(x, y, z), 32, true)
    }
  // the deep nuclei (thalamus, basal ganglia), suggested as grey islands (16 §2.1 "tiefe Kerne angedeutet")
  const c: FxV3 = [(lo[0] + hi[0]) / 2, (lo[1] + hi[1]) / 2, (lo[2] + hi[2]) / 2]
  const nuclei: [FxV3, FxV3][] = [
    [
      [c[0] + 0.12, c[1] - 0.06, 0.1],
      [0.17, 0.11, 0.08],
    ],
    [
      [c[0] + 0.12, c[1] - 0.06, -0.1],
      [0.17, 0.11, 0.08],
    ],
    [
      [c[0] - 0.12, c[1] + 0.0, 0.26],
      [0.26, 0.13, 0.06],
    ],
    [
      [c[0] - 0.12, c[1] + 0.0, -0.26],
      [0.26, 0.13, 0.06],
    ],
  ]
  const out: number[] = []
  const col: number[] = []
  const prt: number[] = []
  let idx = 0
  for (let x = 0; x < nx; x++)
    for (let y = 0; y < ny; y++)
      for (let z = 0; z < nz; z++) {
        idx++
        const v = vid(x, y, z)
        if (ahead[v] !== 63) continue
        const px = lo[0] + (x + 0.5 + (hash01(idx * 3 + 1) - 0.5) * 0.8) * h
        const py = lo[1] + (y + 0.5 + (hash01(idx * 3 + 2) - 0.5) * 0.8) * h
        const pz = lo[2] + (z + 0.5 + (hash01(idx * 3 + 3) - 0.5) * 0.8) * h
        // the nearest surface sample within three cells: its distance is the depth below the surface
        let best = Infinity
        let bi = -1
        for (let dx = -3; dx <= 3; dx++)
          for (let dy = -3; dy <= 3; dy++)
            for (let dz = -3; dz <= 3; dz++) {
              const X = x + dx
              const Y = y + dy
              const Z = z + dz
              if (X < 0 || Y < 0 || Z < 0 || X >= nx || Y >= ny || Z >= nz) continue
              const i = near[vid(X, Y, Z)] ?? -1
              if (i < 0) continue
              const d =
                ((surf[i * 3] ?? 0) - px) ** 2 +
                ((surf[i * 3 + 1] ?? 0) - py) ** 2 +
                ((surf[i * 3 + 2] ?? 0) - pz) ** 2
              if (d < best) {
                best = d
                bi = i
              }
            }
        const depth = Math.sqrt(best)
        const cbl = bi >= 0 && spart[bi] === PART.cerebellum
        let grey = depth < (cbl ? 0.025 : 0.03)
        if (!cbl)
          for (const [nc, nr] of nuclei)
            if (((px - nc[0]) / nr[0]) ** 2 + ((py - nc[1]) / nr[1]) ** 2 + ((pz - nc[2]) / nr[2]) ** 2 < 1)
              grey = true
        out.push(px, py, pz, grey ? 0.75 : 1.4)
        col.push(grey ? GREY : WHITE)
        prt.push(bi >= 0 ? (spart[bi] ?? 0) : PART.limbic)
      }
  volCache = { pos: Float32Array.from(out), col: Uint8Array.from(col), part: Uint8Array.from(prt) }
  return volCache
}

/** The stream paths (16 §2.3): the cord from its tip up into the brainstem, and every nerve branch
 *  from each tip in to the cord — time runs from the old end to the new (older entries sit further
 *  out). The weight is the branch's share of entries. */
function streamPaths(r: Computed, n: number): StreamPath[] {
  const out: StreamPath[] = []
  const cord: number[] = []
  for (let u = 1; u >= 0; u -= 0.01) {
    const p = cordPoint(u)
    cord.push(p[0], p[1], p[2])
  }
  out.push({ poly: Float32Array.from(cord), radius: cordRadius(1), part: PART.cord, weight: 1, g: 1000 })
  const counts = new Map<number, number>()
  for (let i = 0; i < n; i++) {
    const g = r.group[i] ?? 0
    if (g > 1000 && g < 2000) counts.set(g, (counts.get(g) ?? 0) + 1)
  }
  const most = Math.max(1, ...counts.values())
  for (const b of r.branches ?? []) {
    // from each leaf back to the root: the chain of segments, leaf first
    const leaves = b.segs.filter((s) => s.depth === Math.max(...b.segs.map((x) => x.depth)))
    for (const leaf of leaves.filter((_, i) => i % 2 === 0)) {
      const chain: number[] = []
      let cur: (typeof b.segs)[number] | undefined = leaf
      chain.push(leaf.b[0], leaf.b[1], leaf.b[2])
      for (let guard = 0; cur !== undefined && guard < 16; guard++) {
        chain.push(cur.a[0], cur.a[1], cur.a[2])
        const at: FxV3 = cur.a
        cur = b.segs.find((s) => s.b[0] === at[0] && s.b[1] === at[1] && s.b[2] === at[2])
      }
      out.push({
        poly: Float32Array.from(chain),
        radius: 0.006,
        part: PART.nerve,
        weight: (counts.get(b.g) ?? 0) / most,
        g: b.g,
        rootU: b.u,
      })
    }
  }
  return out
}

/** 2D flattens 3D forms (z · 0); 3D lifts 2D forms: Wheel → spiral, Grid → cube layers, Folders → terrace. */
function applyDims(r: Computed, form: FormName, dims: 2 | 3): void {
  const t = r.target
  const native = NATIVE_3D.includes(form)
  if (dims === 2 && native) {
    for (let i = 0; i < t.length; i += 4) t[i + 2] = 0
    for (const a of r.anchors) a.z = 0
  } else if (dims === 3 && !native) {
    for (let i = 0; i < t.length; i += 4) {
      const x = t[i] ?? 0
      const y = t[i + 1] ?? 0
      if (form === 'wheel') t[i + 2] = 0.6 * (Math.hypot(x, y) - 0.25)
      else if (form === 'folders') t[i + 2] = -0.5 * y
    }
    // the labels go with the lifted form: Folders' row labels and axis ticks sit on the terrace
    // (critic round 3: an even list beside the tilted rows)
    for (const a of r.anchors) {
      if (form === 'wheel') a.z = 0.6 * (Math.hypot(a.x, a.y) - 0.25)
      else if (form === 'folders') a.z = -0.5 * a.y
    }
  }
}

/** The forgetting map names the region that fades most (critic 8A L2): its label gains
 *  "fading · 64 % recall", so one look tells where the knowledge crumbles. */
function markWeakRegion(c: Columns, r: Computed): void {
  if (knowledge === null || knowledge.length === 0) return
  const rec = new Float32Array(c.n).fill(Number.NaN)
  for (let i = 0; i < c.n; i++) if (c.layer[i] === LAYER.record) rec[i] = knowledge[i] ?? Number.NaN
  const weak = weakestGroup(r.group.subarray(0, c.n), rec)
  if (weak === null) return
  r.anchors = r.anchors.map((a) =>
    a.g === weak.g && a.path === undefined
      ? { ...a, label: `${a.label} · fading · ${String(Math.round(weak.recall * 100))} % recall`, hi: true }
      : a,
  )
}

/** WHAT SHOWS → Colour (08 §5.1 item 7): only the palette index changes, the cord stays white. */
function recolor(c: Columns, r: Computed, by: ColorBy): void {
  if (by === 'default') return
  if (by === 'knowledge') markWeakRegion(c, r)
  let tMin = Infinity
  let tMax = -Infinity
  if (by === 'age') {
    for (let i = 0; i < c.n; i++) {
      const v = c.t[i] ?? 0
      if (v < tMin) tMin = v
      if (v > tMax) tMax = v
    }
  }
  for (let i = 0; i < c.n; i++) {
    // Learn's forgetting map (spec/15 A6) colours every entry, in the anatomy too: remembered bright,
    // fading a tint, being forgotten dark, entries without cards grey
    if (by === 'knowledge') {
      if (c.layer[i] !== LAYER.record) continue
      const k = knowledge?.[i] ?? Number.NaN
      r.color[i] = knowledgeColor(k)
      // the entries cards rest on stand out of the faint ground (a few hundred among thousands)
      r.size[i] = (r.size[i] ?? 1) * (Number.isNaN(k) ? 0.7 : 2.6)
      continue
    }
    if (((r.flags[i] ?? 0) & 64) !== 0) continue // procedural cord/branches stay --text
    switch (by) {
      case 'none':
        r.color[i] = 2
        break
      case 'space':
        r.color[i] = c.space[i] === NONE16 ? 13 : (c.space[i] ?? 0) % 12
        break
      case 'folder':
        r.color[i] = c.project[i] === NONE16 ? 13 : (c.project[i] ?? 0) % 12
        break
      case 'kind':
        r.color[i] = c.layer[i] === LAYER.record ? (c.kind[i] ?? 0) % 12 : 12
        break
      case 'speaker':
        r.color[i] = [16, 15, 17, 13][c.speaker[i] ?? 3] ?? 13
        break
      case 'field': {
        const f = fieldColumn?.field[i] ?? 0
        r.color[i] = c.layer[i] !== LAYER.record ? 12 : f === 0 ? 13 : fieldColor(f)
        break
      }
      default:
        r.color[i] = Math.min(5, Math.floor((((c.t[i] ?? 0) - tMin) / Math.max(1, tMax - tMin)) * 6))
    }
  }
}
