// The Pulse hero scenes on the particle engine (12 §4, 09; phase 6 rework, owner item b7): every scene
// is a layout of the same particles in 3D — the engine's springs, morph flow, bloom and motion modes do
// the rest. Pure functions over the numbers of `GET /api/p6b/pulse/hero` (scenes.ts), deterministic,
// so a film is frame-exact. `move` gives the targets of a scene at a time (flow runs, beams swell,
// the clock's hands turn); the engine follows them on its springs (Engine.drift).
import type { CameraState } from '../../canvas/engine/camera/Camera'
import type { Layout } from '../../canvas/engine/Engine'
import { h01 } from '../../canvas/layouts/anatomyFx'
import type { Hero } from './scenes'

export const HERO_SCENES = ['core', 'flow', 'beams', 'terrain', 'burst', 'clock'] as const
export type HeroScene = (typeof HERO_SCENES)[number]
/** The scenes Auto cycles through (12 §4: Burst lays itself over them at an event). */
export const AUTO_SCENES: HeroScene[] = ['core', 'flow', 'beams', 'terrain']
/** Particles of every scene: one set that morphs from scene to scene. */
export const HERO_N = 9000

/** Palette rows (canvas/engine/palette.ts): text, a lighter accent, the pink accent, data colours. */
const TEXT = 12
const DIM = 17
const PINK = 43
const LESSON = 14

const home = (distance: number, yaw = 0, pitch = 0, panY = 0): CameraState => ({
  target: [0, 0, 0],
  distance,
  yaw,
  pitch,
  fovY: 0.5,
  panX: 0,
  panY,
})

/** A scene's layout and its camera at time `t` (seconds). */
export function heroLayout(scene: HeroScene, hero: Hero, t = 0, now = new Date()): Layout {
  const n = HERO_N
  const target = new Float32Array(n * 4)
  const color = new Uint8Array(n).fill(TEXT)
  const size = new Float32Array(n).fill(1)
  const flags = new Uint16Array(n)
  move(scene, hero, t, target, now)
  let cam = home(6.2)
  switch (scene) {
    case 'core': {
      const core = coreShare(hero)
      for (let i = 0; i < n; i++) {
        const inCore = i < n * core
        color[i] = inCore ? PINK : i % 7 === 0 ? LESSON : TEXT
        size[i] = inCore ? 1.5 : 0.8 + 0.6 * h01(i * 3 + 7)
        // a few points of the core glow as hubs (Points: 2.2× light)
        if (inCore && i % 9 === 0) flags[i] = 1 << 9
      }
      cam = home(5.4, 0, -0.42)
      break
    }
    case 'flow':
      for (let i = 0; i < n; i++) {
        color[i] = (i % 5) % 2 === 0 ? TEXT : DIM
        size[i] = 0.9
      }
      cam = home(5.6, 0.25, -0.1)
      break
    case 'beams': {
      const beams = Math.max(1, hero.beams.length)
      for (let i = 0; i < n; i++) {
        color[i] = (i % beams) % 12
        size[i] = 1.1
        if (i % 23 === 0) flags[i] = 1 << 9
      }
      cam = home(6, 0, -0.08, 0.2)
      break
    }
    case 'terrain':
      for (let i = 0; i < n; i++) {
        color[i] = TEXT
        size[i] = 0.85
      }
      cam = home(6.4, 0.55, -0.5)
      break
    case 'burst':
      for (let i = 0; i < n; i++) {
        color[i] = i % 3 === 0 ? PINK : TEXT
        size[i] = 1 + h01(i * 5 + 1)
        if (i % 17 === 0) flags[i] = 1 << 9
      }
      cam = home(5.6)
      break
    case 'clock':
      for (let i = 0; i < n; i++) {
        const part = clockPart(i)
        color[i] = part === 'arc' ? PINK : part === 'hand' ? TEXT : part === 'tick' ? TEXT : DIM
        size[i] = part === 'hand' ? 1.3 : part === 'tick' ? 1.1 : 0.8
      }
      cam = home(7.4)
      break
  }
  return {
    count: n,
    dataCount: n,
    target,
    color,
    size,
    flags,
    home: cam,
    baseSize: 2.4,
    radius: 2.2,
  }
}

/** Share of the particles in the core: more tokens per minute, a fuller, brighter core (12 §4). */
export function coreShare(hero: Hero): number {
  return Math.min(0.3, 0.06 + hero.core.tokens_per_min / 40_000)
}

/** Which part of the dial particle `i` belongs to. */
export function clockPart(i: number): 'ring' | 'tick' | 'hand' | 'arc' {
  const k = i / HERO_N
  return k < 0.35 ? 'ring' : k < 0.55 ? 'tick' : k < 0.7 ? 'hand' : 'arc'
}

