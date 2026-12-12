// Quality governor (09 §1.15): measures rAF intervals, steps quality down fast and up slowly,
// sacrificing bloom first, then DOF, then particles, render scale last. Never throttles the frame rate.

export interface QualityLevel {
  name: 'Q5' | 'Q4' | 'Q3' | 'Q2' | 'Q1' | 'Q0'
  pMax: number
  bloom: boolean
  bloomMips: number
  bloomScale: number // 1 = half resolution chain start
  grain: boolean
  chroma: boolean
  renderScale: number
  links: number
}

export const LEVELS: QualityLevel[] = [
  {
    name: 'Q0',
    pMax: 30_000,
    bloom: false,
    bloomMips: 0,
    bloomScale: 0,
    grain: false,
    chroma: false,
    renderScale: 0.7,
    links: 2_000,
  },
  {
    name: 'Q1',
    pMax: 60_000,
    bloom: false,
    bloomMips: 0,
    bloomScale: 0,
    grain: true,
    chroma: false,
    renderScale: 0.85,
    links: 6_000,
  },
  {
    name: 'Q2',
    pMax: 100_000,
    bloom: false,
    bloomMips: 0,
    bloomScale: 0,
    grain: true,
    chroma: true,
    renderScale: 1,
    links: 15_000,
  },
  {
    name: 'Q3',
    pMax: 150_000,
    bloom: true,
    bloomMips: 4,
    bloomScale: 2,
    grain: true,
    chroma: true,
    renderScale: 1,
    links: 30_000,
  },
  {
    name: 'Q4',
    pMax: 200_000,
    bloom: true,
    bloomMips: 5,
    bloomScale: 1,
    grain: true,
    chroma: true,
    renderScale: 1,
    links: 60_000,
  },
  {
    name: 'Q5',
    pMax: 250_000,
    bloom: true,
    bloomMips: 6,
    bloomScale: 1,
    grain: true,
    chroma: true,
    renderScale: 1,
    links: 120_000,
  },
]

export interface FrameStats {
  frames: number
  periodMs: number
  p50: number
  p95: number
  max: number
  missed: number // share of frames over 1.5 × period in the window
  level: QualityLevel['name']
}

export class Governor {
  level = 4 // Q4 High (start)
  fixed: number | null = null
  /** highest level allowed (Performance mode caps at Q2) */
  cap = 5
  private win: number[] = []
  private all: number[] = []
  private periodSamples: number[] = []
  periodMs = 1000 / 60
  private lastStepAt = -1e9
  private blockUpUntil = 0
  private goodSince = -1

  constructor(private isMajorRunning: () => boolean = () => false) {}

  /** levels taken off while the system is critically short of memory (spec 20 §3.6): 0 or 1 */
  pressureDrop = 0

  get current(): QualityLevel {
    return LEVELS[
      Math.max(0, Math.min(this.cap, this.fixed ?? this.level) - this.pressureDrop)
    ] as QualityLevel
  }

  onFrame(dtMs: number, nowMs: number): boolean {
    if (dtMs <= 0 || dtMs > 1000) return false
    this.all.push(dtMs)
    if (this.all.length > 20_000) this.all.splice(0, 10_000)
    if (this.periodSamples.length < 120) {
      this.periodSamples.push(dtMs)
      if (this.periodSamples.length === 120) {
        const med = median(this.periodSamples)
        this.periodMs = med < 11 ? 1000 / 120 : 1000 / 60
      }
    }
    this.win.push(dtMs)
    if (this.win.length > 60) this.win.shift()
    if (this.win.length < 60 || this.fixed !== null) return false
    const period = this.periodMs
    const missed = this.win.filter((d) => d > 1.5 * period).length / 60
    const p95 = percentile(this.win, 95)
    const canStep = nowMs - this.lastStepAt > 2000
    if (canStep && (missed > 0.05 || p95 > 1.15 * period) && this.level > 0) {
      this.level--
      this.lastStepAt = nowMs
      this.blockUpUntil = nowMs + 10_000
      this.goodSince = -1
      return true
    }
    if (p95 < 0.7 * period) {
      if (this.goodSince < 0) this.goodSince = nowMs
    } else {
      this.goodSince = -1
    }
    if (
      canStep &&
      nowMs > this.blockUpUntil &&
      !this.isMajorRunning() &&
      this.goodSince >= 0 &&
      nowMs - this.goodSince > 4000 &&
      this.level < LEVELS.length - 1
    ) {
      this.level++
      this.lastStepAt = nowMs
      this.goodSince = -1
      return true
    }
    return false
  }

  stats(): FrameStats {
    const a = this.all
    return {
      frames: a.length,
      periodMs: this.periodMs,
      p50: percentile(a, 50),
      p95: percentile(a, 95),
      max: a.length === 0 ? 0 : Math.max(...a),
      missed: a.length === 0 ? 0 : a.filter((d) => d > 1.5 * this.periodMs).length / a.length,
      level: this.current.name,
    }
  }

  resetStats(): void {
    this.all = []
  }
}

function median(a: number[]): number {
  return percentile(a, 50)
}

export function percentile(a: number[], p: number): number {
  if (a.length === 0) return 0
  const s = [...a].sort((x, y) => x - y)
  const idx = Math.min(s.length - 1, Math.max(0, Math.ceil((p / 100) * s.length) - 1))
  return s[idx] ?? 0
}
