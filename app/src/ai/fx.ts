// The AI's signature moments on the canvas (09 §9.7 "AI thinks", §9.8 "AI answers", §9.10 "New
// lesson", §9.16 big quote, §9.17 searchlight). State only: `AiLayer` draws it on a 2D overlay over the
// one WebGL canvas (no second GL context, spec 20), timed on the engine clock, so film mode (virtual
// clock) records it frame by frame. Every effect asks the director for its overlay slot (09 §8).
import { create } from 'zustand'
import { director, mark } from '../canvas/director/Director'
import { vizIndex } from '../canvas/vizIndex'
import { project } from '../canvas/engine/math'
import { useViz } from '../canvas/vizStore'

export type Vec3 = [number, number, number]

/** Thinking (09 §9.7): the query, its hits (particles, best first), when they arrived, when it ended. */
export interface Think {
  t0: number
  query: string
  client: string
  hits: Int32Array
  /** engine time the hits arrived (the sparks start then) */
  hitsAt: number | null
  /** engine time recall finished */
  doneAt: number | null
  /** a morph was running when recall started: the quote waits for its end (09 §9.7) */
  waiting?: boolean
  /** Esc: the overlay fades in 200 ms from here, the highlights stay (09 §9.7 "Abbruch") */
  abortAt?: number
  /** the big quote shows (09 §9.16): an agent's read. A question typed in the Your AI column is
   *  already on screen there, so it gets no quote: the answer can stream at once (critic round 2:
   *  "quote still up while the answer streams") */
  quote: boolean
}

/** One line from a citation chip to its point (09 §9.8). */
export interface AnswerLine {
  t0: number
  oid: number
  /** the chip in the column: the line starts at its centre */
  chip: string
  /** Esc: the line fades in 150 ms from here */
  abortAt?: number
}

/** The pink flash of a new lesson (09 §9.10): from the record it came from to the lesson's node. */
export interface Lesson {
  t0: number
  from: number
  /** the lesson node, in world space */
  to: Vec3
  seed: number
  /** an undo draws the flash back from the node to the record */
  reverse: boolean
  /** Esc: the effects end in 150 ms from here, the banner stays (09 §9.10 "Abbruch") */
  abortAt?: number
}

interface FxState {
  think: Think | null
  lines: AnswerLine[]
  lesson: Lesson | null
  /** something is drawing: the overlay canvas exists only then (spec 20 §3.3) */
  active: boolean
  /** the reading counter under the quote ("reading 214 entries") */
  reads: number
  /** particles a "show me …" lit, each marked with a ring while they stay lit (few hits only) */
  marks: number[]
}

export const useAiFx = create<FxState>(() => ({
  think: null,
  lines: [],
  lesson: null,
  active: false,
  reads: 0,
  marks: [],
}))

declare global {
  interface Window {
    __cortexAiFx?: typeof useAiFx
  }
}
// tests and films read the moments' state, as `__cortexViz` (09 §12)
if (typeof window !== 'undefined') window.__cortexAiFx = useAiFx

const now = (): number => vizIndex.engine?.simTime ?? performance.now() / 1000

/** Longest a thinking runs on screen after it started (09 §9.7: 1.6 s to 4 s, then only the counter). */
export const THINK_MIN = 1.6
export const THINK_MAX = 4.0

function activate(): void {
  if (!useAiFx.getState().active) useAiFx.setState({ active: true })
}

