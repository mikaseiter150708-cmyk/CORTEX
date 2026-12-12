// The Pulse hero band (12 §4): the four scenes Core, Flow, Beams and Terrain as point sets of one
// fixed size, "Auto" switching every 45 s with a morph between two sets, and the Burst laid over it
// at an event (new lesson, block stamped, budget reached). Pure functions over the numbers of
// `GET /api/p6b/pulse/hero`; the particle scenes are in `particles.ts` and `HeroScene.tsx`. Every frame holds all points, so a
// morph never shows an empty frame (12 test 15).
import { z } from 'zod'

export const Hero = z.object({
  core: z.object({ tokens_per_min: z.number(), sessions_live: z.number(), recalls_last_min: z.number() }),
  flow: z.object({ ingest_per_min: z.number(), growth_7d: z.number(), growth_prev_7d: z.number() }),
  beams: z.array(z.object({ agent: z.string(), label: z.string(), tokens_5m: z.number() })),
  terrain: z.object({
    days: z.array(z.string()),
    spaces: z.array(z.string()),
    cells: z.array(z.number()),
    peaks: z.array(z.object({ day: z.string(), total: z.number(), label: z.string() })),
  }),
  events: z.array(z.object({ kind: z.string(), at: z.number(), line: z.string() })),
  cursor: z.number(),
  auto_seconds: z.number(),
})
export type Hero = z.infer<typeof Hero>

export const SCENES = ['core', 'flow', 'beams', 'terrain'] as const
export type Scene = (typeof SCENES)[number]

/** One slot of Auto, ms (12 §4). */
export const AUTO_MS = 45_000
/** The morph at the end of a slot, ms. */
export const MORPH_MS = 1_600
/** How long a Burst stays over the scene, ms. */
export const BURST_MS = 1_200
/** Points of every scene. */
export const POINTS = 2_400

/** Which scene Auto shows `t` ms after it started, and how far the morph into the next one is. */
export function autoAt(t: number): { from: Scene; to: Scene; k: number } {
  const slot = Math.floor(Math.max(0, t) / AUTO_MS)
  const within = Math.max(0, t) - slot * AUTO_MS
  const from = SCENES[slot % SCENES.length] ?? 'core'
  const to = SCENES[(slot + 1) % SCENES.length] ?? 'core'
  const start = AUTO_MS - MORPH_MS
  if (within < start) return { from, to: from, k: 0 }
  const x = (within - start) / MORPH_MS
  return { from, to, k: x * x * (3 - 2 * x) }
}

/** The event whose Burst shows at `now`, if any (12 tests 11, 12). */
export function burstAt(events: Hero['events'], now: number): Hero['events'][number] | null {
  let hit: Hero['events'][number] | null = null
  for (const e of events) if (now >= e.at && now - e.at < BURST_MS) hit = e
  return hit
}

/** A deterministic number in [0, 1) for point `i` (no randomness: films are frame-exact). */
function h(i: number, salt: number): number {
  const x = Math.sin(i * 12.9898 + salt * 78.233) * 43758.5453
  return x - Math.floor(x)
}

/** The points of a scene in the unit square (x right, y up), `POINTS` × 2. */
export function scenePoints(scene: Scene, hero: Hero): Float32Array {
  const out = new Float32Array(POINTS * 2)
  const put = (i: number, x: number, y: number): void => {
    out[i * 2] = x
    out[i * 2 + 1] = y
  }
  switch (scene) {
    case 'core': {
      // a ring around the core; denser with more live sessions, the core part brighter with tokens
      const ring = 0.32
      const spread = 0.02 + Math.min(0.06, hero.core.sessions_live * 0.01)
      for (let i = 0; i < POINTS; i++) {
        const inCore = i < POINTS * Math.min(0.3, 0.05 + hero.core.tokens_per_min / 20_000)
        const a = h(i, 1) * Math.PI * 2
        const r = inCore ? h(i, 2) * 0.08 : ring + (h(i, 3) - 0.5) * spread * 2
        put(i, 0.5 + r * Math.cos(a), 0.5 + r * Math.sin(a) * 0.62)
      }
      break
    }
    case 'flow': {
      // diagonal bands; their width follows the week's growth
      const bands = 5
      const grow = hero.flow.growth_prev_7d > 0 ? hero.flow.growth_7d / hero.flow.growth_prev_7d : 1
      const width = Math.min(0.09, 0.03 + 0.02 * grow)
      for (let i = 0; i < POINTS; i++) {
        const b = i % bands
        const t = h(i, 4)
        const off = (b + 0.5) / bands + (h(i, 5) - 0.5) * width
        put(i, t, (off + t * 0.6) % 1)
      }
      break
    }
    case 'beams': {
      // one beam per active agent, its height = its tokens of the last five minutes
      const beams = hero.beams.length === 0 ? [{ tokens_5m: 0 }] : hero.beams
      const most = Math.max(1, ...beams.map((b) => b.tokens_5m))
      for (let i = 0; i < POINTS; i++) {
        const b = i % beams.length
        const tall = 0.06 + 0.84 * ((beams[b]?.tokens_5m ?? 0) / most)
        const x = (b + 0.5) / beams.length + (h(i, 6) - 0.5) * 0.015
        put(i, x, 0.05 + h(i, 7) * tall)
      }
      break
    }
    case 'terrain': {
      // a point grid: x = day, depth = space, height = records of that day and space
      const t = hero.terrain
      const days = Math.max(1, t.days.length)
      const rows = Math.max(1, t.spaces.length)
      const most = Math.max(1, ...t.cells)
      for (let i = 0; i < POINTS; i++) {
        const d = i % days
        const r = Math.floor(i / days) % rows
        const v = t.cells[r * days + d] ?? 0
        const depth = (r + 0.5) / rows
        put(
          i,
          0.04 + 0.92 * (d / Math.max(1, days - 1)) * (0.8 + 0.2 * depth),
          0.1 + 0.5 * depth + 0.35 * (v / most),
        )
      }
      break
    }
  }
  return out
}

/** Between two point sets: `k` = 0 is `a`, 1 is `b`. Same length in, same length out. */
export function mix(a: Float32Array, b: Float32Array, k: number): Float32Array {
  const out = new Float32Array(a.length)
  for (let i = 0; i < a.length; i++) out[i] = (a[i] ?? 0) + ((b[i] ?? 0) - (a[i] ?? 0)) * k
  return out
}

/** The terrain's peak labels, positioned like the points of their day (boxed labels, 12 §4). */
export function peakLabels(hero: Hero): { x: number; y: number; text: string }[] {
  const t = hero.terrain
  const days = Math.max(1, t.days.length)
  const most = Math.max(1, ...t.peaks.map((p) => p.total))
  return t.peaks.map((p) => {
    const d = Math.max(0, t.days.indexOf(p.day))
    return { x: 0.04 + 0.92 * (d / Math.max(1, days - 1)), y: 0.62 + 0.3 * (p.total / most), text: p.label }
  })
}
