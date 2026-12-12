import { describe, expect, it, vi } from 'vitest'

vi.hoisted(() => {
  window.matchMedia = ((q: string) => ({
    matches: false,
    media: q,
    addEventListener: () => undefined,
    removeEventListener: () => undefined,
  })) as unknown as typeof window.matchMedia
})

import { QUOTE_SCRAMBLE, chainOrder, densest, readsAt, scrambled, thinkEnd } from './AiLayer'
import { scrambledIn } from './scramble'
import { THINK_MAX, THINK_MIN, bolt, rng } from './fx'

describe('the AI moments (09 §9.7, §9.10, §9.16)', () => {
  it('scrambles the quote and resolves it by 420 ms, spaces kept', () => {
    const q = 'When did I first raise this idea?'
    expect(scrambled(q, 0)).not.toBe(q)
    expect(scrambled(q, 0).length).toBe(q.length)
    expect(scrambled(q, 0)[4]).toBe(' ')
    expect(scrambled(q, 0.42 + 0.6)).toBe(q)
    // deterministic: the same frame gives the same letters (film mode)
    expect(scrambled(q, 0.1)).toBe(scrambled(q, 0.1))
  })
  it('resolves the quote within 420 ms however long it is (09 §9.16, critic round 2)', () => {
    const long = 'How does the merge queue handle a failed render when the replication test is slow?'
    expect(QUOTE_SCRAMBLE).toBe(0.42)
    expect(scrambledIn(long, 0.2, QUOTE_SCRAMBLE)).not.toBe(long)
    expect(scrambledIn(long, QUOTE_SCRAMBLE, QUOTE_SCRAMBLE)).toBe(long)
  })
  it('lives between 1.6 and 4 s, plus the fade of sparks and searchlight', () => {
    const base = { t0: 10, query: 'q', client: 'app', hits: new Int32Array(0), hitsAt: null, quote: true }
    expect(thinkEnd({ ...base, doneAt: 10.2 })).toBeCloseTo(THINK_MIN + 1.1)
    expect(thinkEnd({ ...base, doneAt: 30 })).toBeCloseTo(THINK_MAX + 1.1)
    expect(thinkEnd({ ...base, doneAt: null })).toBeCloseTo(THINK_MAX + 1.1)
  })
  it('counts the entries read up to the hits found', () => {
    const t = {
      t0: 0,
      query: 'q',
      client: 'app',
      hits: new Int32Array(214),
      hitsAt: 1,
      doneAt: null,
      quote: true,
    }
    expect(readsAt(t, 0.5)).toBe(0)
    expect(readsAt(t, 1.5)).toBe(80)
    expect(readsAt(t, 9)).toBe(214)
  })
  it('aims the searchlight at the densest group of hits', () => {
    const near: [number, number][] = [
      [100, 100],
      [110, 105],
      [95, 98],
    ]
    expect(densest([[900, 900], ...near, [500, 20]], 40)).toEqual(near)
  })
  it('draws the lesson flash by midpoint displacement, the same for the same seed', () => {
    const a = bolt([0, 0], [100, 0], rng(7))
    expect(a).toHaveLength(2 ** 6 + 1)
    expect(a[0]).toEqual([0, 0])
    expect(a[a.length - 1]).toEqual([100, 0])
    expect(Math.max(...a.map((p) => Math.abs(p[1])))).toBeLessThan(40)
    expect(bolt([0, 0], [100, 0], rng(7))).toEqual(a)
  })
})

describe('the spark chain (09 §9.7)', () => {
  it('runs from the best hit on to the nearest one not yet reached', () => {
    const pts: [number, number][] = [
      [0, 0],
      [100, 0],
      [10, 0],
      [20, 0],
      [110, 0],
    ]
    expect(chainOrder(pts)).toEqual([0, 2, 3, 1, 4])
    expect(chainOrder([])).toEqual([])
  })
})
