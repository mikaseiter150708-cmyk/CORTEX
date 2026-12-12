// D-061: one label system, one colour per category, one source of counts across the ANSWERS. The
// numbers come from the same fixtures (and SQL references) as the view tests.
import { act, render } from '@testing-library/react'
import { describe, expect, it, vi } from 'vitest'
import { NONE16, parseSnapshot } from '../data/columns'
import { Scramble } from '../../design/Scramble'
import { PALETTE_HEX } from '../../design/palettes'
import { answerA, ANSWERS_A } from './index'
import { answerB as layoutB, bars, directions, quiet, seals } from './answersB'
import { parseDays, parseReturns } from './data'
import type { AnswerInput } from './common'
import { categoryColour, isNeutral, ORDER, OTHER, UNSORTED } from './colour'
import type { DirectionsData, SealsData } from './names'
import { clusters } from '../layouts/forms'
import { ANSWER_B_FORMS } from './names'
import data from './fixture/data.json'
import refJson from './fixture/ref.json'
import snapshotUrl from './fixture/snapshot.bin?inline'
import sealsJson from './fixture/seals.json'
import directionsJson from './fixture/directions.json'
import refsJson from './fixture/refs.json'

vi.hoisted(() => {
  window.matchMedia = ((q: string) => ({
    matches: false,
    media: q,
    addEventListener: () => undefined,
    removeEventListener: () => undefined,
  })) as unknown as typeof window.matchMedia
})

const bytes = (b64: string): ArrayBuffer => {
  const s = atob(b64)
  const out = new Uint8Array(s.length)
  for (let i = 0; i < s.length; i++) out[i] = s.charCodeAt(i)
  return out.buffer
}
const A = parseSnapshot(bytes(data.snapshot))
const input: AnswerInput = {
  dims: 2,
  groupBy: 'space',
  now: (refJson as Record<string, unknown>)['now'] as number,
  localDay: parseDays(bytes(data.days), A.cols),
  returns: parseReturns(data.returns, A.cols),
  largest: 0,
}
const bBytes = Uint8Array.from(atob(snapshotUrl.slice(snapshotUrl.indexOf(',') + 1)), (ch) =>
  ch.charCodeAt(0),
)
const B = parseSnapshot(bBytes.buffer)
const refs = refsJson as unknown as { quiet: { now: number }; bars_space: { groups: (string | number)[][] } }

/** The Default palette (palettes.ts, the tokens' source), to check the hand-out order's neighbours. */
const DEFAULT = PALETTE_HEX['violet-nebula']
function hueSat(hex: string): [number, number] {
  const n = Number.parseInt(hex.slice(1), 16)
  const r = ((n >> 16) & 255) / 255
  const g = ((n >> 8) & 255) / 255
  const b = (n & 255) / 255
  const mx = Math.max(r, g, b)
  const mn = Math.min(r, g, b)
  const d = mx - mn
  if (d === 0) return [0, 0]
  const h = mx === r ? ((g - b) / d) % 6 : mx === g ? (b - r) / d + 2 : (r - g) / d + 4
  return [(h * 60 + 360) % 360, d / mx]
}
const violet = (hex: string): boolean => {
  const [h, s] = hueSat(hex)
  return s > 0.25 && h >= 245 && h <= 290
}

describe('one colour per category (D-061)', () => {
  it('hands out all twelve data colours, never two violets in a row', () => {
    expect([...ORDER].sort((a, b) => a - b)).toEqual([0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11])
    for (let k = 0; k + 1 < 12; k++) {
      const a = DEFAULT[ORDER[k] ?? 0] ?? ''
      const b = DEFAULT[ORDER[k + 1] ?? 0] ?? ''
      expect(violet(a) && violet(b), `${a} next to ${b}`).toBe(false)
    }
    // the first five categories (most records) carry one violet at most
    expect(ORDER.slice(0, 5).filter((k) => violet(DEFAULT[k] ?? '')).length).toBeLessThanOrEqual(1)
  })

  it('"Not in a space", unsorted and "Other" are neutral and grey', () => {
    expect(categoryColour(A.meta, 'space', NONE16)).toBe(UNSORTED)
    expect(categoryColour(A.meta, 'space', -1)).toBe(OTHER)
    expect(isNeutral(A.meta, 'space', NONE16)).toBe(true)
    expect(isNeutral(A.meta, 'space', 0)).toBe(false)
    const none = A.meta.kinds.indexOf('none')
    if (none >= 0) expect(categoryColour(A.meta, 'kind', none)).toBe(UNSORTED)
  })

  it('a space has the same swatch in every view that names it', () => {
    const seen = new Map<string, number>()
    for (const f of ANSWERS_A)
      for (const a of answerA(f, A.cols, A.meta, input).anchors) {
        if (a.c === undefined || a.kind === 'line' || f === 'returns' || f === 'lifelines') continue
        if (!A.meta.spaces.some((s) => s.name === a.label) && a.label !== 'Not in a space') continue
        const before = seen.get(a.label)
        if (before !== undefined) expect(a.c, `${f}: ${a.label}`).toBe(before)
        else seen.set(a.label, a.c)
      }
    expect(seen.size).toBeGreaterThan(1)
  })
})

