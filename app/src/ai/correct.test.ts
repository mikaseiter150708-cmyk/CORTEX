import { describe, expect, it } from 'vitest'
import { corrected } from './correct'
import { TableAnswer } from './model'

describe('Talk to it: "this is wrong, it should say 400, not 4,000" (08 §5.17 step 4)', () => {
  it('replaces the wrong words where they stand, the rest of the entry stays', () => {
    expect(corrected('The first print run of the chapbook is 4,000 copies.', '4,000', '400')).toBe(
      'The first print run of the chapbook is 400 copies.',
    )
  })
  it('takes the new words when the wrong ones are not in the entry', () => {
    expect(corrected('No number here.', '4,000', '400')).toBe('400')
    expect(corrected(null, '4,000', '400')).toBe('400')
    expect(corrected('It is 4,000.', null, '400')).toBe('400')
  })
})

describe('build_table answer (07 §2.8.6, step 2)', () => {
  it('reads the service answer with rows and columns', () => {
    const t = TableAnswer.parse({
      shown: 'table_builder',
      rows: ['atlas', 'tidepool'],
      columns: ['2026-03', '2026-04'],
      cells: [
        [1, 2],
        [3, 4],
      ],
      saved_table: null,
      undo: 'act_1',
    })
    expect(t.down).toEqual(['atlas', 'tidepool'])
    expect(t.across).toEqual(['2026-03', '2026-04'])
  })
})
