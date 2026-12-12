// A time axis over the whole record with broken gaps (08 §4.5 "activity over the whole time"): stretches
// with entries keep their share of the width; every gap longer than 30 days shrinks to a short break.
// So a few entries months after the rest (live captures today, a record from years ago) stay on the axis
// and reachable, without squeezing the dense months into a corner. Pure: used by the worker's forms
// (Ribbon, Folders) and by the histogram, so all time axes agree.

export interface TimeAxis {
  lo: number
  hi: number
  width: number
  /** x in [0, width] for a day */
  x: (t: number) => number
  /** day for an x in [0, width] */
  t: (x: number) => number
  /** x of the break marks */
  breaks: number[]
  /** the stretches with entries, in days (ticks belong only inside them) */
  segments: [number, number][]
}

const GAP_DAYS = 30
const BREAK_FRAC = 8 / 240 // a break is as wide as 8 px of the 240-px histogram

export function buildAxis(sorted: number[], width: number): TimeAxis {
  const breakW = BREAK_FRAC * width
  const lo = sorted[0] ?? 0
  const hi = Math.max(sorted[sorted.length - 1] ?? 0, lo + 1)
  // runs of entries without a gap longer than GAP_DAYS
  const segs: [number, number][] = []
  let a = lo
  let prev = lo
  for (const v of sorted) {
    if (v - prev > GAP_DAYS) {
      segs.push([a, Math.max(prev, a + 1)])
      a = v
    }
    prev = v
  }
  segs.push([a, Math.max(prev, a + 1)])
  const total = segs.reduce((s, [p, q]) => s + (q - p), 0)
  const avail = Math.max(1, width - breakW * (segs.length - 1))
  // x where each segment starts
  const starts: number[] = []
  let acc = 0
  segs.forEach(([p, q], k) => {
    starts.push(acc + k * breakW)
    acc += ((q - p) / total) * avail
  })
  const segW = (k: number): number => (((segs[k]?.[1] ?? 0) - (segs[k]?.[0] ?? 0)) / total) * avail
  const x = (t: number): number => {
    if (t <= lo) return 0
    for (let k = 0; k < segs.length; k++) {
      const [p, q] = segs[k] ?? [0, 1]
      const s0 = starts[k] ?? 0
      if (t <= q) return t < p ? s0 : s0 + ((t - p) / (q - p)) * segW(k)
      const next = segs[k + 1]
      if (next !== undefined && t < next[0]) return s0 + segW(k) + ((t - q) / (next[0] - q)) * breakW
    }
    return width
  }
  const t = (xx: number): number => {
    const v = Math.min(Math.max(xx, 0), width)
    for (let k = 0; k < segs.length; k++) {
      const [p, q] = segs[k] ?? [0, 1]
      const s0 = starts[k] ?? 0
      const s1 = s0 + segW(k)
      if (v <= s1) return p + ((v - s0) / Math.max(1e-6, s1 - s0)) * (q - p)
      const next = segs[k + 1]
      if (next !== undefined && v < (starts[k + 1] ?? width)) return q + ((v - s1) / breakW) * (next[0] - q)
    }
    return hi
  }
  const breaks = segs.slice(1).map((_, k) => (starts[k] ?? 0) + segW(k) + breakW / 2)
  return { lo, hi, width, x, t, breaks, segments: segs }
}
