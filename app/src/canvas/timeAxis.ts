// The record's time axis for the canvas overlays (histogram, scrub demo), cached per snapshot.
import { buildAxis, type TimeAxis } from './layouts/axis'
import { vizIndex } from './vizIndex'

export type { TimeAxis }

let cache: { t: Float32Array; width: number; axis: TimeAxis } | null = null

/** The axis of the record's originals (cached per snapshot and width). */
export function recordAxis(width: number): TimeAxis | null {
  if (cache !== null && cache.t === vizIndex.t && cache.width === width) return cache.axis
  const ts: number[] = []
  vizIndex.t.forEach((v, i) => {
    if (vizIndex.layers[i] === 0) ts.push(v)
  })
  if (ts.length === 0) return null
  ts.sort((a, b) => a - b)
  const axis = buildAxis(ts, width)
  cache = { t: vizIndex.t, width, axis }
  return axis
}
