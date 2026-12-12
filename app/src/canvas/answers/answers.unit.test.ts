// The rules of the answers on small invented series (09 §6.5, §6.6, §6.9) and Flow's paths (§6.2).
import { describe, expect, it } from 'vitest'
import { acfPeak, wavesAnswer } from './waves'
import { countReturns } from './returns'
import { along, rest } from './flowPath'
import { bins, dayLabel, smooth } from './common'
import { answerA } from './textA'

describe('Waves (09 §6.9)', () => {
  it('finds a phase every 14 days and reports it', () => {
    const days: number[] = []
    for (let d = 0; d < 200; d++) if (d % 14 < 3) for (let k = 0; k < 5; k++) days.push(20_000 + d)
    const s = wavesAnswer([{ name: 'idea', days }], 20_000, 20_199)
    expect(s['phases']).toBe(1)
    expect(s['period']).toBe(14)
    expect(answerA('waves', s)).toMatch(
      /^Yes: the Idea line comes in phases about every 14 days, strongest in \w+\.$/,
    )
  })

  it('calls a flat series steady and a short record too short', () => {
    const days: number[] = []
    for (let d = 0; d < 100; d++) days.push(20_000 + d)
    expect(wavesAnswer([{ name: 'code', days }], 20_000, 20_099)['phases']).toBe(0)
    expect(answerA('waves', wavesAnswer([{ name: 'code', days }], 20_000, 20_099))).toBe(
      'No clear phases; the Code line is steady.',
    )
    expect(wavesAnswer([{ name: 'code', days: [1, 2] }], 1, 20)['short']).toBe(1)
  })

  it('autocorrelation of a constant series is zero', () => {
    expect(acfPeak(new Float64Array(60).fill(3))).toEqual([0, 0])
  })
})

describe('Returns (09 §6.6)', () => {
  it('counts pauses of 14 days or more', () => {
    expect(countReturns([1, 2, 16, 17, 60])).toEqual({
      k: 2,
      longest: 43,
      arcs: [
        [2, 16],
        [17, 60],
      ],
    })
    expect(countReturns([1, 14])).toEqual({ k: 0, longest: 0, arcs: [] })
  })
})

describe('shared parts', () => {
  it('bin by day up to 120 days, by ISO week up to two years, then by month', () => {
    expect(bins(0, 100).unit).toBe('day')
    expect(bins(0, 400).unit).toBe('week')
    expect(bins(0, 900).unit).toBe('month')
    const w = bins(20_000, 20_300)
    // a Monday and the Sunday after it share a week
    // day 0 (1 Jan 1970) was a Thursday: a Monday is a day d with (d + 3) % 7 = 0
    const monday = 20_000 + ((7 - (20_003 % 7)) % 7)
    expect(w.of(monday + 7)).toBe(w.of(monday + 13))
    expect(w.of(monday + 14)).toBe(w.of(monday + 13) + 1)
  })

  it('smoothing keeps the sum of a pulse in the middle', () => {
    const v = new Float64Array(41)
    v[20] = 10
    const s = smooth(v, 2)
    expect(s.reduce((a, b) => a + b, 0)).toBeCloseTo(10, 6)
  })

  it('writes days as "4 Jun 2026"', () => {
    expect(dayLabel(Math.round(Date.UTC(2026, 5, 4) / 86_400_000))).toBe('4 Jun 2026')
  })
})

describe('Flow paths (09 §6.2)', () => {
  const st = [-1.4, 0.4, 0.2, 0, 0.1, -0.1, 0.3, 0.2, 1.4, -0.5, -0.7, 0]
  it('start at the space node and end at the kind node, inside their bands', () => {
    const out = new Float32Array(3)
    along(st, 7, 0, out, 0, false)
    expect(out[0]).toBeCloseTo(-1.4)
    expect(out[1]).toBeLessThanOrEqual(0.4)
    expect(out[1]).toBeGreaterThanOrEqual(0.2)
    along(st, 7, 0.999999, out, 0, false)
    expect(out[0]).toBeCloseTo(1.4, 4)
    expect(out[1]).toBeLessThanOrEqual(-0.5 + 1e-4)
    expect(out[1]).toBeGreaterThanOrEqual(-0.7 - 1e-4)
    expect(out[2]).toBe(0)
  })

  it('stand still at the same place for the same entry (Off)', () => {
    expect(rest(42)).toBe(rest(42))
    expect(rest(42)).not.toBe(rest(43))
  })
})
