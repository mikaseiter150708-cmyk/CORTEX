// Animations of phase 6 (09 §9.11–§9.13, §9.22, §9.23) as pure timelines: given the time since the
// start (ms) and the motion mode, what is to be drawn. The DOM ones (beam, proof fold, error
// flicker) are drawn by `Motion.tsx`; the seal crystallisation and the screensaver flight belong to
// the particle engine, which reads `sealPhase` and `flightPath` from here.

export type MotionMode = 'full' | 'calm' | 'off'

const clamp = (x: number, a = 0, b = 1): number => Math.min(b, Math.max(a, x))
/** `a[i]`, or `d` outside the array. */
const at = <T>(a: readonly T[], i: number, d: T): T => a[i] ?? d
type V3 = [number, number, number]
const Z: V3 = [0, 0, 0]
const smooth = (x: number): number => {
  const t = clamp(x)
  return t * t * (3 - 2 * t)
}

// ---------------------------------------------------------------- 9.23 error flicker

const FLICKER_T = [0, 40, 90, 150, 260, 420]
const FLICKER_A = [1, 0.2, 0.9, 0.1, 0.7, 1]

/** Opacity of the affected line `t` ms into the flicker; `null` when it is over. */
export function flicker(t: number, mode: MotionMode): number | null {
  if (mode === 'off' || t < 0) return null
  if (mode === 'calm') return t < 200 ? 0.4 : null
  if (t >= at(FLICKER_T, FLICKER_T.length - 1, 0)) return null
  let i = 0
  while (i + 1 < FLICKER_T.length && at(FLICKER_T, i + 1, 0) <= t) i++
  const t0 = at(FLICKER_T, i, 0)
  const t1 = at(FLICKER_T, i + 1, 0)
  const a0 = at(FLICKER_A, i, 0)
  const a1 = at(FLICKER_A, i + 1, 0)
  return a0 + ((a1 - a0) * (t - t0)) / (t1 - t0)
}

/** Web Animations keyframes of the flicker (the same numbers). */
export function flickerKeyframes(mode: MotionMode): { frames: Keyframe[]; duration: number } | null {
  if (mode === 'off') return null
  if (mode === 'calm')
    return {
      frames: [
        { opacity: 1, offset: 0 },
        { opacity: 0.4, offset: 0.1 },
        { opacity: 0.4, offset: 0.9 },
        { opacity: 1, offset: 1 },
      ],
      duration: 220,
    }
  const end = at(FLICKER_T, FLICKER_T.length - 1, 0)
  return {
    frames: FLICKER_T.map((t, i) => ({ opacity: at(FLICKER_A, i, 0), offset: t / end })),
    duration: end,
  }
}

/** At most once every 10 s per source (09 §9.23). */
export class FlickerGate {
  private last = new Map<string, number>()
  allow(source: string, now: number): boolean {
    const t = this.last.get(source)
    if (t !== undefined && now - t < 10_000) return false
    this.last.set(source, now)
    return true
  }
}

// ---------------------------------------------------------------- 9.12 time stamp beam

export interface Beam {
  /** Height of the beam as a share of the way up (0–1). */
  height: number
  /** Overall opacity. */
  opacity: number
  /** The beam is faded from the bottom up to this share. */
  fadeFrom: number
  /** The status word shows CONFIRMED (split-flap runs 0–900 ms in Full). */
  confirmed: boolean
}

export function beam(t: number, mode: MotionMode): Beam | null {
  if (mode === 'off') return null
  if (mode === 'calm') {
    if (t < 0 || t >= 400) return null
    return { height: 1, opacity: 1 - t / 400, fadeFrom: 0, confirmed: true }
  }
  if (t < 0 || t >= 1280) return null
  const height = smooth(t / 280)
  // a slight flicker of ±5 % while it holds (deterministic, so films repeat)
  const hold = t >= 280 && t < 680 ? 1 + 0.05 * Math.sin(t / 23) : 1
  const fadeFrom = t < 680 ? 0 : smooth((t - 680) / 600)
  return { height, opacity: clamp(hold, 0, 1.05), fadeFrom, confirmed: t >= 900 }
}

// ---------------------------------------------------------------- 9.13 proof folds

export interface Fold {
  phase: 'lift' | 'fold-top' | 'fold-bottom' | 'seal' | 'fly' | 'done'
  /** Scale of the entry's point / card (2D: 1 → 2.5 while lifting). */
  lift: number
  /** rotateX of the upper third, degrees (0 → −180). */
  top: number
  /** rotateX of the lower third, degrees (0 → 180). */
  bottom: number
  /** The square has become the seal (0–1). */
  seal: number
  /** Position along the arc to the Activity icon (0–1); `null` without flight. */
  fly: number | null
  /** Others dim to 30 % while it runs. */
  dim: number
}