/** Recall started: the big quote, the searchlight, the counter. Hits follow with `thinkHits`. */
export function think(query: string, client = 'app'): void {
  mark('recall', 'start')
  director.request({
    id: 'recall',
    channel: 'overlay',
    priority: 2,
    ttlMs: 4000,
    run: () => {
      // a running morph first: the quote starts after `morph.done` (09 §9.7)
      const waiting = useViz.getState().morphing
      useAiFx.setState({
        think: {
          t0: now(),
          query,
          client,
          hits: new Int32Array(0),
          hitsAt: null,
          doneAt: null,
          waiting,
          quote: client !== 'app',
        },
        reads: 0,
      })
      if (waiting) {
        const off = useViz.subscribe((st) => {
          if (st.morphing) return
          off()
          const t = useAiFx.getState().think
          if (t?.waiting === true) {
            const t0 = now()
            useAiFx.setState({ think: { ...t, t0, waiting: false, hitsAt: t.hitsAt === null ? null : t0 } })
          }
        })
      }
      activate()
      let finish: (r: 'completed' | 'aborted') => void = () => undefined
      const done = new Promise<'completed' | 'aborted'>((res) => {
        finish = res
      })
      const check = director.after(THINK_MAX + 1.4, () => {
        finish('completed')
      })
      return {
        done,
        abort: () => {
          director.cancelTimer(check)
          useAiFx.setState({ think: null })
          unlean()
          finish('aborted')
        },
      }
    },
  })
}

/** How far the reading's highlight applies (Engine.setHighlight strength): the rest of the view keeps
 *  about two thirds of its light, so the brain stays readable behind the quote (critic round 1: "dimmed
 *  to near black"); the big quote adds its own soft darkening (09 §9.16, α 0.35). */
export const THINK_DIM = 0.55

/** The hits of the running thinking arrived (record particles, best first; at most 200 are drawn). */
export function thinkHits(oids: readonly number[]): void {
  const t = useAiFx.getState().think
  if (t === null) return
  const hits = Int32Array.from(oids.filter((o) => o >= 0).slice(0, 200))
  // while the quote waits for a morph, the sparks wait with it
  useAiFx.setState({ think: { ...t, hits, hitsAt: t.waiting === true ? t.t0 : now() } })
  // reached hits carry the highlight (the engine's search texture), without a wave front
  const e = vizIndex.engine
  if (e !== null && hits.length > 0) {
    const mask = new Uint8Array(e.capacity)
    for (const o of hits) mask[o] = 255
    e.setHighlight(mask, 0, false, THINK_DIM)
  }
}

/** Recall finished: sparks fade 600 ms later, the searchlight 500 ms after that (09 §9.7). */
export function thinkDone(): void {
  const t = useAiFx.getState().think
  if (t === null || t.doneAt !== null) return
  const at = t.waiting === true ? null : Math.max(now(), t.t0 + THINK_MIN - 1.1)
  if (at === null) {
    // the quote has not started yet (a morph runs): finish once it has
    const off = useAiFx.subscribe((st) => {
      if (st.think === null || st.think.waiting !== true) {
        off()
        if (st.think !== null) thinkDone()
      }
    })
    return
  }
  useAiFx.setState({ think: { ...t, doneAt: at } })
  mark('recall', 'done')
  // the camera leans back when the searchlight has faded (done + 600 + 500 ms)
  director.after(at - now() + 0.6 + 0.5, () => {
    if (useAiFx.getState().think?.t0 === t.t0) unlean()
  })
  // highlights stay 3 s, then the canvas is normal again
  director.after(at - now() + 0.6 + 0.5 + 3, () => {
    if (useAiFx.getState().think?.t0 === t.t0) {
      useAiFx.setState({ think: null })
      vizIndex.engine?.setHighlight(null)
    }
  })
}

/** How many answer lines run, and how far apart: each lives 1.56 s (09 §9.8), so 0.8 s apart never
 *  more than two are on screen (critic round 2: four to five canvas-wide lines at once). 09 §9.8's
 *  "max. 5" is the upper bound; the first three chips carry the answer. */
export const LINE_COUNT = 3
export const LINE_STAGGER = 0.8

/** How far apart (canvas px) two lines' ends must be: closer ends read as one place. */
export const LINE_END_GAP = 36

/** One line per place: a chip whose point lies within LINE_END_GAP px of a point already chosen adds
 *  nothing (critic round 3: all three lines ended at the same branch tip). Points not on screen keep
 *  their place in the order. */
