import { describe, expect, it } from 'vitest'
import {
  attemptsLabel,
  deadEndMeta,
  emptyDeadEnds,
  emptyDirections,
  firstLabel,
  lifelinePoints,
  MAX_POINTS,
  parseEvidence,
  speakerLabel,
  arcShare,
  dateLabel,
  overdueDays,
  parseDay,
  percentLabel,
  checkLine,
  daysLeft,
  parsePercent,
  predictionsLine,
  type LifeEvent,
} from './model'

// local noon, so the day is the same in every time zone the tests run in
const at = (y: number, m: number, d: number): number => new Date(y, m - 1, d, 12).getTime()
const ev = (what: string, t: number, note: string | null = null): LifeEvent => ({ at: t, what, seq: 1, note })

describe('directions model', () => {
  it('draws the idea as a circle, attempts as dots and the last outcome as a diamond', () => {
    const line = [
      ev('raised', at(2026, 10, 12)),
      ev('mentioned', at(2026, 10, 20)),
      ev('dead_end', at(2026, 11, 1), 'Support cost too much.'),
      ev('tested', at(2026, 11, 20)),
      ev('held', at(2026, 12, 1), 'All three stayed.'),
    ]
    const base = { sealed_at: at(2026, 12, 2), first_claimed_at: at(2026, 10, 12), lifeline: line }
    const held = lifelinePoints({ ...base, status: 'held' })
    expect(held.map((p) => p.type)).toEqual(['idea', 'attempt', 'attempt', 'outcome'])
    expect(held[0]?.title).toBe('Idea · 12 Oct 2026')
    expect(held[1]?.title).toBe('Dead end · 1 Nov 2026 · Support cost too much.')
    expect(held[3]?.title).toBe('Held · 1 Dec 2026 · All three stayed.')
    // an open idea has no diamond; mentions are never points
    const open = lifelinePoints({ ...base, status: 'open', lifeline: line.slice(0, 3) })
    expect(open.map((p) => p.type)).toEqual(['idea', 'attempt'])
    // a dead end after the outcome stays a dot, the outcome keeps the diamond
    const late = lifelinePoints({
      ...base,
      status: 'failed',
      lifeline: [ev('raised', 1), ev('failed', 2), ev('dead_end', 3)],
    })
    expect(late.map((p) => p.type)).toEqual(['idea', 'outcome', 'attempt'])
    const many = lifelinePoints({
      ...base,
      status: 'open',
      lifeline: Array.from({ length: 40 }, (_, i) => ev('dead_end', i)),
    })
    expect(many).toHaveLength(MAX_POINTS)
    expect(many[0]?.type).toBe('idea')
  })

  it('counts attempts and words the first date', () => {
    expect(attemptsLabel({ attempts: 0 })).toBe('no attempt yet')
    expect(attemptsLabel({ attempts: 1 })).toBe('1 attempt')
    expect(attemptsLabel({ attempts: 3 })).toBe('3 attempts')
    const sealed = at(2026, 12, 2)
    expect(firstLabel({ sealed_at: sealed, first_claimed_at: sealed, verified: true })).toBe(
      'first 2 Dec 2026',
    )
    expect(firstLabel({ sealed_at: sealed, first_claimed_at: null, verified: false })).toBe(
      'first 2 Dec 2026',
    )
    expect(firstLabel({ sealed_at: sealed, first_claimed_at: at(2024, 3, 12), verified: false })).toBe(
      'first 12 Mar 2024 (claimed) · sealed since 2 Dec 2026',
    )
    expect(deadEndMeta({ sealed_at: sealed, claimed_at: at(2026, 5, 9), sources: 2 })).toBe(
      '9 May 2026 · 2 sources',
    )
    expect(deadEndMeta({ sealed_at: sealed, claimed_at: null, sources: 1 })).toBe('2 Dec 2026 · 1 source')
  })

  it('has a sentence for every empty column', () => {
    expect(emptyDirections('open', '')).toBe(
      'No open ideas found yet. Ideas appear when you write ‘what if’ or ‘we should’.',
    )
    expect(emptyDirections('held', '')).toBe(
      'No held directions yet. They appear when you record an outcome.',
    )
    expect(emptyDirections('all', ' seat ')).toBe('No direction matches “seat”.')
    expect(emptyDeadEnds('')).toBe('No dead ends yet. Failed attempts are kept here with their reason.')
    expect(emptyDeadEnds('ort')).toBe('No dead end matches “ort”.')
  })

  it('reads entry ids of the evidence field and names the first that is none', () => {
    expect(parseEvidence('')).toEqual({ ids: [], bad: null })
    expect(parseEvidence(' rec_01AB, rec_12  rec_01AB ')).toEqual({ ids: ['rec_01AB', 'rec_12'], bad: null })
    expect(parseEvidence('rec_1 note_2')).toEqual({ ids: [], bad: 'note_2' })
    expect(speakerLabel({ speaker: 'user', author: 'human' })).toBe('You')
    expect(speakerLabel({ speaker: 'assistant', author: 'machine' })).toBe('AI')
    expect(speakerLabel({ speaker: 'other', author: 'quoted' })).toBe('Someone else')
  })
})

