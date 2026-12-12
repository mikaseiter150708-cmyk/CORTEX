import { describe, expect, it } from 'vitest'
import { badge, ownNumber, parts, previewLine } from './model'

describe('Research model (02 §7, 08 §5.23)', () => {
  it('names the four markers as 08 §5.23 does', () => {
    expect(badge('known')).toBe('KNOWN')
    expect(badge('new')).toBe('NEW')
    expect(badge('contradicts_decision')).toBe('CONTRADICTS A DECISION')
    expect(badge('contradicts_dead_end')).toBe('CONTRADICTS A DEAD END')
  })
  it('keeps own entries and web pages apart in a sentence', () => {
    const p = parts({
      text: 'Electron is the best choice. [web:1] [own:rec_A]',
      cites: [
        { kind: 'web', ref: '1' },
        { kind: 'own', ref: 'rec_A' },
      ],
      mark: 'contradicts_dead_end',
      against: null,
    })
    expect(p).toEqual({ text: 'Electron is the best choice.', own: ['rec_A'], web: [1] })
    expect(
      ownNumber([{ kind: 'record', id: 'rec_A', label: '', date: '', quote: '', speaker: null }], 'rec_A'),
    ).toBe(1)
  })
  it('says what would leave the Mac, or why nothing can', () => {
    expect(
      previewLine({
        queries: ['sync server database'],
        search: 'SearXNG at s.example',
        ai: 'No AI · on this Mac',
        web_ready: true,
        why_not: null,
        removed: ['Anna'],
      }),
    ).toBe('Would send “sync server database” to SearXNG at s.example · synthesis: No AI · on this Mac')
    expect(
      previewLine({
        queries: [],
        search: null,
        ai: 'x',
        web_ready: false,
        why_not: 'Web search is off.',
        removed: [],
      }),
    ).toBe('Web search is off.')
  })
})
