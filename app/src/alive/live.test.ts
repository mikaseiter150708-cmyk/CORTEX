// Phase-6 rework L: the wording and layout rules of the new windows (Range numbers, witnesses, Day view,
// link popover, proof card, energy reason, imports apart).
import { describe, expect, it } from 'vitest'
import { cardLines } from './motion'
import {
  hourSpan,
  levels,
  rangeCells,
  scoreLine,
  sourceOrder,
  witnessLine,
  type ActivitySource,
  type Day,
} from './live'
import { importedLine, noteMeta, tileValue, type Brief, type Tile } from './model'

describe('Range numbers (19 §3)', () => {
  it('shows three numbers with plain lines and no rating', () => {
    const cells = rangeCells({
      range: { active_30d: 10, entropy_30d: 0.587, active_12m: 16, entropy_12m: 0.65, line: '' },
      bridges: {
        new_this_month: 1159,
        strongest: {
          id: 'brg_x',
          object: { type: 'conversation', id: 'c' },
          fields: ['Philosophy', 'Software', 'Health'],
          strength: 0.87,
        },
        line: '',
      },
      transfers: { count: 7810, mean_gap_days: 8.2, line: '' },
      classified: true,
    })
    expect(cells.map((c) => c.label)).toEqual(['RANGE', 'BRIDGES', 'TRANSFERS'])
    expect(cells[1]?.value).toBe('1,159')
    expect(cells[1]?.line).toContain('Philosophy + Software')
    expect(cells[2]?.line).toContain('8 days apart')
    for (const c of cells) expect(c.line).not.toMatch(/good|bad/i)
  })
})

describe('witnesses (17 B3)', () => {
  it('says why the strength is what it is', () => {
    const w = {
      seq: 5,
      score: 0,
      witnesses: [
        { kind: 'dkim', valid: true, details: { domain: 'atlas.example', selector: 'demo' } },
        { kind: 'person_signature', valid: true, details: { person: 'Mara K.' } },
      ],
    }
    expect(scoreLine(w)).toContain('not sealed yet')
    expect(scoreLine(w)).toContain('2 witnesses wait')
    expect(witnessLine(w.witnesses[0] ?? { kind: '', valid: null })).toEqual({
      what: 'Mail signature (DKIM)',
      state: 'checked',
      detail: 'atlas.example · key demo',
    })
    expect(scoreLine({ seq: 1, score: 4, witnesses: w.witnesses })).toContain('2 independent witnesses')
  })
})

describe('activity sources (17 A)', () => {
  it('lists the built sources first', () => {
    const s = (source: string): ActivitySource => ({
      source,
      enabled: false,
      keep_raw: false,
      retention_days: null,
      paused_since: null,
      records: 0,
      last_read_at: null,
      available: source === 'git' || source === 'email',
    })
    expect(sourceOrder(['media', 'email', 'calendar', 'git'].map(s)).map((x) => x.source)).toEqual([
      'git',
      'email',
      'calendar',
      'media',
    ])
  })
})

describe('Day view (17 A, test 16)', () => {
  it('spans the hours of the day’s traces, at least eight', () => {
    const at = (h: number): number => new Date(2026, 11, 11, h, 30).getTime()
    const d: Day = { day: '2026-12-11', tracks: [], counts: {}, first_at: at(10), last_at: at(11) }
    const [lo, hi] = hourSpan(d)
    expect(hi - lo).toBeGreaterThanOrEqual(8)
    expect(lo).toBeLessThanOrEqual(10)
    expect(hi).toBeGreaterThanOrEqual(12)
  })
  it('gives labels that would overlap their own line', () => {
    // marks in time order: three at the same minute take three lines; the first line is free again
    // once a label has ended
    expect(levels([10, 80, 80, 80])).toEqual([0, 0, 1, 2])
    // a label near the right edge reads to the left and does not hit one that reads to the right
    expect(levels([40, 75])).toEqual([0, 1])
  })
})

describe('write link popover (critic A, 11)', () => {
  it('names what a note is and when it changed', () => {
    expect(noteMeta({ origin: 'human', updated_at: Date.UTC(2026, 11, 3, 12) })).toMatch(
      /^Your note · 3 Dec 2026$/,
    )
    expect(noteMeta({ origin: 'generated' })).toBe('Written by CORTEX')
  })
})

describe('proof card (09 §9.13)', () => {
  it('splits the excerpt into three lines by whole words', () => {
    const [a, b, c] = cardLines(
      'Hello Ann, the run is 4,000 copies, matt paper, and the files go out on Friday morning.',
    )
    expect(a).toBe('Hello Ann, the run is 4,000')
    expect(b.length).toBeLessThanOrEqual(30)
    expect(c.length).toBeLessThanOrEqual(30)
  })
})

describe('energy tiles (12 §3, owner item b5)', () => {
  it('says why there is no number', () => {
    const t: Tile = {
      tile: 'ENERGY_EST',
      status: 'no_reliable_estimate',
      label: 'no reliable estimate',
      value: null,
      unit: 'Wh',
      covered: 0,
      uncovered: 6,
      reason: 'factors not checked yet',
    }
    expect(tileValue(t)).toBe('no reliable estimate · factors not checked yet')
  })
})

describe('new since yesterday (critic A, 14)', () => {
  it('tells an import apart from the day’s news', () => {
    const b = {
      new_counts: {
        records: 14,
        sources: 4,
        facts: 0,
        notes_updated: 0,
        imported: 50012,
        imported_sources: 6,
      },
    }
    expect(importedLine(b as unknown as Brief)).toBe(
      'Plus 50,012 older entries brought in by an import (6 sources)',
    )
    expect(importedLine({ new_counts: { ...b.new_counts, imported: 0 } } as unknown as Brief)).toBeNull()
  })
})