export function proofFold(t: number, mode: MotionMode): Fold | null {
  if (t < 0) return null
  if (mode === 'off') return null
  if (mode === 'calm') {
    if (t >= 600) return { phase: 'done', lift: 1, top: -180, bottom: 180, seal: 1, fly: null, dim: 1 }
    return { phase: 'seal', lift: 1, top: 0, bottom: 0, seal: smooth(t / 600), fly: null, dim: 1 }
  }
  if (t >= 1800) return { phase: 'done', lift: 1, top: -180, bottom: 180, seal: 1, fly: 1, dim: 1 }
  const lift = 1 + 1.5 * smooth(t / 300)
  const top = -180 * smooth((t - 300) / 300)
  const bottom = 180 * smooth((t - 600) / 300)
  const seal = smooth((t - 900) / 300)
  const fly = t >= 1200 ? smooth((t - 1200) / 600) : null
  const phase: Fold['phase'] =
    t < 300 ? 'lift' : t < 600 ? 'fold-top' : t < 900 ? 'fold-bottom' : t < 1200 ? 'seal' : 'fly'
  return { phase, lift, top, bottom, seal, fly, dim: 0.3 }
}

/** A point on the arc from `a` to `b` (spring-like bow upwards), for the flying seal. */
export function arc(a: [number, number], b: [number, number], p: number): [number, number] {
  const mx = (a[0] + b[0]) / 2
  const my = Math.min(a[1], b[1]) - Math.abs(b[0] - a[0]) * 0.35
  const u = 1 - p
  return [u * u * a[0] + 2 * u * p * mx + p * p * b[0], u * u * a[1] + 2 * u * p * my + p * p * b[1]]
}

// ---------------------------------------------------------------- 9.11 seal crystallisation

export type SealPhase = 'glow' | 'pull' | 'crystal' | 'chain' | 'release' | 'done'

/** The phase of the midnight seal and its progress 0–1 (4,200 ms Full, 1,200 ms Calm). */
export function sealPhase(t: number, mode: MotionMode): { phase: SealPhase; p: number } | null {
  if (mode === 'off' || t < 0) return null
  if (mode === 'calm') {
    if (t >= 1200) return { phase: 'done', p: 1 }
    return t < 600 ? { phase: 'glow', p: t / 600 } : { phase: 'chain', p: (t - 600) / 600 }
  }
  const steps: [SealPhase, number, number][] = [
    ['glow', 0, 300],
    ['pull', 300, 1500],
    ['crystal', 1500, 2100],
    ['chain', 2100, 3000],
    ['release', 3000, 4200],
  ]
  for (const [phase, a, b] of steps) if (t < b) return { phase, p: (t - a) / (b - a) }
  return { phase: 'done', p: 1 }
}

/** Points on the 18 edges of the hexagonal double pyramid (height 0.36, radius 0.14), evenly. */
export function crystalPoints(n: number): [number, number, number][] {
  const h = 0.18
  const r = 0.14
  const ring: [number, number, number][] = Array.from({ length: 6 }, (_, i) => {
    const a = (i / 6) * Math.PI * 2
    return [r * Math.cos(a), 0, r * Math.sin(a)]
  })
  const top: [number, number, number] = [0, h, 0]
  const bottom: [number, number, number] = [0, -h, 0]
  const edges: [[number, number, number], [number, number, number]][] = []
  for (let i = 0; i < 6; i++) {
    edges.push([at(ring, i, Z), at(ring, (i + 1) % 6, Z)])
    edges.push([at(ring, i, Z), top])
    edges.push([at(ring, i, Z), bottom])
  }
  const out: [number, number, number][] = []
  for (let k = 0; k < n; k++) {
    const e = at(edges, k % 18, [Z, Z] as [V3, V3])
    const s = (Math.floor(k / 18) + 0.5) / Math.ceil(n / 18)
    out.push([
      e[0][0] + (e[1][0] - e[0][0]) * s,
      e[0][1] + (e[1][1] - e[0][1]) * s,
      e[0][2] + (e[1][2] - e[0][2]) * s,
    ])
  }
  return out
}

// ---------------------------------------------------------------- 9.22 screensaver

export const IDLE_AFTER_MS = 120_000
export const QUOTE_EVERY_MS = 12_000
export const QUOTE_SHOW_MS = 6_000

/** The screensaver runs after 120 s without input, never in Off. */
export function idle(sinceInputMs: number, mode: MotionMode, visible: boolean): boolean {
  return visible && mode !== 'off' && sinceInputMs >= IDLE_AFTER_MS
}

/** Is an old thought shown `t` ms into the flight, and which one (index)? */
export function quoteAt(t: number): number | null {
  if (t < QUOTE_EVERY_MS) return null
  const k = Math.floor(t / QUOTE_EVERY_MS)
  return t - k * QUOTE_EVERY_MS < QUOTE_SHOW_MS ? k - 1 : null
}

