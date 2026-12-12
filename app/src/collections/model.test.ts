import { describe, expect, it } from 'vitest'
import type { Field, Row } from '../superset/api'
import {
  boardField,
  colourVar,
  columns,
  latestMonth,
  miniature,
  month,
  parseInput,
  short,
  windowOf,
} from './model'

const field = (key: string, field_type: string, choices: string[] = []): Field => ({
  id: `fdef_${key}`,
  type_key: 'book',
  key,
  label: key,
  field_type,
  options: {},
  choices,
  ref_type: null,
  multiple: false,
  max: 5,
  storage: 'eav',
  sort: 0,
  required: false,
  sensitive: false,
  ai_fill: true,
  builtin: true,
})

const row = (id: string, cells: Record<string, unknown>): Row => ({
  id,
  name: id,
  type: 'book',
  cells: Object.fromEntries(
    Object.entries(cells).map(([k, v]) => [
      k,
      {
        field: k,
        value: v,
        display: String(v),
        source: 'user',
        confidence: null,
        value_id: null,
        valid_from: null,
        has_history: false,
        ghost: null,
      },
    ]),
  ),
  first_seen: null,
  last_seen: null,
  mentions: 0,
  tags: [],
  cover: null,
})

describe('collection views', () => {
  it('Board: a column per option in order, then No value', () => {
    const status = field('status', 'select', ['want', 'reading', 'read'])
    const cols = columns([row('a', { status: 'read' }), row('b', {}), row('c', { status: 'want' })], status)
    expect(cols.map((c) => [c.label, c.rows.map((r) => r.id)])).toEqual([
      ['want', ['c']],
      ['reading', []],
      ['read', ['a']],
      ['No value', ['b']],
    ])
    expect(boardField([field('x', 'text'), status], null)?.key).toBe('status')
  })

  it('Calendar: a Monday-first month with the undated aside', () => {
    const due = field('due', 'date')
    const m = month([row('a', { due: '2026-12-06' }), row('b', {})], due, 2026, 11)
    expect(m.weeks[0]?.[0]?.day).toBe('2026-11-30')
    expect(
      m.weeks
        .flat()
        .find((d) => d.day === '2026-12-06')
        ?.rows.map((r) => r.id),
    ).toEqual(['a'])
    expect(m.undated.map((r) => r.id)).toEqual(['b'])
  })

  it('Table: only the rows in view are drawn, 100,000 rows or not', () => {
    const w = windowOf(240_000, 600, 100_000)
    expect(w.to - w.from).toBeLessThan(50)
    expect(w.padTop + (w.to - w.from) * 24 + w.padBottom).toBe(100_000 * 24)
  })

  it('counters, colours, miniatures and typed values', () => {
    expect(short(48_230)).toBe('48.2k')
    expect(short(9_999)).toBe('9,999')
    expect(colourVar('palette:3')).toBe('var(--data-3)')
    expect(miniature('ent_A')).toEqual(miniature('ent_A'))
    expect(miniature('ent_A')).not.toEqual(miniature('ent_B'))
    expect(parseInput(field('n', 'number'), '1,200')).toBe(1200)
    expect(parseInput(field('m', 'multi_select'), 'a, b')).toEqual(['a', 'b'])
    expect(parseInput(field('t', 'text'), '  ')).toBeNull()
  })
})

describe('the Calendar opens where the entries are (critic 8A C9)', () => {
  it('takes the latest dated month', () => {
    const f = { key: 'finished' } as unknown as Field
    const row = (d: string): Row => ({ cells: { finished: { display: d } } }) as unknown as Row
    expect(latestMonth([row('2026-05-20'), row(''), row('2026-07-09')], f)).toEqual({ y: 2026, m: 6 })
    expect(latestMonth([row('')], f)).toBeNull()
  })
})