export function distinctEnds<T extends { oid: number }>(
  items: readonly T[],
  at: (oid: number) => [number, number] | null = screenOfOid,
): T[] {
  const kept: T[] = []
  const ends: [number, number][] = []
  for (const i of items) {
    const p = at(i.oid)
    if (p !== null && ends.some((e) => Math.hypot(e[0] - p[0], e[1] - p[1]) < LINE_END_GAP)) continue
    if (p !== null) ends.push(p)
    kept.push(i)
  }
  return kept
}

function screenOfOid(oid: number): [number, number] | null {
  const l = vizIndex.layout
  if (l === null || oid < 0) return null
  return screenAt([l.target[oid * 4] ?? 0, l.target[oid * 4 + 1] ?? 0, l.target[oid * 4 + 2] ?? 0])
}

/** Lines from the citation chips to their points (09 §9.8): one after another, at most two at once. */
export function answerLines(items: readonly { oid: number; chip: string }[]): void {
  // the lines start only when the big quote has gone (critic round 1: they ran through it)
  const t = Math.max(now(), quoteGoneAt())
  const lines = distinctEnds(items.filter((i) => i.oid >= 0))
    .slice(0, LINE_COUNT)
    .map((i, k) => ({ t0: t + k * LINE_STAGGER, oid: i.oid, chip: i.chip }))
  if (lines.length === 0) return
  mark('answer', 'start')
  director.request({
    id: 'answer',
    channel: 'overlay',
    priority: 2,
    run: () => {
      useAiFx.setState({ lines })
      activate()
      let finish: (r: 'completed' | 'aborted') => void = () => undefined
      const done = new Promise<'completed' | 'aborted'>((res) => {
        finish = res
      })
      const end = director.after(
        Math.max(0, t - now()) + LINE_STAGGER * (lines.length - 1) + LINE_LIFE,
        () => {
          useAiFx.setState({ lines: [] })
          finish('completed')
        },
      )
      return {
        done,
        abort: () => {
          director.cancelTimer(end)
          useAiFx.setState({ lines: [] })
          finish('aborted')
        },
      }
    },
  })
}

/** When the running thinking's quote has faded out (engine time; 0 without one): it scrambles in for
 *  420 ms, holds 2 s and fades in 400 ms (09 §9.16). */
export function quoteGoneAt(): number {
  const th = useAiFx.getState().think
  if (th === null || th.abortAt !== undefined || !th.quote) return 0
  if (th.waiting === true) return now() + QUOTE_SPAN
  return th.t0 + QUOTE_SPAN
}

/** Scramble in, hold, fade out (09 §9.16). */
export const QUOTE_SPAN = 0.42 + 2.0 + 0.4

/** A line draws in 260 ms, holds 900 ms and fades in 400 ms (09 §9.8). */
export const LINE_LIFE = 0.26 + 0.9 + 0.4

/** One line again, when the pointer rests on a chip. */
export function hoverLine(oid: number, chip: string): void {
  if (oid < 0) return
  const lines = useAiFx.getState().lines.filter((l) => l.chip !== chip)
  useAiFx.setState({ lines: [...lines, { t0: now(), oid, chip }].slice(-5) })
  activate()
  director.after(LINE_LIFE, () => {
    useAiFx.setState((st) => ({
      lines: st.lines.filter((l) => !(l.chip === chip && now() - l.t0 >= LINE_LIFE - 0.01)),
    }))
  })
}

/** How long the lesson flash lives (09 §9.10: the ring ends at 760 ms). */
export const LESSON_LIFE = 0.8

