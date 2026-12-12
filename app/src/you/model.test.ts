import { describe, expect, it } from 'vitest'
import {
  axis,
  bar,
  blockParts,
  dayHead,
  dayKey,
  editable,
  factText,
  listedFacts,
  gaveLong,
  gaveShort,
  sinceOf,
  summaryLine,
  validity,
  type Fact,
} from './model'

const g = { lessons: 3, notes: 2, dead_ends: 1, decisions: 0, preferences: 1, passages: 0 }
const month = (y: number, m: number): number => new Date(y, m, 15).getTime()
const fact = (p: Partial<Fact>): Fact => ({
  id: 'fact_1',
  subject: 'Unifolio',
  predicate: 'charges',
  object: 'per seat',
  negated: false,
  valid_from: null,
  valid_to: null,
  status: 'active',
  confidence: 0.8,
  recorded_at: month(2026, 10),
  asserted_by: 'user',
  ...p,
})

describe('Recall Log (08 §5.8)', () => {
  it('says what a read gave, short and long', () => {
    expect(gaveShort(g)).toBe('3 L · 2 N · 1 D · 1 P')
    expect(gaveShort({ ...g, dead_ends: 0, preferences: 0 })).toBe('3 L · 2 N')
    expect(gaveLong(g)).toBe('Gave 3 lessons, 2 notes, 1 dead end, 1 preference.')
  })
  it('counts the context passages: a full block never reads "0 L · 0 N"', () => {
    const block = { lessons: 0, notes: 0, dead_ends: 0, decisions: 0, preferences: 0, passages: 12 }
    expect(gaveShort(block)).toBe('12 C')
    expect(gaveShort(block)).not.toContain('0 L')
    expect(gaveLong(block)).toBe('Gave 12 context passages.')
    expect(gaveShort({ ...block, passages: 0 })).toBe('nothing')
    expect(gaveShort({ ...block, decisions: 2, passages: 1 })).toBe('2 Dc · 1 C')
  })
  it('marks where a new day starts', () => {
    const a = new Date(2026, 11, 4, 0, 5).getTime()
    const b = new Date(2026, 11, 3, 23, 45).getTime()
    expect(dayKey(a)).not.toBe(dayKey(b))
    expect(dayHead(b)).toBe('Thu 3 Dec 2026')
  })
  it('counts the facts it lists, and no Edit on a retracted fact', () => {
    const facts = [
      fact({ id: 'a' }),
      fact({ id: 'b', status: 'superseded' }),
      fact({ id: 'c', status: 'retracted' }),
      fact({ id: 'd' }),
    ]
    expect(listedFacts(facts, false)).toHaveLength(2)
    expect(listedFacts(facts, true)).toHaveLength(4)
    expect(editable({ status: 'retracted' })).toBe(false)
    expect(editable({ status: 'superseded' })).toBe(false)
    expect(editable({ status: 'disputed' })).toBe(true)
    expect(editable({ status: 'active' })).toBe(true)
  })
  it('starts ranges at local midnight', () => {
    const now = new Date(2026, 11, 3, 19, 2)
    expect(sinceOf('today', now)).toBe(new Date(2026, 11, 3).getTime())
    expect(sinceOf('7d', now)).toBe(new Date(2026, 10, 27).getTime())
    expect(sinceOf('all', now)).toBeNull()
  })
  it('writes the summary line', () => {
    const line = summaryLine(
      {
        summary: {
          reads: 41,
          avg_ms: 182,
          helpful: 3,
          by_client: [
            { client: 'claude-code', reads: 29 },
            { client: 'cursor', reads: 12 },
          ],
        },
        clients: [],
        rows: [],
        more: false,
      },
      'today',
    )
    expect(line).toBe('Today: 41 reads · Claude Code 29 · Cursor 12 · avg 182 ms · 3 marked helpful')
  })
  it('marks the ids in the cortex_memory block', () => {
    const parts = blockParts('- [high] Use pnpm. [L:7HH3ZT]\n- x  [src: rec_9001A1, rec_8812ZK]')
    expect(parts.filter((p) => p.mark).map((p) => p.text)).toEqual([
      '[L:7HH3ZT]',
      '[src: rec_9001A1, rec_8812ZK]',
    ])
    expect(parts.map((p) => p.text).join('')).toContain('Use pnpm.')
  })
})

describe('Memory Inspector (08 §5.10)', () => {
  it('writes facts and their validity', () => {
    expect(factText(fact({ predicate: 'is_built_with', object: 'Tauri' }))).toBe(
      'Unifolio – is built with – Tauri',
    )
    expect(factText(fact({ negated: true }))).toBe('Unifolio – charges not – per seat')
    expect(validity(fact({ valid_from: month(2026, 9) }))).toBe('since Oct 2026')
    expect(validity(fact({ valid_from: month(2025, 2), valid_to: month(2026, 9) }))).toBe(
      'Mar 2025 – Oct 2026',
    )
    expect(validity(fact({}))).toBe('known since Nov 2026')
  })
  it('puts validity bars on one time axis', () => {
    const now = month(2026, 11)
    const fs = [
      fact({ valid_from: month(2025, 2), valid_to: month(2026, 9) }),
      fact({ valid_from: month(2026, 9) }),
    ]
    const ax = axis(fs, now)
    expect(ax[0]).toBe(month(2025, 2))
    const a = bar(fs[0] as Fact, ax)
    const b = bar(fs[1] as Fact, ax)
    expect(a.left).toBe(0)
    expect(b.left + b.width).toBeCloseTo(100)
    expect(a.left + a.width).toBeCloseTo(b.left)
  })
})

describe('the Forget modal of a fact', () => {
  it('says what changes and what stays', async () => {
    const { forgetText } = await import('./model')
    expect(forgetText({ sources: 2, given: 3 })).toBe(
      'It was given to your AIs 3 times; from now on it is not. It stays under All as retracted, and no later run finds it again. The 2 entries it came from stay in your record.',
    )
    expect(forgetText({ sources: 0, given: 0 })).toBe(
      'No AI has been given it yet. It stays under All as retracted, and no later run finds it again.',
    )
  })
})
