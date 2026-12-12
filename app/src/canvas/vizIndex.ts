// Mutable canvas index outside React state (hover and labels update per frame without re-rendering):
// id columns from the worker, the current layout's targets and bounds, an excerpt cache.
import { vizText, type VizTextItem } from '../lib/api'
import type { Engine, Layout } from './engine/Engine'
import type { AnatomyFxInfo } from './workers/viz.worker'

export const vizIndex = {
  engine: null as Engine | null,
  /** the layout on screen (demos re-use it) */
  layout: null as Layout | null,
  refs: new Float64Array(0) as Float64Array,
  layers: new Uint8Array(0) as Uint8Array,
  t: new Float32Array(0) as Float32Array,
  source: new Uint8Array(0) as Uint8Array,
  seal: new Uint8Array(0) as Uint8Array,
  /** current layout targets, 4 floats per particle */
  target: new Float32Array(0) as Float32Array,
  /** pointer over the canvas in CSS pixels (labels near it brighten, 09 §9.6), null when it is away */
  pointer: null as [number, number] | null,
  /** engine time the boot started (heartbeat dot, 09 §9.1) */
  bootT0: 0,
  /** the next form change is an undo: the morph runs backwards (09 §8.4); the canvas resets it */
  reverseNext: false,
  /** further engines the film clock steps with the canvas's (the Pulse hero scenes) */
  filmEngines: new Set<Engine>(),
  /** anatomy (phase 6 polish): the per-node bytes and what the polish needs beside them */
  aux: null as Uint8Array | null,
  anatomyFx: null as AnatomyFxInfo | null,
  /** read the record again and lay out the form on screen (the first import grows the brain, 08 §5.34) */
  reload: null as (() => void) | null,
  /** world bounds of the current form */
  bounds: { min: [0, 0, 0] as [number, number, number], max: [0, 0, 0] as [number, number, number] },
}

/** World bounds of the visible targets (alpha > 0). */
/** Bounds of the visible data points; `dataCount` leaves out the anatomy's structure nodes behind the
 *  data, which keep their place (and light) in every form and must not widen a form's frame. */
export function computeBounds(target: Float32Array, dataCount = target.length / 4): typeof vizIndex.bounds {
  const min: [number, number, number] = [Infinity, Infinity, Infinity]
  const max: [number, number, number] = [-Infinity, -Infinity, -Infinity]
  for (let i = 0; i < Math.min(target.length, dataCount * 4); i += 4) {
    if ((target[i + 3] ?? 0) <= 0) continue
    for (let a = 0; a < 3; a++) {
      const v = target[i + a] ?? 0
      if (v < (min[a] ?? 0)) min[a] = v
      if (v > (max[a] ?? 0)) max[a] = v
    }
  }
  if (!Number.isFinite(min[0])) return { min: [0, 0, 0], max: [0, 0, 0] }
  return { min, max }
}

// LRU of excerpts (09 §1.3; spec 20 §3.3: at most 2,000 entries and 4 MB)
const cache = new Map<string, VizTextItem>()
const LIMIT = 2000
const LIMIT_BYTES = 4 * 1024 * 1024
let cacheBytes = 0

/** Bytes an excerpt holds: its strings at two bytes per character plus the object itself. */
export function textBytes(it: VizTextItem): number {
  let n = 64
  for (const v of Object.values(it)) if (typeof v === 'string') n += 2 * v.length
  return n
}

/** Put an excerpt into the cache and drop the least recently used ones beyond the two limits. */
export function cacheText(key: string, item: VizTextItem): void {
  const old = cache.get(key)
  if (old !== undefined) {
    cacheBytes -= textBytes(old)
    cache.delete(key)
  }
  cache.set(key, item)
  cacheBytes += textBytes(item)
  while (cache.size > LIMIT || (cacheBytes > LIMIT_BYTES && cache.size > 1)) {
    const first = cache.keys().next().value
    if (first === undefined) break
    const gone = cache.get(first)
    if (gone !== undefined) cacheBytes -= textBytes(gone)
    cache.delete(first)
  }
}

/** Entries and bytes in the excerpt cache (tests, `window.__cortexMemory`). */
export function textCacheSize(): { entries: number; bytes: number } {
  return { entries: cache.size, bytes: cacheBytes }
}

export async function textFor(oid: number): Promise<VizTextItem | null> {
  const layer = vizIndex.layers[oid]
  const ref = vizIndex.refs[oid]
  if (layer === undefined || ref === undefined) return null
  const key = `${String(layer)}:${String(ref)}`
  const hit = cache.get(key)
  if (hit !== undefined) {
    cache.delete(key)
    cache.set(key, hit)
    return hit
  }
  const items = await vizText([[layer, ref]])
  const item = items[0] ?? null
  if (item !== null) cacheText(key, item)
  return item
}

/** Records inside a time window in corpus days (the canvas counter while scrubbing, 09 §9.21). */
/** Originals inside the window and how many sources they come from. */
export function windowStats(lo: number, hi: number): { count: number; sources: number } {
  const t = vizIndex.t
  const layers = vizIndex.layers
  const seen = new Set<number>()
  let n = 0
  for (let i = 0; i < t.length; i++) {
    if (layers[i] !== 0) continue
    const v = t[i] ?? 0
    if (v >= lo && v <= hi) {
      n++
      seen.add(vizIndex.source[i] ?? 0)
    }
  }
  return { count: n, sources: seen.size }
}

export function countInWindow(lo: number, hi: number): number {
  let n = 0
  const t = vizIndex.t
  const layers = vizIndex.layers
  for (let i = 0; i < t.length; i++) {
    if (layers[i] !== 0) continue
    const v = t[i] ?? 0
    if (v >= lo && v <= hi) n++
  }
  return n
}
