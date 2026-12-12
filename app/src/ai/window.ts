// The window tools of 07 §2.8.6 as the app's own AI runs them (show_view, highlight, set_period):
// each takes a snapshot of what it changes and gives back an undo that restores it. An undo of a form
// change plays the morph backwards (09 §8.4, §9.14): the canvas reads `vizIndex.reverseNext`.
import { searchNums } from '../lib/api'
import { useViz } from '../canvas/vizStore'
import { vizIndex, windowStats } from '../canvas/vizIndex'
import { director } from '../canvas/director/Director'
import type { FormName } from '../canvas/workers/viz.worker'
import type { Period } from './talk'
import { RANGE_LABELS } from '../canvas/range/names'
import { project } from '../canvas/engine/math'
import type { CameraState } from '../canvas/engine/camera/Camera'
import { LAB_LABELS } from '../canvas/lab/names'
import { screenOf, useAiFx } from './fx'

export const FORMS: readonly FormName[] = [
  'anatomy',
  'grid',
  'ribbon',
  'wheel',
  'spheres',
  'shells',
  'clusters',
  'folders',
]

/** A form named in a sentence ("… as clusters", "… on the wheel"). */
export function formIn(text: string): FormName | null {
  const t = text.toLowerCase()
  if (/\b(brain|anatomy)\b/.test(t)) return 'anatomy'
  return FORMS.find((f) => new RegExp(`\\b${f}\\b`).test(t)) ?? null
}

interface Snapshot {
  range: [number, number] | null
  form: FormName
  lit: number | null
  /** where the camera was heading: an Undo turns the view back too (critic round 3: after the Undo
   *  of step 2 the brain stood turned, a round ball with its labels on each other) */
  camera: CameraState | null
}

function snapshot(): Snapshot {
  return {
    range: useViz.getState().demoRange,
    form: useViz.getState().form,
    lit: useViz.getState().aiLit,
    camera: vizIndex.engine?.camera.goalState ?? null,
  }
}

/** After a period applies: when what is left of the form fills only a small part of the canvas (the
 *  Wheel keeps a narrow ring of last spring), the camera comes closer, so the period reads as a
 *  picture and not as a small ring in an empty canvas (critic round 3). At most 1.8×; nothing when the
 *  entries left still fill the picture (the Anatomy keeps its shape). */
let preZoom: CameraState | null = null

export function frameRange(range: [number, number]): void {
  const e = vizIndex.engine
  const l = vizIndex.layout
  if (e === null || l === null) return
  const w = e.canvas.clientWidth
  const h = e.canvas.clientHeight
  if (w <= 0 || h <= 0) return
  const m = e.camera.viewProj
  let x0 = Infinity
  let x1 = -Infinity
  let y0 = Infinity
  let y1 = -Infinity
  const lo = [Infinity, Infinity, Infinity]
  const hi = [-Infinity, -Infinity, -Infinity]
  let n = 0
  const t = vizIndex.t
  for (let i = 0; i < l.count; i++) {
    if (vizIndex.layers[i] !== 0) continue
    const tt = t[i] ?? 0
    if (tt < range[0] || tt > range[1]) continue
    const p: [number, number, number] = [
      l.target[i * 4] ?? 0,
      l.target[i * 4 + 1] ?? 0,
      l.target[i * 4 + 2] ?? 0,
    ]
    const c = project(m, p)
    if (c[3] <= 1e-4) continue
    const sx = ((c[0] / c[3]) * 0.5 + 0.5) * w
    const sy = (1 - ((c[1] / c[3]) * 0.5 + 0.5)) * h
    x0 = Math.min(x0, sx)
    x1 = Math.max(x1, sx)
    y0 = Math.min(y0, sy)
    y1 = Math.max(y1, sy)
    for (let k = 0; k < 3; k++) {
      lo[k] = Math.min(lo[k] ?? 0, p[k] ?? 0)
      hi[k] = Math.max(hi[k] ?? 0, p[k] ?? 0)
    }
    n++
  }
  if (n < 2) return
  const share = Math.max((x1 - x0) / w, (y1 - y0) / h)
  if (share >= 0.45) return
  const f = Math.min(1.8, 0.55 / Math.max(share, 1e-3))
  const st = e.camera.state
  preZoom = st
  e.camera.goTo({
    target: [
      ((lo[0] ?? 0) + (hi[0] ?? 0)) / 2,
      ((lo[1] ?? 0) + (hi[1] ?? 0)) / 2,
      ((lo[2] ?? 0) + (hi[2] ?? 0)) / 2,
    ],
    distance: st.distance / f,
  })
}