/** A new lesson from the record `fromOid` (09 §9.10); `reverse` draws it back (undo). */
export function lessonFlash(fromOid: number, reverse = false, seed = 0xc0c7e): void {
  const l = vizIndex.layout
  if (l === null || fromOid < 0) return
  const p: Vec3 = [l.target[fromOid * 4] ?? 0, l.target[fromOid * 4 + 1] ?? 0, l.target[fromOid * 4 + 2] ?? 0]
  // the lesson's node sits above its record, towards the crown of the form
  const top = vizIndex.bounds.max[1]
  const to: Vec3 = [p[0] * 0.8, Math.max(p[1] + 0.35, top * 0.92), p[2] * 0.8]
  mark('lesson', 'start')
  director.request({
    id: 'lesson',
    channel: 'overlay',
    priority: 3,
    ttlMs: 10_000,
    run: () => {
      // one pink ring only (09 §9.10): no click shockwave, whose grey ring read as a second one
      useAiFx.setState({ lesson: { t0: now(), from: fromOid, to, seed, reverse } })
      activate()
      let finish: (r: 'completed' | 'aborted') => void = () => undefined
      const done = new Promise<'completed' | 'aborted'>((res) => {
        finish = res
      })
      const end = director.after(LESSON_LIFE, () => {
        useAiFx.setState({ lesson: null })
        finish('completed')
      })
      return {
        done,
        abort: () => {
          director.cancelTimer(end)
          useAiFx.setState({ lesson: null })
          finish('aborted')
        },
      }
    },
  })
}

/** How long the effects take to go after Esc (09 §9.7: 200 ms; §9.8, §9.10: 150 ms). */
export const ABORT_THINK = 0.2
export const ABORT_FX = 0.15

/** Esc over the canvas: the overlays fade out (thinking 200 ms, lines and the lesson flash 150 ms);
 *  hits keep their highlight and a lesson's banner stays. True when something was running. */
export function abortFx(): boolean {
  const st = useAiFx.getState()
  const t = now()
  let any = false
  const think = st.think !== null && st.think.abortAt === undefined ? { ...st.think, abortAt: t } : st.think
  if (think !== st.think) any = true
  const lesson =
    st.lesson !== null && st.lesson.abortAt === undefined ? { ...st.lesson, abortAt: t } : st.lesson
  if (lesson !== st.lesson) any = true
  const lines = st.lines.map((l) => (l.abortAt === undefined ? { ...l, abortAt: t } : l))
  if (st.lines.some((l) => l.abortAt === undefined)) any = true
  if (!any) return false
  mark('fx', 'aborted')
  useAiFx.setState({ think, lesson, lines })
  unlean()
  director.after(ABORT_THINK, () => {
    const cur = useAiFx.getState()
    useAiFx.setState({
      think: cur.think?.abortAt !== undefined ? null : cur.think,
      lesson: cur.lesson?.abortAt !== undefined ? null : cur.lesson,
      lines: cur.lines.filter((l) => l.abortAt === undefined),
    })
  })
  return true
}

/** How far an aborted effect has faded: 1 while it runs, 0 when it is gone. */
export function abortFade(abortAt: number | undefined, t: number, span: number): number {
  if (abortAt === undefined) return 1
  return Math.max(0, 1 - (t - abortAt) / span)
}

// ---- the searchlight's camera lean (09 §2.4): the picture shifts so the hit cluster moves 18 % of the
// way to the middle horizontally and into the upper third (room for the big quote); Full only, it
// springs back when the searchlight has gone
let leanFrom: [number, number] | null = null

/** Lean towards the cluster whose centre is at (cx, cy) on a canvas of w × h CSS px. */
export function leanTowards(cx: number, cy: number, w: number, h: number): void {
  const cam = vizIndex.engine?.camera
  if (cam === undefined || leanFrom !== null) return
  leanFrom = cam.panGoal()
  const [dx, dy] = leanOffset(cx, cy, w, h, formTop(), headBottom())
  cam.goTo({ panX: leanFrom[0] + dx, panY: leanFrom[1] + dy })
}

/** The lean in px: 18 % of the way to the middle across, the cluster towards the upper third (at most
 *  a tenth of the height) — but never so far up that the form's crown (`top`, its highest point on
 *  screen) goes under the canvas head (`safe`: the Find field and the counter). Critic round 2: the
 *  lean pushed the crown under the title bar and the labels onto the Find field's row. */
export function leanOffset(
  cx: number,
  cy: number,
  w: number,
  h: number,
  top: number | null = null,
  safe = 0,
): [number, number] {
  let dy = Math.max(-0.1 * h, Math.min(0.1 * h, h / 3 - cy))
  if (top !== null && dy < 0) dy = Math.min(0, Math.max(dy, safe + 8 - top))
  return [0.18 * (w / 2 - cx), dy]
}

