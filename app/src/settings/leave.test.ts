import { describe, expect, it } from 'vitest'
import { headLine, lastText, Outbound, stateWord, wayOf, type Way } from './leave'

const way = (over: Partial<Way>): Way => ({
  id: 'research_web',
  name: 'Research web search',
  state: 'off',
  sends: 'only the words of your question, never your record',
  target: 'no search service chosen yet',
  last_used: null,
  where: 'Settings → What can leave this Mac',
  keys: ['research.web', 'research.web.provider'],
  ...over,
})

describe('What can leave this Mac (the service’s list, D-100)', () => {
  it('reads the list of GET /api/outbound and says how many are on', () => {
    const o = Outbound.parse({
      ways: [way({}), way({ id: 'updates', state: 'on', keys: ['updates.check'] })],
      on: 1,
    })
    expect(headLine(o)).toBe('1 switched on')
    expect(headLine({ ways: [], on: 0 })).toBe('nothing is switched on')
    expect(headLine(null)).toBe('reading…')
  })

  it('names each state in words, never "not built" for a built way', () => {
    expect(stateWord(way({ state: 'on' }))).toBe('ON')
    expect(stateWord(way({ state: 'off' }))).toBe('OFF')
    expect(stateWord(way({ state: 'click', id: 'model_download' }))).toBe('EACH TIME YOU CLICK')
    expect(stateWord(way({ state: 'later', id: 'sync' }))).toBe('NOT IN THIS VERSION')
  })

  it('says when a way was last used', () => {
    expect(lastText(way({ last_used: Date.UTC(2026, 11, 3, 12) }))).toBe('last 3 Dec 2026')
    expect(lastText(way({}))).toBe('never used')
    expect(lastText(way({ id: 'agents', keys: [] }))).toBe('never read')
    expect(lastText(way({ state: 'later' }))).toBe('')
  })

  it('finds the row a switch of this page belongs to', () => {
    const o = { ways: [way({}), way({ id: 'carry_copy', keys: ['carry.allow_copy'], state: 'on' })], on: 1 }
    expect(wayOf(o, 'carry.allow_copy')?.state).toBe('on')
    expect(wayOf(o, 'research.web.provider')?.id).toBe('research_web')
    expect(wayOf(null, 'research.web')).toBeUndefined()
  })

  it('refuses a state the page does not know', () => {
    expect(() => Outbound.parse({ ways: [{ ...way({}), state: 'maybe' }], on: 0 })).toThrow()
  })
})