/** The targets of a scene at time `t` (x y z alpha per particle) into `out`. */
export function move(scene: HeroScene, hero: Hero, t: number, out: Float32Array, now = new Date()): void {
  const n = out.length / 4
  const put = (i: number, x: number, y: number, z: number, a = 1): void => {
    out[i * 4] = x
    out[i * 4 + 1] = y
    out[i * 4 + 2] = z
    out[i * 4 + 3] = a
  }
  switch (scene) {
    case 'core': {
      // a torus of points around a softly glowing core; the ring is denser with more live sessions,
      // and with recalls points shoot from the ring into the core
      const core = coreShare(hero)
      const spread = 0.12 + Math.min(0.25, hero.core.sessions_live * 0.04)
      const shoot = Math.min(0.08, hero.core.recalls_last_min * 0.01)
      for (let i = 0; i < n; i++) {
        const a = h01(i) * Math.PI * 2 + t * (0.08 + 0.05 * h01(i * 7))
        if (i < n * core) {
          const r = 0.42 * Math.cbrt(h01(i * 3 + 1))
          const ph = Math.acos(2 * h01(i * 5 + 2) - 1)
          const pulse = 1 + 0.05 * Math.sin(t * 2.4)
          put(
            i,
            r * Math.sin(ph) * Math.cos(a) * pulse,
            r * Math.cos(ph) * pulse,
            r * Math.sin(ph) * Math.sin(a) * pulse,
          )
          continue
        }
        const tube = h01(i * 11 + 3) * Math.PI * 2
        const rr = spread * Math.sqrt(h01(i * 13 + 4))
        let R = 1.55 + rr * Math.cos(tube)
        // a recall: a few points leave the ring for the core and come back
        if (h01(i * 17 + 5) < shoot) R *= 0.3 + 0.7 * Math.abs(Math.cos(t * 0.9 + h01(i) * 6))
        put(i, R * Math.cos(a), rr * Math.sin(tube) * 0.8, R * Math.sin(a))
      }
      break
    }
    case 'flow': {
      // wide curving bands flowing on a diagonal (zebra); speed = ingest, width = the week's growth
      const bands = 5
      const grow = hero.flow.growth_prev_7d > 0 ? hero.flow.growth_7d / hero.flow.growth_prev_7d : 1
      const width = Math.min(0.32, 0.12 + 0.06 * grow)
      const speed = 0.12 + Math.min(0.5, hero.flow.ingest_per_min * 0.02)
      for (let i = 0; i < n; i++) {
        const b = i % bands
        const u = (h01(i * 3 + 2) + t * speed * (0.8 + 0.4 * h01(i * 5))) % 1
        const x = -3.2 + 6.4 * u
        const across = (h01(i * 7 + 1) - 0.5) * width
        const y = (b - (bands - 1) / 2) * 0.42 + 0.35 * Math.sin(x * 0.9 + b * 0.8) + x * 0.22 + across
        const z = (b - 2) * 0.25 + 0.3 * Math.cos(x * 0.6 + b) + across * 0.5
        // fade in and out at the ends of the band, never a pop
        put(i, x, y, z, Math.sin(Math.PI * u))
      }
      break
    }
    case 'beams': {
      // one vertical beam per active agent, height = its tokens of the last five minutes; they swell
      const beams = hero.beams.length === 0 ? [{ tokens_5m: 0 }] : hero.beams
      const most = Math.max(1, ...beams.map((b) => b.tokens_5m))
      const cnt = beams.length
      for (let i = 0; i < n; i++) {
        const b = i % cnt
        const tall = 0.25 + 2.6 * ((beams[b]?.tokens_5m ?? 0) / most)
        const swell = 1 + 0.08 * Math.sin(t * 1.3 + b * 1.7)
        const x = (b - (cnt - 1) / 2) * Math.min(1.1, 4.4 / cnt)
        const r = 0.05 * Math.sqrt(h01(i * 3 + 5))
        const a = h01(i * 7 + 2) * Math.PI * 2
        const k = h01(i * 11 + 3)
        // more light at the foot, a soft top
        const y = -1.4 + tall * swell * Math.pow(k, 0.8)
        put(i, x + r * Math.cos(a), y, r * Math.sin(a), 1 - 0.6 * k)
      }
      break
    }
    case 'terrain': {
      // a landscape of points: x = day (90 days), depth = space, height = activity of that day
      const tr = hero.terrain
      const days = Math.max(1, tr.days.length)
      const rows = Math.max(1, tr.spaces.length)
      const most = Math.max(1, ...tr.cells)
      const cols = 120
      const lines = Math.ceil(n / cols)
      for (let i = 0; i < n; i++) {
        const cx = i % cols
        const cz = Math.floor(i / cols)
        const fx = cx / (cols - 1)
        const fz = cz / Math.max(1, lines - 1)
        // smooth heights: the cells sampled bilinearly
        const dx = fx * (days - 1)
        const dz = fz * (rows - 1)
        const x0 = Math.floor(dx)
        const z0 = Math.floor(dz)
        const cell = (d: number, r: number): number =>
          (tr.cells[Math.min(rows - 1, r) * days + Math.min(days - 1, d)] ?? 0) / most
        const tx = dx - x0
        const tz = dz - z0
        const v =
          cell(x0, z0) * (1 - tx) * (1 - tz) +
          cell(x0 + 1, z0) * tx * (1 - tz) +
          cell(x0, z0 + 1) * (1 - tx) * tz +
          cell(x0 + 1, z0 + 1) * tx * tz
        put(i, -2.8 + 5.6 * fx, -0.8 + 1.6 * Math.sqrt(v), -1.6 + 3.2 * fz, 0.55 + 0.45 * Math.sqrt(v))
      }
      break
    }
    case 'burst': {
      // a star-shaped burst of light from the centre: twelve rays, short
      const rays = 12
      for (let i = 0; i < n; i++) {
        const r = i % rays
        const a = (r / rays) * Math.PI * 2 + (h01(i * 3) - 0.5) * 0.08
        const k = h01(i * 5 + 1)
        const len = (0.2 + 2.4 * Math.pow(k, 0.6)) * (r % 2 === 0 ? 1 : 0.6)
        const z = (h01(i * 7 + 2) - 0.5) * 0.3
        put(i, Math.cos(a) * len, Math.sin(a) * len, z, 1 - 0.7 * k)
      }
      break
    }
    case 'clock': {
      // a finely drawn dial: ring, 60 ticks (12 long), hour and minute hands at now, and an arc of the
      // day's activity (hours with tokens light up)
      const hours = now.getHours() + now.getMinutes() / 60
      const minutes = now.getMinutes() + now.getSeconds() / 60
      for (let i = 0; i < n; i++) {
        const part = clockPart(i)
        const k = h01(i * 3 + 1)
        if (part === 'ring') {
          const a = k * Math.PI * 2
          const r = 1.9 + (h01(i * 5) - 0.5) * 0.02
          put(i, r * Math.cos(a), r * Math.sin(a), 0, 0.6)
        } else if (part === 'tick') {
          const tick = i % 60
          const a = Math.PI / 2 - (tick / 60) * Math.PI * 2
          const long = tick % 5 === 0
          const r = 1.86 - k * (long ? 0.22 : 0.08)
          put(i, r * Math.cos(a), r * Math.sin(a), 0, long ? 1 : 0.6)
        } else if (part === 'hand') {
          const hourHand = i % 2 === 0
          const a = Math.PI / 2 - (hourHand ? (hours % 12) / 12 : minutes / 60) * Math.PI * 2
          const r = k * (hourHand ? 1.0 : 1.5)
          put(i, r * Math.cos(a), r * Math.sin(a), 0.01, 1)
        } else {
          // the arc: 24 hours around the dial, just outside the ring, as thick as the hour's share
          const tr = hero.terrain
          const last = tr.days.length - 1
          const today = Math.max(0, ...tr.cells.filter((_, j) => j % Math.max(1, tr.days.length) === last))
          const h = Math.floor(k * 24)
          const on = h <= Math.floor(hours) ? 1 : 0.15
          const a = Math.PI / 2 - k * Math.PI * 2
          const r = 2.08 + (h01(i * 9) - 0.5) * 0.06 * (1 + Math.min(3, today))
          put(i, r * Math.cos(a), r * Math.sin(a), 0, on)
        }
      }
      break
    }
  }
}

