import { describe, expect, it } from 'vitest'
import { effectLines } from './Forget'

describe('Forget… effects (06 §6.14)', () => {
  it('names what goes, only what is there', () => {
    const lines = effectLines({
      record: 'rec_1',
      versions: [
        ['rec_1', 4],
        ['rec_2', 9],
      ],
      chunks: 1,
      embeddings: 0,
      notes: 2,
      derived_only_evidence: 1,
      derived_citing: 3,
      files: 0,
    })
    expect(lines).toEqual([
      '2 versions of this entry',
      '1 chunk and 0 vectors',
      '2 notes are written again without it',
      '1 lesson or fact loses its only evidence',
    ])
  })
})