/** The camera back where a snapshot found it (a spring, as every camera move). */
export function restoreCamera(s: CameraState | null): void {
  const e = vizIndex.engine
  if (s === null || e === null) return
  e.camera.goTo(s)
}

/** Snapshot of the camera alone, for actions that leave the canvas (the table builder). */
export function cameraNow(): CameraState | null {
  return vizIndex.engine?.camera.goalState ?? null
}

/** At most this many lit entries get a ring each (a handful of points is easy to miss among
 *  thousands, critic round 3: "no lit point can be found"); more than that read as a lit area. */
export const MARKS_MAX = 40

/** The view widened just enough to hold the few lit entries as well as what it showed (critic
 *  round 3: the tutorial's eight thesis entries lay down the stem, below the canvas, so nothing lit
 *  could be found). Only when some of them are out of view; the action's Undo turns the camera back. */
function frameMarks(oids: readonly number[]): void {
  const e = vizIndex.engine
  const l = vizIndex.layout
  if (e === null || l === null || oids.length === 0 || oids.length > MARKS_MAX) return
  const w = e.canvas.clientWidth
  const h = e.canvas.clientHeight
  const margin = 40
  const out = oids.some((o) => {
    const p = screenOf(o)
    return p === null || p[0] < margin || p[0] > w - margin || p[1] < margin || p[1] > h - margin
  })
  if (!out) return
  const cam = e.camera.goalState
  const t = Math.tan(cam.fovY / 2)
  const aspect = w / Math.max(1, h)
  const viewH = 2 * cam.distance * t
  const viewW = viewH * aspect
  let x0 = cam.target[0] - viewW / 2
  let x1 = cam.target[0] + viewW / 2
  let y0 = cam.target[1] - viewH / 2
  let y1 = cam.target[1] + viewH / 2
  // the lit entries well inside the frame (their rings and tag need room), not at its edge
  const ax = viewW * 0.1
  const ay = viewH * 0.14
  for (const o of oids) {
    const x = l.target[o * 4] ?? 0
    const y = l.target[o * 4 + 1] ?? 0
    x0 = Math.min(x0, x - ax)
    x1 = Math.max(x1, x + ax)
    y0 = Math.min(y0, y - ay)
    y1 = Math.max(y1, y + ay)
  }
  const needH = Math.max(y1 - y0, (x1 - x0) / aspect)
  e.camera.goTo({
    target: [(x0 + x1) / 2, (y0 + y1) / 2, cam.target[2]],
    distance: Math.max(cam.distance, needH / (2 * t)),
  })
}

function setMarks(oids: readonly number[]): void {
  useAiFx.setState({ marks: oids.length > 0 && oids.length <= MARKS_MAX ? [...oids] : [] })
}

/** Days since the record's first day, the unit of the canvas's time window. */
function toDays(ms: number): number {
  const t0 = useViz.getState().meta?.t0 ?? 0
  return (ms - t0) / 86_400_000
}

/** Sets (or clears) the time window of every view; the histogram shows it as its brush. */
export function setRange(range: [number, number] | null): void {
  const e = vizIndex.engine
  if (e !== null) e.timeWindow = range ?? [-1e9, 1e9]
  useViz.setState({ demoRange: range })
  if (range === null) useViz.getState().setWindowCount(null)
  else {
    const st = windowStats(range[0], range[1])
    useViz.getState().setWindowCount(st.count, st.sources)
  }
}

/** Resolves when the morph that is running (or about to start) has ended; at once without one. The
 *  banner says "Undoing…" until then and "Undone." after (09 §8.4, §9.14). The limits run on the
 *  engine clock: in a film (virtual clock) a real-time limit ran out while the brain was still
 *  re-forming, and "Undone." came too early (critic round 2). Without an engine nothing can morph. */