/** The highest point of the form on screen (CSS px of the canvas), from the corners of its bounds. */
function formTop(): number | null {
  const b = vizIndex.bounds
  let top = Infinity
  for (const x of [b.min[0], b.max[0]])
    for (const z of [b.min[2], b.max[2]]) {
      const p = screenAt([x, b.max[1], z])
      if (p !== null) top = Math.min(top, p[1])
    }
  return Number.isFinite(top) ? top : null
}

/** Where the canvas head ends (CSS px of the canvas): the lowest edge of the controls over its top. */
function headBottom(): number {
  const c = vizIndex.engine?.canvas
  if (c === undefined || typeof document === 'undefined') return 0
  const cr = c.getBoundingClientRect()
  let bottom = 0
  for (const el of document.querySelectorAll('[data-label-block]')) {
    const r = el.getBoundingClientRect()
    if (r.width === 0 || r.height === 0 || r.top - cr.top > 0.2 * cr.height) continue
    bottom = Math.max(bottom, r.bottom - cr.top)
  }
  return bottom
}

/** The camera springs back to where it was before the lean. */
export function unlean(): void {
  const cam = vizIndex.engine?.camera
  if (leanFrom === null) return
  cam?.goTo({ panX: leanFrom[0], panY: leanFrom[1] })
  leanFrom = null
}

/** Nothing left to draw: the overlay canvas goes (called by the layer each frame). */
export function settle(): void {
  const st = useAiFx.getState()
  if (st.active && st.think === null && st.lines.length === 0 && st.lesson === null)
    useAiFx.setState({ active: false })
}

/** Where a particle is on screen (CSS px of the canvas), from its layout target; null behind the eye. */
export function screenOf(oid: number): [number, number] | null {
  const e = vizIndex.engine
  const l = vizIndex.layout
  if (e === null || l === null || oid < 0 || oid >= l.count) return null
  return screenAt([l.target[oid * 4] ?? 0, l.target[oid * 4 + 1] ?? 0, l.target[oid * 4 + 2] ?? 0])
}

export function screenAt(p: Vec3): [number, number] | null {
  const e = vizIndex.engine
  const m = e?.camera.viewProj
  if (e === null || m === undefined) return null
  const q = project(m, p)
  if (q[3] <= 0) return null
  const w = e.canvas.clientWidth
  const h = e.canvas.clientHeight
  return [((q[0] / q[3]) * 0.5 + 0.5) * w, (1 - ((q[1] / q[3]) * 0.5 + 0.5)) * h]
}

/** A small seeded random generator (deterministic flashes in film mode). */
export function rng(seed: number): () => number {
  let x = seed >>> 0 || 1
  return () => {
    x ^= x << 13
    x ^= x >>> 17
    x ^= x << 5
    return (x >>> 0) / 4294967296
  }
}

/** Midpoint displacement (09 §9.10): 6 levels, offset 0.18 · length, × 0.55 per level. */
export function bolt(
  a: [number, number],
  b: [number, number],
  rand: () => number,
  levels = 6,
): [number, number][] {
  let pts: [number, number][] = [a, b]
  let off = 0.18 * Math.hypot(b[0] - a[0], b[1] - a[1])
  for (let lv = 0; lv < levels; lv++) {
    const next: [number, number][] = []
    for (let i = 0; i < pts.length - 1; i++) {
      const p = pts[i] ?? a
      const q = pts[i + 1] ?? b
      const mx = (p[0] + q[0]) / 2
      const my = (p[1] + q[1]) / 2
      const dx = q[0] - p[0]
      const dy = q[1] - p[1]
      const len = Math.hypot(dx, dy) || 1
      const o = (rand() * 2 - 1) * off
      next.push(p, [mx + (-dy / len) * o, my + (dx / len) * o])
    }
    next.push(pts[pts.length - 1] ?? b)
    pts = next
    off *= 0.55
  }
  return pts
}
