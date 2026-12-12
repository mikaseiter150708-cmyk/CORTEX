import { describe, expect, it } from 'vitest'
import {
  angleWords,
  countRows,
  fromHash,
  readView,
  scaled,
  setDim,
  smooth,
  swap,
  tableTitle,
  type Config,
  type Table,
} from './model'

const TABLE: Table = {
  across: {
    dim: 'month',
    label: 'Month',
    values: [
      { key: '2026-03', label: 'Mar 2026', count: 5 },
      { key: '2026-04', label: 'Apr 2026', count: 7 },
      { key: '2026-05', label: 'May 2026', count: 0 },
    ],
    hidden: [],
  },
  down: {
    dim: 'project',
    label: 'Project',
    values: [
      { key: 'prj_a', label: 'Atlas, the engine', count: 9 },
      { key: '', label: 'No project', count: 3 },
    ],
    hidden: [],
  },
  cells: [
    [4, 5, 0],
    [1, 2, 0],
  ],
  total: 12,
  entries: 12,
  max: 5,
  question: 'How many entries by project and month?',
  answer:
    '12 in all over 3 months and 2 projects. The largest cell is Atlas, the engine in Apr 2026, with 5.',
}

describe('table builder model', () => {
  it('swaps across and down and keeps the axes different', () => {
    const c: Config = { across: { dim: 'month' }, down: { dim: 'project' } }
    expect(swap(c)).toEqual({ across: { dim: 'project' }, down: { dim: 'month' } })
    expect(swap({ across: { dim: 'month' }, down: null })).toEqual({ across: { dim: 'month' }, down: null })
    // choosing for down what goes across moves across to the old down
    expect(setDim(c, 'down', 'month')).toEqual({ across: { dim: 'project' }, down: { dim: 'month' } })
    expect(setDim(c, 'across', 'speaker')).toEqual({ across: { dim: 'speaker' }, down: { dim: 'project' } })
  })

  it('smooths with a gaussian and keeps the sum close', () => {
    const v = [0, 0, 10, 0, 0, 0, 10, 0, 0]
    expect(smooth(v, 0)).toEqual(v)
    const s = smooth(v, 1)
    expect(s[2]).toBeLessThan(10)
    expect(s[3]).toBeGreaterThan(0)
    expect(Math.abs(s.reduce((a, b) => a + b, 0) - 20)).toBeLessThan(2.5)
  })

  it('scales linear and log against the largest value', () => {
    expect(scaled(5, 10, 'linear')).toBe(0.5)
    expect(scaled(0, 10, 'log')).toBe(0)
    expect(scaled(10, 10, 'log')).toBeCloseTo(1)
    expect(scaled(1, 1000, 'log')).toBeGreaterThan(scaled(1, 1000, 'linear'))
  })

  it('exports the counts shown, with totals', () => {
    expect(countRows(TABLE)).toEqual([
      ['Project \\ Month', 'Mar 2026', 'Apr 2026', 'May 2026', 'Total'],
      ['Atlas, the engine', '4', '5', '0', '9'],
      ['No project', '1', '2', '0', '3'],
      ['Total', '5', '7', '0', '12'],
    ])
    expect(tableTitle({ across: { dim: 'month' }, down: { dim: 'kind' } })).toBe('what it is by month')
  })

  it('reads saved view configurations back', () => {
    const t = readView({
      kind: 'table',
      table: { across: { dim: 'week' } },
      form: 'waves',
      scale: 'log',
      smoothing: 0.4,
    })
    expect(t).toEqual({
      kind: 'table',
      table: { across: { dim: 'week' } },
      form: 'waves',
      scale: 'log',
      smoothing: 0.4,
    })
    expect(readView({ kind: 'table', table: { across: { dim: 'week' } }, form: 'pie' })?.kind).toBe('table')
    expect(readView({ kind: 'view', form: 'wheel', spec: { largest: 5 } })).toEqual({
      kind: 'view',
      form: 'wheel',
      spec: { largest: 5 },
    })
    expect(readView({ kind: 'chart' })).toBeNull()
    expect(readView({ kind: 'table', table: { across: { dim: 'planet' } } })).toBeNull()
  })

  it('says the camera angle in words', () => {
    expect(angleWords(0, 0)).toBe('Front view')
    expect(angleWords(30, 0)).toBe('Turned 30° right')
    expect(angleWords(-15, 20)).toBe('Turned 15° left, tilted 20° back')
    expect(angleWords(0, -45)).toBe('Tilted 45° forward')
  })

  it('reads the deep link', () => {
    expect(fromHash('#static&page=numbers&across=hour&down=weekday&form=dots')).toEqual({
      config: { across: { dim: 'hour' }, down: { dim: 'weekday' } },
      form: 'dots',
    })
    expect(fromHash('#page=numbers&across=month&down=none')?.config.down).toBeNull()
    expect(fromHash('#page=numbers&across=month&down=month')?.config.down).toBeNull()
    expect(fromHash('#page=numbers')).toBeNull()
  })
})