export function morphEnded(limitS = 4, graceS = 1.5): Promise<void> {
  if (vizIndex.engine === null) return Promise.resolve()
  return new Promise((done) => {
    let started = useViz.getState().morphing
    let off: () => void = () => undefined
    let over = false
    const finish = (): void => {
      if (over) return
      over = true
      off()
      director.cancelTimer(stop)
      director.cancelTimer(grace)
      window.clearTimeout(safety)
      done()
    }
    const stop = director.after(limitS, finish)
    // a form change queues its morph behind the layout worker: wait for it to start, then to end
    const grace = director.after(graceS, () => {
      if (!started) finish()
    })
    // the engine may stop drawing (window hidden): a real-time net so an undo never hangs
    const safety = window.setTimeout(finish, 20_000)
    off = useViz.subscribe((st) => {
      if (st.morphing) started = true
      else if (started) finish()
    })
  })
}

/** Engine seconds, as a promise (a film's virtual clock too); at once without an engine. */
function engineWait(seconds: number): Promise<void> {
  if (vizIndex.engine === null) return Promise.resolve()
  return new Promise((done) => {
    director.after(seconds, done)
  })
}

/** How long the entries outside a period take to come back when it is cleared (09 §9.21: the pop
 *  spring 0 → 1.3 → 1, a little longer than its 120 ms shrink). */
const PERIOD_BACK_S = 0.4

/** The period of a "show me … as <form>" waits for the form's morph (see `showInWindow`); an undo
 *  before it applied cancels it. */
let pendingPeriod: { cancelled: boolean } | null = null

function restore(s: Snapshot): Promise<void> {
  // the highlight of the action goes; the search the person typed (sidebar) is not touched
  vizIndex.engine?.setHighlight(null)
  useViz.getState().setAiLit(s.lit)
  setMarks([])
  if (pendingPeriod !== null) pendingPeriod.cancelled = true
  pendingPeriod = null
  if (useViz.getState().form !== s.form) {
    // the undo is the forward sequence played back (09 §8.4): forward, the form morphed first and
    // the period applied in the new form; backward, the period goes first (the rest pops back in
    // at its place in the new form), then the morph runs backwards at 1.25×. Critic round 2: with
    // the period applied on the anatomy, its bare branch tips burnt out white and the canvas stood
    // nearly empty for half a second while the rest flew
    const changes = s.range !== useViz.getState().demoRange
    setRange(s.range)
    // the camera steps back with the period, so the whole form comes back in the frame it had
    if (preZoom !== null) vizIndex.engine?.camera.goTo(preZoom)
    preZoom = null
    return engineWait(changes ? PERIOD_BACK_S : 0).then(() => {
      vizIndex.reverseNext = true
      useViz.getState().setForm(s.form)
      // "Undone." only after the motion, the camera back where it was (the form's home springs in
      // with the morph; the view the person had may have been turned)
      return morphEnded().then(() => {
        restoreCamera(s.camera)
      })
    })
  }
  const changes = s.range !== useViz.getState().demoRange
  setRange(s.range)
  // the camera goes back to where it stood before the action (and before the period came closer)
  if (s.camera !== null) restoreCamera(s.camera)
  else if (preZoom !== null) vizIndex.engine?.camera.goTo(preZoom)
  preZoom = null
  return engineWait(changes ? PERIOD_BACK_S : 0)
}

export interface Applied {
  /** "Anatomy · 1 Mar – 31 May 2026 · 16,280 entries · 214 about “thesis”" (08 §3.15 action line) */
  line: string
  /** restores the window; resolves when the backward morph has ended */
  undo: () => Promise<void>
  /** entries of the topic that were lit (inside the period); null when no topic was asked for */
  hits: number | null
  /** the time range the window shows after the action, ms (both ends included); null: all of it */
  range: [number, number] | null
}

/** A time range of the canvas (days since the record's first day) in ms. */
export function rangeMs(range: [number, number] | null): [number, number] | null {
  if (range === null) return null
  const t0 = useViz.getState().meta?.t0 ?? 0
  return [Math.round(t0 + range[0] * 86_400_000), Math.round(t0 + range[1] * 86_400_000)]
}

/** The action line of a "show me …" (08 §3.15): view, period, the entries in it, and how many of them
 *  are about the topic — the same numbers the canvas counter shows. */
export function actionLine(
  form: string,
  period: string | null,
  inRange: number | null,
  topic: string,
  hits: number | null,
): string {
  const n = (k: number): string => k.toLocaleString('en')
  const parts = [form]
  if (period !== null) parts.push(period)
  if (inRange !== null) parts.push(`${n(inRange)} ${inRange === 1 ? 'entry' : 'entries'}`)
  if (topic !== '' && hits !== null)
    parts.push(
      hits === 0
        ? `nothing about “${topic}”`
        : inRange === null
          ? `${n(hits)} ${hits === 1 ? 'entry' : 'entries'} about “${topic}”`
          : `${n(hits)} about “${topic}”`,
    )
  return parts.join(' · ')
}

