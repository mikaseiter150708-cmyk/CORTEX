import { describe, expect, it } from 'vitest'
import { accessLabel, allowText, cell, deleteText, moved, reason, Spaces } from './model'

describe('spaces model', () => {
  it('reads the answer of the service', () => {
    const v = Spaces.parse({
      spaces: [
        {
          id: 'spc_1',
          name: 'Business',
          slug: 'business',
          color: 'var(--c1)',
          icon: null,
          ai_access: 'all',
          sealed: false,
          sensitive: false,
          description: null,
          sort: 1,
          created_by: 'user',
          created_at: 1,
          records: 23076,
          notes: 6111,
        },
      ],
      unsorted: { records: 3211, notes: 0 },
    })
    expect(v.spaces[0]?.name).toBe('Business')
    expect(v.unsorted.records).toBe(3211)
  })

  it('names the three kinds of AI access', () => {
    expect(accessLabel('none')).toBe('None')
    expect(accessLabel('local_only')).toBe('Local only')
    expect(accessLabel('all')).toBe('All')
  })

  it('moves a row before the row it is dropped on', () => {
    const ids = ['a', 'b', 'c', 'd']
    expect(moved(ids, 0, 2)).toEqual(['b', 'a', 'c', 'd'])
    expect(moved(ids, 3, 0)).toEqual(['d', 'a', 'b', 'c'])
    expect(moved(ids, 1, 4)).toEqual(['a', 'c', 'd', 'b'])
    expect(moved(ids, 2, 2)).toEqual(ids)
    expect(moved(ids, 9, 0)).toEqual(ids)
  })

  it('writes the two questions as the spec words them', () => {
    expect(deleteText({ name: 'Writing', records: 9120, notes: 1840 })).toBe(
      'Delete Writing? Its 10,960 entries become unsorted. Nothing is forgotten.',
    )
    expect(deleteText({ name: 'Empty', records: 1, notes: 0 })).toBe(
      'Delete Empty? Its 1 entry becomes unsorted. Nothing is forgotten.',
    )
    expect(allowText('Medical', [])).toBe(
      'Health details of other people are still held back. Your own entries in Medical could be sent to any AI you set up.',
    )
    expect(allowText('Medical', ['Anthropic', 'OpenAI'])).toContain('sent to Anthropic, OpenAI.')
  })

  it('says in one sentence why a change did not go through', () => {
    expect(reason('CONFLICT', 'name_taken: there is already a space called Writing')).toBe(
      'There is already a space with this name.',
    )
    expect(reason('INVALID_ARGUMENT', 'name is longer than 60 characters')).toBe(
      'name is longer than 60 characters',
    )
    expect(reason('CORTEX_UNAVAILABLE', 'x')).toBe('The CORTEX service is not running.')
    expect(cell(null)).toBe('–')
    expect(cell(23076)).toBe('23076')
  })
})
