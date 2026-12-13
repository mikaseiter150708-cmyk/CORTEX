// Boxed labels over the canvas (09 §1.11): DOM elements so the type stays sharp. 15 updates per
// second: project the anchors, rank them (count, hysteresis for labels already shown), place each at
// the first of 8 positions around its anchor that collides with nothing placed before, up to
// clamp(area / 38,000, 12, 40) labels. Fade in 180 ms, out 120 ms (CSS).
// The ANSWERS' label system (D-061, 08 §3.9): axis labels (ticks, scale values, fingerprints) stand
// unboxed; group labels are boxed, carry their group's colour swatch and the name as written (the
// sentence's casing), and are tied to their mark by a 1-px leader when they sit more than 12 px away.
// Every frame each placed label follows its anchor's projection (it never lags the turning picture)
// and in 3D a label whose anchor lies deep behind the picture's centre is hidden (depth test).
import { anchorAt } from './anatomy/anatomyView'
import { useEffect, useRef, type ReactElement } from 'react'
import { sentenceCount } from '../lib/format'
import { project } from './engine/math'
import { useViz } from './vizStore'
import { keepOutRects, overlaps } from './keepOut'
import { vizIndex } from './vizIndex'
import { isAnswerA } from './answers'
import { isAnswerB } from './answers/names'
import { cssColour } from './answers/colour'
import s from './canvas.module.css'

const OFFSETS: [number, number][] = [
  [0, -1],
  [1, -1],
  [1, 0],
  [1, 1],
  [0, 1],
  [-1, 1],
  [-1, 0],
  [-1, -1],
]
const GAP = 6
/** the four positions that stay visibly on the anchor's own group (critic: a label drifted onto the
 *  neighbouring sphere) */
const NEAR_OFFSETS: [number, number][] = OFFSETS.filter(([x, y]) => x === 0 || y === 0)
/** a root's label is centred on its anchor, which the layout puts in the open space beside the root's
 *  first stretch (critic round 4 of the start film); else below its fork, towards the cord */
const BRANCH_OFFSETS_RIGHT: [number, number][] = [
  [0, 0],
  [-1, 1],
  [0, 1],
]
const BRANCH_OFFSETS_LEFT: [number, number][] = [
  [0, 0],
  [1, 1],
  [0, 1],
]
/** axis ticks sit under their point */
const TICK_OFFSETS: [number, number][] = [[0, 1]]
/** row labels (Folders) sit left of their row first */
const ROW_OFFSETS: [number, number][] = [
  [-1, 0],
  [-1, -1],
  [-1, 1],
  // a panel over the canvas's left side leaves no room: above the row's start instead
  [1, -1],
]
/** labels of the answer views (legends and the right-hand nodes of 6.1–6.9 too): scale values left or right of their axis, legends and
 *  fingerprints right of their mark, a threshold above its line */
const KIND_OFFSETS: Record<string, [number, number][]> = {
  axis: [[-1, 0]],
  axisR: [[1, 0]],
  axisTop: [[0, -1]],
  legend: [
    [1, 0],
    [1, -1],
    [1, 1],
  ],
  mono: [[1, 0]],
  // Directions: an idea's title left of its line's start
  idea: [
    [-1, 0],
    [-1, -1],
    [-1, 1],
  ],
  // a dial's slot name, centred on its point outside the circle (Clock)
  dial: [[0, 0]],
  // a legend key without a count (what a line or colour means), right of its point
  key: [[1, 0]],
  // a boxed value on a mark (Clock's busiest hour, a highlighted bar): above it, then beside it
  value: [
    [0, -1],
    [1, 0],
    [-1, 0],
  ],
}
/** labels that name a place on an axis, not a group: no count */
const NO_COUNT = new Set([
  'tick',
  'empty',
  'axis',
  'axisR',
  'axisTop',
  'mono',
  'idea',
  'value',
  'key',
  'dial',
])
/** axis labels: unboxed, never culled for a group label, outside the label budget */
const AXIS = new Set(['tick', 'axis', 'axisR', 'axisTop', 'mono', 'dial'])
/** labels that name a mark: a leader ties them to it when they stand away from it */
const LEADER = new Set(['group', 'legend', 'row', 'faint', 'value', 'flow', 'idea'])
/** a leader is drawn when the label is this far from its anchor (08 §3.9) */
const LEADER_PX = 12
/** in 3D a label is hidden when its anchor lies this far (× the picture's radius) behind the centre */
const BEHIND = 0.7