describe('check dates (spec 24)', () => {
  it('writes the check line and the count with its base', () => {
    expect(checkLine({ check_by: '2027-06-30', criterion: 'ten users run it' })).toBe(
      'Check by 30 Jun 2027 · Holds if ten users run it',
    )
    const line = predictionsLine({ checked: 12, held: 7, failed: 3, void: 2, open: 9, total: 21 })
    expect(line).toBe('12 checked · 7 held · 3 failed · 2 void · 9 open')
    // every part is there: no number without its base
    for (const w of ['checked', 'held', 'failed', 'void', 'open']) expect(line).toContain(w)
  })
  it('closes the arc with the time to the check date', () => {
    const p = { check_by: '2026-10-20', committed_at: new Date(2026, 9, 10, 12).getTime() }
    expect(arcShare(p, '2026-10-10')).toBe(0)
    expect(arcShare(p, '2026-10-15')).toBe(0.5)
    expect(arcShare(p, '2026-10-25')).toBe(1)
    expect(arcShare({ ...p, committed_at: null }, '2026-10-15')).toBe(0)
    expect(daysLeft('2026-10-20', '2026-10-19')).toBe('in 1 day')
    expect(daysLeft('2026-10-20', '2026-10-20')).toBe('due today')
    expect(daysLeft('2026-10-20', '2026-10-23')).toBe('3 days overdue')
  })
  it('reads the probability as a whole percent from 1 to 99', () => {
    expect(parsePercent('')).toEqual({ value: null, bad: false })
    expect(parsePercent('70 %')).toEqual({ value: 70, bad: false })
    expect(parsePercent('5%')).toEqual({ value: 5, bad: false })
    for (const bad of ['0', '100', 'x', '7.5']) expect(parsePercent(bad).bad).toBe(true)
  })
})

describe('check-date field in the house format (spec 24, 09 §6.0, critic p5 item 12)', () => {
  it('reads the usual ways of writing a day and refuses days that do not exist', () => {
    expect(parseDay('31 Mar 2027')).toBe('2027-03-31')
    expect(parseDay('31 March 2027')).toBe('2027-03-31')
    expect(parseDay('2027-03-31')).toBe('2027-03-31')
    expect(parseDay('31.03.2027')).toBe('2027-03-31')
    expect(parseDay('1/4/2027')).toBe('2027-04-01')
    expect(parseDay('3 Okt 2027')).toBe('2027-10-03')
    expect(parseDay('31 Feb 2027')).toBeNull()
    expect(parseDay('2027-13-01')).toBeNull()
    expect(parseDay('soon')).toBeNull()
    expect(parseDay('')).toBeNull()
    expect(dateLabel('2027-03-31')).toBe('31 Mar 2027')
  })
  it('writes a percent without a space and counts the days past the check date', () => {
    expect(percentLabel(0.8)).toBe('80%')
    expect(overdueDays('2026-12-04', '2026-12-06')).toBe(2)
    expect(overdueDays('2026-12-08', '2026-12-06')).toBe(0)
  })
})