/** The terrain's peak labels in world space (boxed labels at the peaks, 12 §4). */
export function terrainPeaks(hero: Hero): { x: number; y: number; z: number; text: string }[] {
  const tr = hero.terrain
  const days = Math.max(1, tr.days.length)
  const rows = Math.max(1, tr.spaces.length)
  const most = Math.max(1, ...tr.cells)
  return tr.peaks.slice(0, 4).map((p) => {
    const d = Math.max(0, tr.days.indexOf(p.day))
    let r = 0
    let best = -1
    for (let k = 0; k < rows; k++) {
      const v = tr.cells[k * days + d] ?? 0
      if (v > best) {
        best = v
        r = k
      }
    }
    const v = Math.max(0, best) / most
    return {
      x: -2.8 + 5.6 * (d / Math.max(1, days - 1)),
      y: -0.8 + 1.6 * Math.sqrt(v) + 0.25,
      z: -1.6 + 3.2 * (r / Math.max(1, rows - 1)),
      text: p.label,
    }
  })
}

/** Which scene Auto shows `t` seconds after it started (12 §4: every 45 s, Core → Flow → Beams →
 *  Terrain), and whether a switch is due now. */
export function autoScene(t: number, every = 45): HeroScene {
  return AUTO_SCENES[Math.floor(Math.max(0, t) / every) % AUTO_SCENES.length] ?? 'core'
}
