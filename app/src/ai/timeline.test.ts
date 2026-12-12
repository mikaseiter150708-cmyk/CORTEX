// Timelines of the AI's moments on a virtual clock (09 §9.7 AI thinks, §9.10 new lesson, §8.4 undo,
// §2.4 searchlight lean): what is on screen at which engine time, in Full, Calm and Off.
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

vi.hoisted(() => {
  window.matchMedia = ((q: string) => ({
    matches: false,
    media: q,
    addEventListener: () => undefined,
    removeEventListener: () => undefined,
  })) as unknown as typeof window.matchMedia
})

import { director, morphMs, undoSeconds } from '../canvas/director/Director'
import type { Engine, Layout } from '../canvas/engine/Engine'
import { vizIndex } from '../canvas/vizIndex'
import { useViz } from '../canvas/vizStore'
import { edgeOf, lessonEnds, quoteOpacity } from './AiLayer'
import {
  LESSON_LIFE,
  abortFx,
  answerLines,
  LINE_COUNT,
  LINE_LIFE,
  leanOffset,
  leanTowards,
  quoteGoneAt,
  lessonFlash,
  think,
  thinkDone,
  thinkHits,
  unlean,
  useAiFx,
} from './fx'

let clock = 0
const goTo = vi.fn()
const setHighlight = vi.fn()
let pan: [number, number] = [0, 0]

/** Moves the virtual clock in frames of 1/60 s, firing the director's timers like the engine does. */
function advance(seconds: number): void {
  const end = clock + seconds
  while (clock < end - 1e-9) {
    clock = Math.min(end, clock + 1 / 60)
    director.tick()
  }
}

beforeEach(() => {
  clock = 100
  pan = [0, 0]
  goTo.mockReset()
  goTo.mockImplementation((s: { panX?: number; panY?: number }) => {
    pan = [s.panX ?? pan[0], s.panY ?? pan[1]]
  })
  setHighlight.mockReset()
  director.now = () => clock
  vizIndex.engine = {
    get simTime() {
      return clock
    },
    capacity: 16,
    setHighlight,
    shock: () => undefined,
    camera: { goTo, panGoal: () => pan },
  } as unknown as Engine
  const target = new Float32Array(16 * 4)
  for (let i = 0; i < 16; i++) target.set([i * 0.1, 0, 0, 1], i * 4)
  vizIndex.layout = { target, count: 16 } as unknown as Layout
  vizIndex.bounds = { min: [0, -1, 0], max: [1.5, 1, 0] }
  useAiFx.setState({ think: null, lines: [], lesson: null, active: false, reads: 0 })
  useViz.setState({ morphing: false })
})

afterEach(() => {
  abortFx()
  advance(1)
  unlean()
  vizIndex.engine = null
  vizIndex.layout = null
})

describe('AI thinks (09 §9.7, §9.16)', () => {
  it('shows the quote at once, holds it 2 s and fades it in 400 ms (Full)', () => {
    think('When did I first raise this idea?', 'claude-code')
    const th = useAiFx.getState().think
    expect(th).not.toBeNull()
    if (th === null) return
    expect(quoteOpacity(th, clock, 'full')).toBe(1)
    expect(quoteOpacity(th, clock + 2.4, 'full')).toBe(1)
    expect(quoteOpacity(th, clock + 2.62, 'full')).toBeCloseTo(0.5, 1)
    expect(quoteOpacity(th, clock + 2.9, 'full')).toBe(0)
  })
  it('fades the quote in over 200 ms in Calm and keeps it still for exactly 2 s in Off', () => {
    think('q', 'claude-code')
    const th = useAiFx.getState().think
    if (th === null) throw new Error('no thinking')
    expect(quoteOpacity(th, clock + 0.1, 'calm')).toBeCloseTo(0.5)
    expect(quoteOpacity(th, clock + 0.2, 'calm')).toBe(1)
    expect(quoteOpacity(th, clock + 1.99, 'off')).toBe(1)
    expect(quoteOpacity(th, clock + 2.01, 'off')).toBe(0)
  })
  it('waits for a running morph before the quote starts', () => {
    useViz.setState({ morphing: true })
    think('q', 'claude-code')
    thinkHits([1, 2, 3])
    const waiting = useAiFx.getState().think
    expect(waiting?.waiting).toBe(true)
    if (waiting === null) return
    expect(quoteOpacity(waiting, clock + 0.5, 'full')).toBe(0)
    advance(0.8)
    useViz.setState({ morphing: false })
    const th = useAiFx.getState().think
    expect(th?.waiting).toBe(false)
    expect(th?.t0).toBeCloseTo(clock)
    // the sparks start with the quote, not while the morph ran
    expect(th?.hitsAt).toBeCloseTo(clock)
  })
  it('marks the hits, leans back 1.1 s after done and is gone 3 s later; highlights cleared then', () => {
    think('q', 'claude-code')
    thinkHits([3, 5, -1, 7])
    expect(useAiFx.getState().think?.hits).toEqual(Int32Array.from([3, 5, 7]))
    expect(setHighlight).toHaveBeenCalledTimes(1)
    leanTowards(10, 300, 800, 600)
    expect(pan[0]).toBeCloseTo(0.18 * (400 - 10))
    advance(2)
    thinkDone()
    const done = useAiFx.getState().think?.doneAt ?? 0
    advance(done - clock + 1.15)
    expect(pan).toEqual([0, 0])
    expect(useAiFx.getState().think).not.toBeNull()
    advance(3)
    expect(useAiFx.getState().think).toBeNull()
    expect(setHighlight).toHaveBeenLastCalledWith(null)
  })
  it('Esc fades the overlay in 200 ms and keeps the highlights', () => {
    think('q', 'claude-code')
    thinkHits([1, 2])
    advance(0.5)
    expect(abortFx()).toBe(true)
    const th = useAiFx.getState().think
    if (th === null) throw new Error('no thinking')
    expect(quoteOpacity(th, clock + 0.1, 'full')).toBeCloseTo(0.5)
    advance(0.25)
    expect(useAiFx.getState().think).toBeNull()
    expect(setHighlight).not.toHaveBeenCalledWith(null)
    expect(abortFx()).toBe(false)
  })
})