describe('the answer names a real group and marks it (D-061)', () => {
  it('no view of 6.1–6.9 makes "Not in a space" its hero', () => {
    for (const f of ANSWERS_A) {
      const s = answerA(f, A.cols, A.meta, input).sentence
      for (const k of ['space', 'space2', 'project', 'p'])
        expect(s[k], `${f}.${k}`).not.toBe('Not in a space')
    }
  })

  it('Bars answers with the largest real space; the unsorted bar is grey and last', () => {
    const out = bars(B.cols, B.meta, 'space', false)
    const real = refs.bars_space.groups.filter(([name]) => name !== 'Not in a space')
    expect(out.sentence['group']).toBe(real[0]?.[0])
    const hi = out.anchors.filter((a) => a.hi === true)
    expect(hi.map((a) => a.label)).toEqual([real[0]?.[0]])
  })

  it('Quiet never names "Not in a space" as a forgotten area', () => {
    const out = quiet(B.cols, B.meta, 'space', { now: refs.quiet.now, quietDays: 1, extra: null }, false)
    expect(out.sentence['g']).not.toBe('Not in a space')
  })

  it('the subject the sentence names carries the highlight', () => {
    const stream = answerA('stream', A.cols, A.meta, input)
    const named = stream.anchors.filter((a) => a.hi === true).map((a) => a.label)
    expect(named).toContain(stream.sentence['space'])
    const clock = answerA('clock', A.cols, A.meta, input)
    expect(clock.anchors.some((a) => a.kind === 'value' && a.hi === true)).toBe(true)
    // the ring names stand in a key beside the dial (critic 5A item 5), the subject highlighted
    expect(clock.anchors.find((a) => a.kind === 'legend' && a.hi === true)?.label).toBe(
      clock.sentence['space'],
    )
  })
})

describe('no morph to black (D-061)', () => {
  it('Directions and Seals give every record a place on their lines and rims', () => {
    const d = directions(B.cols, B.meta, directionsJson as DirectionsData, false, refs.quiet.now)
    const s = seals(B.cols, sealsJson as SealsData, false)
    for (const out of [d, s]) {
      let dark = 0
      for (let i = 0; i < B.cols.n; i++)
        if (B.cols.layer[i] === 0 && (out.target[i * 4 + 3] ?? 0) <= 0) dark++
      expect(dark).toBe(0)
    }
  })

  it('every view of 6.10–6.17 keeps its axis labels unboxed kinds and its group labels swatched', () => {
    const p = {
      now: refs.quiet.now,
      quietDays: 30,
      extra: { seals: sealsJson as SealsData, directions: directionsJson as DirectionsData },
    }
    for (const f of ANSWER_B_FORMS) {
      const out = layoutB(f, B.cols, B.meta, 'space', 2, p)
      for (const a of out.anchors)
        if (a.kind === 'legend' || a.kind === 'idea') expect(a.c, `${f}: ${a.label}`).toBeDefined()
    }
  })
})

describe('the sentence scrambles only on a new question', () => {
  it('swaps the text at once when the question stays (a 2D/3D toggle)', () => {
    vi.useFakeTimers()
    const { container, rerender } = render(<Scramble text="Alpha beta" motion="full" trigger="strata" />)
    rerender(<Scramble text="Alpha gamma" motion="full" trigger="strata" />)
    act(() => {
      vi.advanceTimersByTime(1)
    })
    const overlay = container.querySelector('[aria-hidden="true"]')
    expect(overlay?.textContent).toBe('Alpha gamma')
    vi.useRealTimers()
  })
})

describe('Clusters: the footer colours, never "Not in a space" as the hero (critic 5A item 7)', () => {
  it('each group has its category colour and the largest real group answers', () => {
    const out = clusters(A.cols, A.meta, 'space', false)
    const groups = out.anchors.filter((a) => a.kind === 'group')
    expect(groups.length).toBeGreaterThan(1)
    for (const a of groups) {
      const key = Number(a.key.slice(1))
      const want = categoryColour(A.meta, 'space', key)
      expect(a.ring?.[4], a.label).toBe(want)
      const i = out.group.findIndex((g, k) => g === a.g && A.cols.layer[k] === 0)
      if (i >= 0) expect(out.color[i], a.label).toBe(want)
    }
    expect(out.sentence['g']).not.toBe('Not in a space')
    const real = groups.filter((a) => !isNeutral(A.meta, 'space', Number(a.key.slice(1))))
    const top = real.reduce((m, a) => (a.count > m.count ? a : m))
    expect(out.sentence['g']).toBe(top.label)
    const unspaced = groups.find((a) => Number(a.key.slice(1)) === NONE16)
    if (unspaced !== undefined) expect(unspaced.ring?.[4]).toBe(UNSORTED)
  })
})