const FORM_NAMES: Record<FormName, string> = {
  anatomy: 'Anatomy',
  grid: 'Grid',
  ribbon: 'Ribbon',
  wheel: 'Wheel',
  spheres: 'Spheres',
  shells: 'Shells',
  clusters: 'Clusters',
  folders: 'Folders',
  ...RANGE_LABELS,
  ...LAB_LABELS,
  stream: 'Stream',
  flow: 'Flow',
  chord: 'Chord',
  clock: 'Clock',
  calendar: 'Calendar',
  returns: 'Returns',
  lifelines: 'Lifelines',
  balance: 'Balance',
  waves: 'Waves',
  columns: 'Columns',
  bars: 'Bars',
  ranks: 'Ranks',
  quiet: 'Quiet',
  strata: 'Strata',
  seals: 'Seals',
  origins: 'Origins',
  directions: 'Directions',
}

/** show_view + highlight + set_period in one step, as "show me …" asks: the topic's entries light up
 *  (the service's search, without opening the result list), the period applies to every view. */
export async function showInWindow(
  topic: string,
  period: Period | null,
  form: FormName | null,
): Promise<Applied> {
  const before = snapshot()
  const morphs = form !== null && form !== before.form
  if (morphs) useViz.getState().setForm(form)
  // a new period applies to every view; without one the window keeps the time range it has, and the
  // counts are those of that range (what the canvas counter shows)
  let range: [number, number] | null = before.range
  if (period !== null) {
    const r: [number, number] = [toDays(period.from), toDays(period.to)]
    range = r
    if (morphs) {
      // one change after the other, in plain sight: the form morphs, then the period applies in it
      // (an undo plays the same two steps back, `restore`)
      const p = { cancelled: false }
      pendingPeriod = p
      void morphEnded().then(() => {
        if (p.cancelled) return
        pendingPeriod = null
        setRange(r)
        frameRange(r)
      })
    } else {
      setRange(r)
      frameRange(r)
    }
  }
  const inRange: number | null = range === null ? null : windowStats(range[0], range[1]).count
  let hits: number | null = null
  if (topic !== '') {
    const nums = await searchNums(topic).catch(() => new Uint32Array(0))
    const t = vizIndex.t
    // only the topic's entries inside the period light up: what is lit is what the line counts
    const inside = (o: number): boolean =>
      range === null || ((t[o] ?? 0) >= range[0] && (t[o] ?? 0) <= range[1])
    const oids = highlightNums(Array.from(nums), inside)
    hits = oids.length
    setMarks(oids)
    // a few lit entries out of view: the view takes them in (after a morph the new form frames itself)
    if (!morphs) frameMarks(oids)
    if (hits === 0) vizIndex.engine?.setHighlight(null)
    useViz.getState().setAiLit(hits > 0 ? hits : null)
  }
  return {
    line: actionLine(
      FORM_NAMES[form ?? before.form],
      period?.label ?? (range === null ? null : 'the same time range'),
      inRange,
      topic,
      hits,
    ),
    hits,
    range: period !== null ? [period.from, period.to] : rangeMs(range),
    undo: () => restore(before),
  }
}

/** highlight(ids) of 05 §19.6: the cited entries light up (record nums from the service). */
export function highlightNums(
  nums: readonly number[],
  keep: (oid: number) => boolean = () => true,
): number[] {
  const e = vizIndex.engine
  if (e === null) return []
  const want = new Set(nums)
  const oids: number[] = []
  const refs = vizIndex.refs
  for (let i = 0; i < refs.length; i++)
    if (vizIndex.layers[i] === 0 && want.has(refs[i] ?? -1) && keep(i)) oids.push(i)
  const hits = new Uint8Array(e.capacity)
  for (const o of oids) hits[o] = 255
  if (oids.length > 0) e.setHighlight(hits, 0, true)
  return oids
}

/** The particle of a record number (layer 0), or -1. */
export function oidOfNum(num: number): number {
  const refs = vizIndex.refs
  const layers = vizIndex.layers
  for (let i = 0; i < refs.length; i++) if (layers[i] === 0 && refs[i] === num) return i
  return -1
}
