import { describe, expect, it } from 'vitest'
import {
  ConflictBody,
  Inbox,
  PlaceBody,
  WordingBody,
  answeredLine,
  groupCount,
  keyAnswer,
  openLine,
  placeAbout,
  step,
  suggestionLine,
  visible,
  wordingRows,
  type Item,
  dueLine,
  suggestedWord,
  ymdLabel,
  type DueBody,
} from './model'

const card = (over: Partial<Item>): Item => ({
  id: 'inb_a',
  kind: 'space_unsure',
  group: 'spaces',
  head: 'WHERE DOES THIS GO?',
  title: 'Is this Business?',
  body: null,
  actions: [
    { id: 'accept', label: 'Business', needs: null },
    { id: 'other', label: 'Other space', needs: 'space' },
    { id: 'unsorted', label: 'Leave unsorted', needs: null },
  ],
  status: 'open',
  resolution: null,
  created_at: 0,
  resolved_at: null,
  ...over,
})

describe('inbox: the list', () => {
  const items = [card({}), card({ id: 'inb_b', kind: 'lesson_conflict', group: 'lessons' })]
  it('filters by segment and counts the open cards', () => {
    expect(visible(items, 'all')).toHaveLength(2)
    expect(visible(items, 'lessons').map((i) => i.id)).toEqual(['inb_b'])
    expect(visible(items, 'other')).toEqual([])
    const counts = { open: 2, done: 5, spaces: 1, lessons: 1, other: 0 }
    expect(groupCount(counts, 'all')).toBe(2)
    expect(groupCount(counts, 'spaces')).toBe(1)
    expect(openLine(0)).toBe('Nothing to decide')
    expect(openLine(3)).toBe('3 to decide')
  })
  it('reads what the service answers with, kinds it does not know included', () => {
    const inbox = Inbox.parse({
      items: [
        {
          ...card({ kind: 'outcome_check', group: 'other', actions: [] }),
          object_type: 'note',
          object_id: 'x',
        },
      ],
      counts: { open: 1, done: 0, spaces: 0, lessons: 0, other: 1 },
      spaces: [],
      projects: [],
    })
    expect(inbox.items[0]?.actions).toEqual([])
  })
})

describe('inbox: what a card says', () => {
  it('shows the suggestion as "Business · 54% sure" (08 §5.5)', () => {
    const b = PlaceBody.parse({
      field: 'space',
      suggestion: { id: 'spc_x', name: 'Business', sure: 0.544 },
      records: 4,
      conversation: { id: 'conv_x', title: 'Offer for the furniture shop', messages: 12 },
      record: { id: 'rec_x', short: 'rec_7', at: 0, speaker: 'user', excerpt: 'write the offer' },
    })
    expect(suggestionLine(b)).toBe('Business · 54% sure')
    expect(placeAbout(b)).toBe('Offer for the furniture shop · 4 entries unsure')
    expect(placeAbout({ ...b, conversation: null, records: 1 })).toBe('1 entry unsure')
    expect(suggestionLine({ ...b, suggestion: { id: null, name: 'Business', sure: null } })).toBe('Business')
  })
  it('lays a wording suggestion beside the words of the person', () => {
    const brief = {
      id: 'les_x',
      rule: 'Ask first.',
      severity: 'high',
      status: 'active',
      said_at: 0,
      quote: null,
      record_id: null,
      source: null,
    }
    const b = WordingBody.parse({
      lesson: brief,
      current: { rule: 'Ask first.' },
      suggested: { rule: 'Always ask first.', applies_when: 'long renders' },
    })
    expect(wordingRows(b)).toEqual([
      { name: 'Rule', current: 'Ask first.', suggested: 'Always ask first.' },
      { name: 'Applies when', current: '', suggested: 'long renders' },
    ])
    expect(ConflictBody.safeParse({ new: brief, old: { ...brief, id: 'les_y' } }).success).toBe(true)
    expect(ConflictBody.safeParse({ new: brief, old: null }).success).toBe(false)
  })
  it('says how a card was decided', () => {
    const at = new Date(2026, 11, 4, 9).getTime()
    expect(
      answeredLine({
        status: 'resolved',
        resolution: { action: 'accept', label: 'Business' },
        resolved_at: at,
      }),
    ).toBe('Answered: Business · 4 Dec 2026')
    expect(answeredLine({ status: 'dismissed', resolution: null, resolved_at: null })).toBe('Dismissed')
  })
})

describe('inbox: keyboard (08 §5.5)', () => {
  it('answers with 1–4 in the order of the buttons, Z puts the card away', () => {
    const c = card({})
    expect(keyAnswer(c, '1')).toEqual({ action: 'accept' })
    expect(keyAnswer(c, '2')).toBeNull() // "Other space" needs a choice from its menu
    expect(keyAnswer(c, '3')).toEqual({ action: 'unsorted' })
    expect(keyAnswer(c, '4')).toBeNull()
    expect(keyAnswer(c, 'z')).toBe('dismiss')
    expect(keyAnswer(c, 'x')).toBeNull()
    expect(keyAnswer(c, '0')).toBeNull()
  })
  it('moves with J and K and stays at the ends', () => {
    const ids = ['a', 'b', 'c']
    expect(step(ids, null, 1)).toBe('a')
    expect(step(ids, null, -1)).toBe('c')
    expect(step(ids, 'a', 1)).toBe('b')
    expect(step(ids, 'c', 1)).toBe('c')
    expect(step(ids, 'a', -1)).toBe('a')
    expect(step(ids, 'gone', 1)).toBe('a')
    expect(step([], null, 1)).toBeNull()
  })
})

describe('prediction cards (spec 24)', () => {
  it('says what a "Did it hold?" card is about', () => {
    const b: DueBody = {
      direction: {
        id: 'dir_1',
        statement: 'The beta ships',
        criterion: 'Ten users run it',
        check_by: '2027-06-30',
        probability: 0.7,
        commit_seq: 5,
        committed_at: new Date(2026, 11, 3, 12).getTime(),
        status: 'open',
      },
      suggested: 'confirmed',
      record: null,
    }
    expect(dueLine(b)).toBe('Predicted 3 Dec 2026 · check by 30 Jun 2027 · 70%')
    expect(dueLine({ ...b, direction: null })).toBe('This prediction no longer exists.')
    expect(suggestedWord('confirmed')).toBe('Held')
    expect(suggestedWord('disproved')).toBe('Failed')
    expect(suggestedWord('dropped')).toBe('Void')
    expect(suggestedWord('implemented')).toBeNull()
    expect(ymdLabel('2027-06-30')).toBe('30 Jun 2027')
  })
})