describe('searchlight lean (09 §2.4)', () => {
  it('moves the cluster 18 % to the middle and towards the upper third, at most a tenth of the height', () => {
    expect(leanOffset(200, 200, 800, 600)).toEqual([0.18 * 200, 0])
    expect(leanOffset(400, 500, 800, 600)).toEqual([0, -60])
    expect(leanOffset(400, 100, 800, 600)).toEqual([0, 60])
  })
  it('never lifts the crown under the canvas head (critic round 2: crown cut by the title bar)', () => {
    // the crown at 40 px, the head ends at 60 px: no upward lean at all
    expect(leanOffset(400, 500, 800, 600, 40, 60)).toEqual([0, 0])
    // the crown at 100 px: up only until it is 8 px under the head
    expect(leanOffset(400, 500, 800, 600, 100, 60)).toEqual([0, -32])
    // far from the head: the usual tenth
    expect(leanOffset(400, 500, 800, 600, 300, 60)).toEqual([0, -60])
  })
  it('leans once and springs back to the pan it had', () => {
    pan = [5, -3]
    leanTowards(0, 500, 800, 600)
    leanTowards(0, 0, 800, 600)
    expect(goTo).toHaveBeenCalledTimes(1)
    unlean()
    expect(pan).toEqual([5, -3])
  })
})

describe('answer lines (09 §9.8, critic round 2)', () => {
  it('draws at most three, one after another, never more than two at once', () => {
    answerLines([1, 2, 3, 4, 5].map((o) => ({ oid: o, chip: `m-${String(o)}` })))
    const lines = useAiFx.getState().lines
    expect(lines.length).toBe(LINE_COUNT)
    for (let t = 0; t < 4; t += 0.05) {
      const live = lines.filter((l) => clock + t >= l.t0 && clock + t <= l.t0 + LINE_LIFE).length
      expect(live).toBeLessThanOrEqual(2)
    }
    abortFx()
    advance(0.3)
  })
})

describe('a question typed in the column (critic round 2)', () => {
  it('gets no big quote: the answer may stream and its lines start at once', () => {
    think('When did I first write about the merge queue?', 'app')
    const th = useAiFx.getState().think
    expect(th?.quote).toBe(false)
    if (th !== null) expect(quoteOpacity(th, clock + 0.5, 'full')).toBe(0)
    expect(quoteGoneAt()).toBe(0)
    abortFx()
    advance(0.3)
  })
})

describe('new lesson (09 §9.10)', () => {
  it('flashes for 800 ms, Esc ends it in 150 ms', () => {
    lessonFlash(4)
    expect(useAiFx.getState().lesson?.from).toBe(4)
    advance(LESSON_LIFE + 0.05)
    expect(useAiFx.getState().lesson).toBeNull()
    lessonFlash(4, true)
    expect(useAiFx.getState().lesson?.reverse).toBe(true)
    advance(0.1)
    abortFx()
    advance(0.25)
    expect(useAiFx.getState().lesson).toBeNull()
  })
  it('strikes in from the edge when the node is outside the view and points at it', () => {
    const e = lessonEnds([100, 100], [1200, 300], 800, 600)
    expect(e?.b[0]).toBeCloseTo(792)
    expect(e?.arrow).toBeCloseTo(0)
    expect(lessonEnds([100, 100], [300, 300], 800, 600)?.arrow).toBeNull()
    // the record behind the eye: from the top edge above the node
    expect(lessonEnds(null, [300, 300], 800, 600)?.a).toEqual([300, 8])
    expect(lessonEnds([1, 1], null, 800, 600)).toBeNull()
    expect(edgeOf([400, -900], 800, 600)).toEqual([400, 8])
  })
})

describe('undo plays backwards (09 §8.4, §9.14)', () => {
  it('runs the morph 1.25× as fast; Off swaps', () => {
    expect(morphMs('full', false)).toBe(1200)
    expect(morphMs('full', true)).toBe(960)
    expect(morphMs('calm', true)).toBe(720)
    expect(morphMs('off', true)).toBe(240)
    expect(undoSeconds('full')).toBeCloseTo(1.28)
  })
})