/** Mulberry32: a small seeded random, so a day's flight is the same each time. */
export function rng(seed: number): () => number {
  let a = seed >>> 0
  return () => {
    a = (a + 0x6d2b79f5) >>> 0
    let t = a
    t = Math.imul(t ^ (t >>> 15), t | 1)
    t ^= t + Math.imul(t ^ (t >>> 7), t | 61)
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296
  }
}

/** 8 hubs drawn without replacement, weighted by hub score, seeded per day. */
export function pickHubs<T extends { hub: number }>(hubs: T[], seed: number, n = 8): T[] {
  const r = rng(seed)
  const left = hubs.filter((h) => h.hub > 0)
  const out: T[] = []
  while (out.length < n && left.length > 0) {
    const total = left.reduce((a, h) => a + h.hub, 0)
    let x = r() * total
    let i = 0
    while (i < left.length - 1 && x >= (left[i]?.hub ?? 0)) {
      x -= left[i]?.hub ?? 0
      i++
    }
    const [took] = left.splice(i, 1)
    if (took === undefined) break
    out.push(took)
  }
  return out
}

const sub = (a: V3, b: V3): V3 => [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
const len = (a: V3): number => Math.hypot(a[0], a[1], a[2])

/** Centripetal Catmull–Rom (α = 0.5) through `pts`, `samples` points per segment. */
export function catmullRom(pts: V3[], samples = 16, alpha = 0.5): V3[] {
  if (pts.length < 2) return pts.slice()
  const p = [at(pts, 0, Z), ...pts, at(pts, pts.length - 1, Z)]
  const out: V3[] = []
  for (let i = 0; i + 3 < p.length; i++) {
    const [p0, p1, p2, p3] = [at(p, i, Z), at(p, i + 1, Z), at(p, i + 2, Z), at(p, i + 3, Z)]
    const t0 = 0
    const t1 = t0 + Math.max(len(sub(p1, p0)) ** alpha, 1e-6)
    const t2 = t1 + Math.max(len(sub(p2, p1)) ** alpha, 1e-6)
    const t3 = t2 + Math.max(len(sub(p3, p2)) ** alpha, 1e-6)
    for (let s = 0; s < samples; s++) {
      const t = t1 + ((t2 - t1) * s) / samples
      const lerp = (a: V3, b: V3, ta: number, tb: number): V3 => {
        const w = (t - ta) / (tb - ta)
        return [a[0] + (b[0] - a[0]) * w, a[1] + (b[1] - a[1]) * w, a[2] + (b[2] - a[2]) * w]
      }
      const a1 = lerp(p0, p1, t0, t1)
      const a2 = lerp(p1, p2, t1, t2)
      const a3 = lerp(p2, p3, t2, t3)
      const b1 = lerp(a1, a2, t0, t2)
      const b2 = lerp(a2, a3, t1, t3)
      out.push(lerp(b1, b2, t1, t2))
    }
  }
  out.push(at(pts, pts.length - 1, Z))
  return out
}

/** Arc-length parametrisation: the point after `dist` units along the path (0.08 units/s). */
export function along(path: V3[], dist: number): V3 {
  if (path.length === 0) return [0, 0, 0]
  let d = Math.max(0, dist)
  for (let i = 0; i + 1 < path.length; i++) {
    const seg = len(sub(at(path, i + 1, Z), at(path, i, Z)))
    if (d <= seg && seg > 0) {
      const w = d / seg
      const a = at(path, i, Z)
      const b = at(path, i + 1, Z)
      return [a[0] + (b[0] - a[0]) * w, a[1] + (b[1] - a[1]) * w, a[2] + (b[2] - a[2]) * w]
    }
    d -= seg
  }
  return at(path, path.length - 1, Z)
}

/** Camera position and look-at `t` ms into the flight (look-at 0.8 s ahead). */
export function flightPath(path: V3[], t: number): { eye: V3; target: V3 } {
  const v = 0.08 / 1000
  return { eye: along(path, t * v), target: along(path, (t + 800) * v) }
}

/** The entry's excerpt as the card's three lines (one per third that folds), by whole words. */
export function cardLines(text: string, width = 30): [string, string, string] {
  const out: string[] = ['']
  for (const w of text.split(/\s+/).filter((x) => x !== '')) {
    const cur = out[out.length - 1] ?? ''
    if (cur === '' || cur.length + 1 + w.length <= width) out[out.length - 1] = cur === '' ? w : `${cur} ${w}`
    else if (out.length < 3) out.push(w)
    else {
      out[2] = `${(out[2] ?? '').slice(0, width - 1)}…`
      break
    }
  }
  return [out[0] ?? '', out[1] ?? '', out[2] ?? '']
}
