import { describe, expect, it } from 'vitest'
import { LAYER, type Columns } from '../canvas/data/columns'
import {
  bars,
  browseCount,
  intervalsCaption,
  calendarGrid,
  calendarMonths,
  chipText,
  heat,
  KNOWLEDGE_LEVELS,
  knowledgeColor,
  plainFront,
  progress,
  reviewKey,
  studyTime,
  typedRight,
  weakestGroup,
} from './cards'
import { knowledgeColors, parseKnowledge } from './knowledge'

describe('review keyboard (15 A5, test 14)', () => {
  it('Space shows the answer, then rates Good; 1–4 only once the answer shows', () => {
    expect(reviewKey(' ', false)).toEqual({ kind: 'flip' })
    expect(reviewKey(' ', true)).toEqual({ kind: 'rate', rating: 3 })
    expect(reviewKey('1', false)).toBeNull()
    expect(reviewKey('4', true)).toEqual({ kind: 'rate', rating: 4 })
  })
  it('every other key of the spec', () => {
    expect(reviewKey('u', true)).toEqual({ kind: 'undo' })
    expect(reviewKey('U', false)).toEqual({ kind: 'undo' })
    expect(reviewKey('e', true)).toEqual({ kind: 'edit' })
    expect(reviewKey('@', true)).toEqual({ kind: 'suspend' })
    expect(reviewKey('-', true)).toEqual({ kind: 'bury' })
    expect(reviewKey('*', true)).toEqual({ kind: 'flag' })
    expect(reviewKey('r', true)).toEqual({ kind: 'replay' })
    expect(reviewKey('Escape', false)).toEqual({ kind: 'exit' })
    expect(reviewKey('q', true)).toBeNull()
  })
})

describe('forgetting colour (15 A6, test 15)', () => {
  it('bright when remembered, a tint when fading, dark when forgotten, faint without cards', () => {
    expect(knowledgeColor(0.95)).toBe(12)
    expect(knowledgeColor(0.9)).toBe(12)
    expect(knowledgeColor(0.8)).toBe(18)
    expect(knowledgeColor(0.4)).toBe(46)
    expect(knowledgeColor(Number.NaN)).toBe(47)
    // the legend names every colour the map uses
    expect(KNOWLEDGE_LEVELS.map(([c]) => c)).toEqual([12, 18, 46, 47])
  })
  it('names the region with the lowest recall, only when it fades', () => {
    const group = [1, 1, 1, 2, 2, 2, 3]
    const r = [0.95, 0.92, 0.97, 0.6, 0.7, 0.65, 0.1]
    expect(weakestGroup(group, r, 3)).toEqual({ g: 2, recall: (0.6 + 0.7 + 0.65) / 3, cards: 3 })
    expect(weakestGroup([1, 1, 1], [0.95, 0.92, 0.97], 3)).toBeNull()
  })
  it('20 sampled points take the colour of their recall from the service', () => {
    const n = 40
    const c = {
      n,
      ref: Float64Array.from({ length: n }, (_, i) => i + 100),
      layer: Uint8Array.from({ length: n }, (_, i) => (i % 10 === 9 ? LAYER.note : LAYER.record)),
    } as unknown as Columns
    // every other record has cards; recall falls from 1.0 in steps
    const nums: number[] = []
    const r: number[] = []
    for (let i = 0; i < n; i += 2) {
      nums.push(i + 100)
      r.push(1 - i / n)
    }
    const k = parseKnowledge({ num: nums, retrievability: r, stability: r }, c)
    const colors = knowledgeColors(k)
    let checked = 0
    for (let i = 0; i < n && checked < 20; i++) {
      const want = c.layer[i] === LAYER.record && i % 2 === 0 ? knowledgeColor(Math.fround(1 - i / n)) : 47
      expect(colors[i]).toBe(want)
      checked++
    }
    expect(checked).toBe(20)
  })
})

describe('statistics helpers (15 A6, test 24)', () => {
  it('progress, time, bars, heat, calendar', () => {
    expect(progress(3, 1)).toBe(0.75)
    expect(progress(0, 0)).toBe(0)
    expect(studyTime(42)).toBe('42s')
    expect(studyTime(252)).toBe('4m 12s')
    expect(studyTime(3900)).toBe('1h 05m')
    expect(bars([0, 5, 10], 64)).toEqual([0, 32, 64])
    expect(heat(0, 10)).toBe(0)
    expect(heat(10, 10)).toBe(4)
    const g = calendarGrid({ '2026-03-11': 7 }, '2026-03-11', 2)
    expect(g.flat().reduce((a, b) => a + b, 0)).toBe(7)
    expect(g.at(-1)?.at(-1)).toBe(7)
  })
  it('the source chip reads like the spec', () => {
    const at = new Date(2026, 2, 12, 10).getTime()
    expect(chipText({ kind: 'note', id: 'note_x', label: 'Note', title: 'Cell biology', at })).toBe(
      'from: Note · Cell biology · 12 Mar 2026',
    )
  })
  it('typed answers ignore case and spacing', () => {
    expect(typedRight(' House ', 'house')).toBe(true)
    expect(typedRight('home', 'house')).toBe(false)
  })
})

describe('plainFront', () => {
  it('shows cloze marks as their answer and folds white space', () => {
    expect(plainFront('Rename the {{c1::SQLite}} schema   so {{c2::sync::db}} works')).toBe(
      'Rename the SQLite schema so sync works',
    )
    expect(plainFront('<b>What</b> is {{c1::ATP}}?')).toBe('What is ATP?')
  })
})

describe('review calendar months (critic 8A L11)', () => {
  it('names a month over the week where it starts', () => {
    const m = calendarMonths('2026-12-06', 8)
    expect(m.length).toBe(8)
    expect(m.filter((x) => x !== '')).toEqual(['Nov', 'Dec'])
  })
})

describe('Browse and the interval chart count the same cards (critic round 2 G10)', () => {
  it('names the search out of every card, and the chart adds up to the same total', () => {
    expect(browseCount(74, 74)).toBe('74 cards in all decks')
    expect(browseCount(8, 74)).toBe('8 of 74 cards match this search')
    expect(intervalsCaption({ review: 59, new: 12, learning: 3 })).toBe(
      'Intervals · 59 cards in review · 15 new or learning · 74 in all decks',
    )
  })
})