interface Rect {
  x: number
  y: number
  w: number
  h: number
}
const hit = (a: Rect, b: Rect): boolean =>
  a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h

export function Labels(): ReactElement {
  const anchors = useViz((st) => st.anchors)
  const counts = useViz((st) => st.spec.counts)
  const density = useViz((st) => st.view.labels)
  // no labels before the burst or while the brain is being born: nothing to name yet (09 §9.1, §9.2)
  const booting = useViz(
    (st) =>
      st.bootPhase === 'pulse' ||
      st.bootPhase === 'burst' ||
      st.bootPhase === 'birth' ||
      (st.morphing && st.motion !== 'off'),
  )
  const form = useViz((st) => st.form)
  const dims = useViz((st) => st.spec.dims)
  // the form whose labels are on screen (the anchors change with it, not with the button)
  const shownForm = useViz((st) => st.sentenceForm)
  const answer = isAnswerA(shownForm) || isAnswerB(shownForm)
  const refs = useRef<(HTMLDivElement | null)[]>([])
  const leaders = useRef<(SVGLineElement | null)[]>([])
  const shown = useRef(new Set<number>())
  const fades = useRef({ in: new Map<string, number>(), out: new Map<string, number>() })

  useEffect(() => {
    const e = vizIndex.engine
    if (e === null) return undefined
    let last = 0
    // fades run on the engine clock (frame-exact in film): in 180 ms with a 14-ms stagger, out in 120 ms
    // (09 §3.5); Off switches at once
    // fade state by label key, kept across layouts and boot/morph changes: a new layout never inherits
    // an old label's opacity and a running fade-out continues (critic round 4: one-frame label flash)
    const spots = new Map<number, [number, number]>() // label centres on screen, by index
    // where each placed label stands relative to its anchor (dx, dy, w, h), so it follows every frame
    const offsets = new Map<number, [number, number, number, number]>()
    // a radial label (the Wheel's groups) inside a time window stands just outside the part of its
    // group that is left, not at the edge of the whole group (critic round 3: "NOT IN A SPACE" floated
    // far below the narrowed ring)
    let winPos: Map<number, [number, number, number]> | null = null
    // an anatomy label goes with its part in the explosion view (16 §2.5)
    const posOf = (a: (typeof anchors)[number]): [number, number, number] =>
      (a.radial === true && a.g !== undefined ? winPos?.get(a.g) : undefined) ?? anchorAt(a)
    /** the anchor on screen, or null off screen / behind the eye */
    const screenOf = (i: number): [number, number] | null => {
      const a = anchors[i]
      if (a === undefined) return null
      const c = project(e.camera.viewProj, posOf(a))
      if (c[3] <= 1e-4) return null
      return [
        ((c[0] / c[3]) * 0.5 + 0.5) * e.canvas.clientWidth,
        (1 - ((c[1] / c[3]) * 0.5 + 0.5)) * e.canvas.clientHeight,
      ]
    }
    /** depth test of the turned ANSWERS (16 §1.2): the anchor lies deep behind the picture's centre */
    const occluded = (i: number): boolean => {
      const a = anchors[i]
      const b = vizIndex.bounds
      if (!answer || dims !== 3 || a === undefined) return false
      const v = e.camera.view
      const depth = (x: number, y: number, z: number): number =>
        -((v[2] ?? 0) * x + (v[6] ?? 0) * y + (v[10] ?? 0) * z + (v[14] ?? 0))
      const cx = (b.min[0] + b.max[0]) / 2
      const cy = (b.min[1] + b.max[1]) / 2
      const cz = (b.min[2] + b.max[2]) / 2
      const r = 0.5 * Math.hypot(b.max[0] - b.min[0], b.max[1] - b.min[1], b.max[2] - b.min[2])
      return depth(a.x, a.y, a.z) - depth(cx, cy, cz) > BEHIND * r
    }
    /** a placed label follows its anchor; its leader runs from the anchor to the box's nearest edge */
    const track = (i: number, el: HTMLDivElement): boolean => {
      const o = offsets.get(i)
      const p = screenOf(i)
      const ln = leaders.current[i]
      if (o === undefined || p === null) {
        if (ln !== null && ln !== undefined) ln.style.opacity = '0'
        return false
      }
      const x = p[0] + o[0]
      const y = p[1] + o[1]
      el.style.transform = `translate3d(${String(Math.round(x))}px, ${String(Math.round(y))}px, 0)`
      spots.set(i, [x + o[2] / 2, y + o[3] / 2])
      if (ln !== null && ln !== undefined) {
        const nx = Math.max(x, Math.min(p[0], x + o[2]))
        const ny = Math.max(y, Math.min(p[1], y + o[3]))
        const far = Math.hypot(nx - p[0], ny - p[1]) > LEADER_PX
        ln.setAttribute('x1', p[0].toFixed(1))
        ln.setAttribute('y1', p[1].toFixed(1))
        ln.setAttribute('x2', nx.toFixed(1))
        ln.setAttribute('y2', ny.toFixed(1))
        ln.dataset['far'] = far ? '1' : '0'
      }
      return true
    }
    // labels stepping back from an overlay's keep-out (by index), and the time of the last frame
    const keptFade = new Map<number, number>()
    let lastKeepT = e.simTime
    const fadeIn = fades.current.in
    const fadeOut = fades.current.out
    const keyOf = (i: number): string => anchors[i]?.key ?? ''
    const fade = (): void => {
      const t = e.simTime
      // what an overlay keeps free this frame (the big quote, a lesson's node): labels there step back
      const keep = keepOutRects()
      const instant = e.motion === 'off'
      // the real pointer, or in a demo the demo's pointer
      let ptr = vizIndex.pointer
      const demo = useViz.getState().demoCursor
      if (ptr === null && demo !== null && e.motion !== 'off') {
        const q = project(e.camera.viewProj, demo)
        if (q[3] > 0)
          ptr = [
            ((q[0] / q[3]) * 0.5 + 0.5) * e.canvas.clientWidth,
            (1 - ((q[1] / q[3]) * 0.5 + 0.5)) * e.canvas.clientHeight,
          ]
      }
      const keepT = lastKeepT
      lastKeepT = t
      refs.current.forEach((el, i) => {
        if (el === null) return
        // placed labels follow their anchors every frame; a label behind the turned picture hides
        const tracked = offsets.has(i) && track(i, el)
        const o4 = offsets.get(i)
        const at4 = spots.get(i)
        const kept =
          keep.length > 0 &&
          tracked &&
          o4 !== undefined &&
          at4 !== undefined &&
          keep.some((k) => overlaps(k, { x: at4[0] - o4[2] / 2, y: at4[1] - o4[3] / 2, w: o4[2], h: o4[3] }))
        const hidden = tracked && occluded(i)
        // a kept-out label fades in 120 ms and comes back the same way (Off: at once)
        const kPrev = keptFade.get(i) ?? 1
        const kStep = instant ? 1 : Math.min(1, Math.max(0, t - keepT) / 0.12)
        const kNow = kept ? Math.max(0, kPrev - kStep) : Math.min(1, kPrev + kStep)
        if (kNow >= 1) keptFade.delete(i)
        else keptFade.set(i, kNow)
        const tin = fadeIn.get(keyOf(i))
        const tout = fadeOut.get(keyOf(i))
        let op = 0
        // Off: a plain 120 ms fade, no stagger (09 §8.5); otherwise 180 ms with the stagger
        if (tin !== undefined) op = Math.min(1, Math.max(0, (t - tin) / (instant ? 0.12 : 0.18)))
        else if (tout !== undefined) {
          op = Math.max(0, 1 - (t - tout) / 0.12)
          if (op <= 0) fadeOut.delete(keyOf(i))
        }
        const alpha = hidden ? 0 : op * e.pictureFade * (keptFade.get(i) ?? 1)
        el.style.opacity = alpha.toFixed(3)
        const ln = leaders.current[i]
        if (ln !== null && ln !== undefined)
          ln.style.opacity = ln.dataset['far'] === '1' && tracked ? alpha.toFixed(3) : '0'
        // labels within 120 px of the pointer brighten (09 §9.6: --text-2 → --text, 120 ms)
        const at = spots.get(i)
        el.dataset['near'] =
          ptr !== null && at !== undefined && Math.hypot(at[0] - ptr[0], at[1] - ptr[1]) < 120 ? '1' : '0'
      })
    }
    // counts inside a time window (09 §9.21: counts follow, throttled to 500 ms): per group of the
    // layout, written into the labels; groups with nothing in the window lose their label
    let winCounts: Map<number, number> | null = null
    let winAt = -1e9
    const writeCounts = (): void => {
      anchors.forEach((a, i) => {
        const em = refs.current[i]?.querySelector('em')
        if (em === null || em === undefined || a.g === undefined) return
        em.textContent = sentenceCount(winCounts === null ? a.count : (winCounts.get(a.g) ?? 0))
      })
    }
    const refreshWindow = (): void => {
      const [lo, hi] = e.timeWindow
      if (!(lo > -1e8 || hi < 1e8)) {
        if (winCounts !== null) {
          winCounts = null
          winPos = null
          writeCounts()
        }
        return
      }
      if (winCounts !== null && e.simTime - winAt < 0.5) return
      const group = vizIndex.layout?.group
      if (group === undefined) return
      winAt = e.simTime
      const m = new Map<number, number>()
      const n = vizIndex.layers.length
      // radial groups: the direction of their label from the form's centre, and how far out the
      // farthest of their entries inside the window lies along it
      const dirs = new Map<number, [number, number]>()
      for (const a of anchors)
        if (a.radial === true && a.g !== undefined) {
          const l = Math.hypot(a.x, a.y) || 1
          dirs.set(a.g, [a.x / l, a.y / l])
        }
      const reach = new Map<number, number>()
      const target = vizIndex.layout?.target
      // the anatomy's regions count their originals, not the conversations they are laid out from
      // (D-119): with `entryGroup` an original counts for its region too, a crown point for nothing
      // (and a source's branch counts all its originals, the newest on the cord too)
      const entryGroup = vizIndex.layout?.entryGroup
      const branchOf = new Map<number, number>()
      for (const a of anchors)
        if (a.kind === 'branch' && a.g !== undefined && a.key.startsWith('branch'))
          branchOf.set(Number(a.key.slice(6)), a.g)
      for (let i = 0; i < n; i++) {
        const tt = vizIndex.t[i] ?? 0
        if (tt >= lo && tt <= hi) {
          const gi = group[i] ?? 0
          if (entryGroup !== undefined) {
            if (vizIndex.layers[i] !== 0) continue
            const eg = entryGroup[i] ?? 0xffffffff
            if (eg !== 0xffffffff) m.set(eg, (m.get(eg) ?? 0) + 1)
            const bg = branchOf.get(vizIndex.source[i] ?? 0)
            if (bg !== undefined) m.set(bg, (m.get(bg) ?? 0) + 1)
            continue
          }
          m.set(gi, (m.get(gi) ?? 0) + 1)
          const d = dirs.get(gi)
          if (d !== undefined && target !== undefined && vizIndex.layers[i] === 0) {
            const along = (target[i * 4] ?? 0) * d[0] + (target[i * 4 + 1] ?? 0) * d[1]
            if (along > (reach.get(gi) ?? -Infinity)) reach.set(gi, along)
          }
        }
      }
      winPos = new Map()
      for (const [gi, d] of dirs) {
        const r = reach.get(gi)
        if (r !== undefined) winPos.set(gi, [d[0] * (r + 0.06), d[1] * (r + 0.06), 0])
      }
      winCounts = m
      writeCounts()
    }
    const update = (): void => {
      refreshWindow()
      const now = performance.now()
      if (now - last < 66) {
        fade()
        return // placement at 15 Hz, fades every frame
      }
      last = now
      const w = e.canvas.clientWidth
      const h = e.canvas.clientHeight
      // a panel floating over the canvas's left side (the tutorial's step list): no label under it
      let minX = 4
      for (const el of document.querySelectorAll('[data-canvas-inset="left"]')) {
        const r = el.getBoundingClientRect()
        minX = Math.max(minX, r.right - e.canvas.getBoundingClientRect().left + 4)
      }
      const full = Math.min(40, Math.max(12, Math.round((w * h) / 38_000)))
      const max = booting || density === 'none' ? 0 : density === 'few' ? Math.round(full / 2) : full
      const cand = anchors
        .map((a, i) => {
          // a frame point of an answer view (its labels' room), never a label
          if (a.kind === 'bound') return null
          if (winCounts !== null && a.g !== undefined && (winCounts.get(a.g) ?? 0) === 0) return null
          // labels on the far side of the form are hidden (16 §1.2): anchor behind the centre as seen
          // from the eye
          const ctr = e.breathCenter
          const [px, py, pz] = posOf(a)
          const ax = px - ctr[0]
          const ay = py - ctr[1]
          const az = pz - ctr[2]
          const ex = e.camera.eye[0] - ctr[0]
          const ey = e.camera.eye[1] - ctr[1]
          const ez = e.camera.eye[2] - ctr[2]
          const al = Math.hypot(ax, ay, az)
          const el = Math.hypot(ex, ey, ez) || 1
          if (form === 'anatomy' && al > 0.2 && (ax * ex + ay * ey + az * ez) / (al * el) < -0.12) return null
          if (occluded(i)) return null
          const c = project(e.camera.viewProj, [px, py, pz])
          if (c[3] <= 1e-4) return null
          const x = ((c[0] / c[3]) * 0.5 + 0.5) * w
          const y = (1 - ((c[1] / c[3]) * 0.5 + 0.5)) * h
          if (x < -40 || y < -40 || x > w + 40 || y > h + 40) return null
          // the biggest groups are named first (critic: Harbor 1326 unnamed while "Quick capture 1" was)
          // axis ticks first (they are few and carry the time axis), then the biggest groups
          // the rows of a chart (fields of Bridges, Fields × Time, Transfers) are its axis: named
          // before any mark beside them (critic p5 item 9: the eleventh field of Bridges unnamed)
          let prio =
            a.hi === true
              ? 300
              : a.kind === 'row'
                ? 50 + Math.log10(1 + a.count)
                : a.kind === 'tick' || KIND_OFFSETS[a.kind] !== undefined
                  ? 100
                  : a.kind === 'empty' || a.kind === 'faint'
                    ? 1
                    : Math.log10(1 + a.count)
          if (shown.current.has(i)) prio += 0.08
          return { i, x, y, prio }
        })
        .filter((c): c is { i: number; x: number; y: number; prio: number } => c !== null)
        .sort((a, b) => b.prio - a.prio)
      // panels over the canvas (lens, view drawer) are taken: no label slips under them
      const cr = e.canvas.getBoundingClientRect()
      const placed: Rect[] = []
      for (const el of document.querySelectorAll('[data-label-block]')) {
        const r = el.getBoundingClientRect()
        if (r.width > 0 && r.height > 0)
          placed.push({
            x: r.left - cr.left - GAP,
            y: r.top - cr.top - GAP,
            w: r.width + 2 * GAP,
            h: r.height + 2 * GAP,
          })
      }
      const blockers = placed.length
      // the discs of the groups on screen (cluster rims, spheres): a label may sit on its own disc or
      // beside it, never across another group's (critic: "PEBBLE 277" lay over the neighbouring sphere)
      const cv = e.camera.view
      const right: [number, number, number] = [cv[0] ?? 1, cv[4] ?? 0, cv[8] ?? 0]
      const discs = anchors.map((a) => {
        const d = a.kind === 'empty' ? undefined : (a.ring ?? a.disc)
        if (d === undefined) return null
        const p = project(e.camera.viewProj, [d[0], d[1], d[2]])
        const q = project(e.camera.viewProj, [
          d[0] + right[0] * d[3],
          d[1] + right[1] * d[3],
          d[2] + right[2] * d[3],
        ])
        if (p[3] <= 1e-4 || q[3] <= 1e-4) return null
        const x = ((p[0] / p[3]) * 0.5 + 0.5) * w
        const y = (1 - ((p[1] / p[3]) * 0.5 + 0.5)) * h
        const qx = ((q[0] / q[3]) * 0.5 + 0.5) * w
        const qy = (1 - ((q[1] / q[3]) * 0.5 + 0.5)) * h
        return { x, y, r: Math.hypot(qx - x, qy - y) }
      })
      const onDisc = (r: Rect, own: number): boolean =>
        discs.some((d, j) => {
          if (d === null || j === own) return false
          const nx = Math.max(r.x, Math.min(d.x, r.x + r.w))
          const ny = Math.max(r.y, Math.min(d.y, r.y + r.h))
          return Math.hypot(nx - d.x, ny - d.y) < d.r - 2
        })
      const next = new Set<number>()
      let axisPlaced = 0
      offsets.clear()
      for (const c of cand) {
        const el = refs.current[c.i]
        if (el === null || el === undefined) continue
        const isAxis = AXIS.has(anchors[c.i]?.kind ?? '')
        // axis labels carry the picture's scale: they are outside the budget of group labels, but they
        // wait for the flight to land like the rest (critic 5A: Seals' fingerprints and weekdays stood
        // on an empty canvas while the particles were still on their way)
        if (booting) continue
        if (!isAxis && placed.length - blockers - axisPlaced >= max) continue
        const bw = el.offsetWidth
        const bh = el.offsetHeight
        let at: Rect | null = null
        const kind = anchors[c.i]?.kind
        const order =
          kind === 'tick'
            ? TICK_OFFSETS
            : kind === 'row'
              ? ROW_OFFSETS
              : kind === 'branch'
                ? c.x < w / 2
                  ? BRANCH_OFFSETS_LEFT
                  : BRANCH_OFFSETS_RIGHT
                : (KIND_OFFSETS[kind ?? ''] ?? NEAR_OFFSETS)
        const own = discs[c.i] ?? null
        const tries: [number, number][] = []
        if (own !== null) {
          // on its own disc when it fits inside, else just outside it: above, right, below, left
          if (bw <= own.r * 1.7 && bh <= own.r) tries.push([own.x - bw / 2, own.y - bh / 2])
          tries.push(
            [own.x - bw / 2, own.y - own.r - GAP - bh],
            [own.x + own.r + GAP, own.y - bh / 2],
            [own.x - bw / 2, own.y + own.r + GAP],
            [own.x - own.r - GAP - bw, own.y - bh / 2],
          )
        } else {
          // beside the anchor first; an ANSWERS group label may step further out on a leader
          const steps = answer && LEADER.has(kind ?? '') ? [GAP, GAP + 22, GAP + 48] : [GAP]
          for (const gap of steps)
            for (const [ox, oy] of order)
              tries.push([
                ox === 0 ? c.x - bw / 2 : ox > 0 ? c.x + gap : c.x - gap - bw,
                oy === 0 ? c.y - bh / 2 : oy > 0 ? c.y + gap : c.y - gap - bh,
              ])
        }
        for (const [x, y] of tries) {
          const r = { x, y, w: bw, h: bh }
          if (x < minX || y < 4 || x + bw > w - 4 || y + bh > h - 4) continue
          if (placed.some((p) => hit(p, r))) continue
          if (onDisc(r, c.i)) continue
          at = r
          break
        }
        if (at === null) continue
        placed.push(at)
        if (isAxis) axisPlaced++
        next.add(c.i)
        spots.set(c.i, [at.x + at.w / 2, at.y + at.h / 2])
        offsets.set(c.i, [at.x - c.x, at.y - c.y, at.w, at.h])
        el.style.transform = `translate3d(${String(Math.round(at.x))}px, ${String(Math.round(at.y))}px, 0)`
      }
      let k = 0
      refs.current.forEach((el, i) => {
        if (el === null) return
        el.dataset['on'] = next.has(i) ? '1' : '0'
        const key = keyOf(i)
        if (next.has(i) && !fadeIn.has(key)) {
          fadeIn.set(key, e.simTime + (e.motion === 'off' ? 0 : 0.014 * k++))
          fadeOut.delete(key)
        } else if (!next.has(i) && fadeIn.has(key)) {
          // fade out from where the fade-in had got to
          const tin = fadeIn.get(key) ?? e.simTime
          const op = Math.min(1, Math.max(0, (e.simTime - tin) / 0.18))
          fadeIn.delete(key)
          fadeOut.set(key, e.simTime - (1 - op) * 0.12)
        }
      })
      shown.current = next
      fade()
    }
    e.frameListeners.add(update)
    return () => {
      e.frameListeners.delete(update)
    }
  }, [anchors, density, booting, form, answer, dims])

  return (
    <div className={s.labels} aria-hidden="true" data-answer={answer ? '1' : '0'}>
      {answer ? (
        <svg className={s.leaders}>
          {anchors.map((a, i) =>
            LEADER.has(a.kind) ? (
              <line
                key={a.key}
                ref={(el) => {
                  leaders.current[i] = el
                }}
                className={s.leader}
                style={{ opacity: 0 }}
              />
            ) : null,
          )}
        </svg>
      ) : null}
      {anchors.map((a, i) => (
        <div
          key={a.key}
          ref={(el) => {
            refs.current[i] = el
          }}
          className={s.boxLabel}
          data-on="0"
          data-kind={a.kind}
          data-hi={a.hi === true ? '1' : undefined}
        >
          {answer && a.c !== undefined && !AXIS.has(a.kind) ? (
            <i className={s.swatch} style={{ background: cssColour(a.c) }} />
          ) : null}
          <span>{a.label}</span>
          {counts && !NO_COUNT.has(a.kind) ? <em>{sentenceCount(a.count)}</em> : null}
        </div>
      ))}
    </div>
  )
}
