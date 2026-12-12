import { describe, expect, it } from 'vitest'
import {
  Brief,
  closeLink,
  coverage,
  firstFive,
  hint,
  intent,
  kpis,
  newSince,
  openLink,
  period,
  quiet,
  saveStatus,
  shortPrint,
  tileSpeech,
  tileValue,
  type Tile,
} from './model'

const base = {
  day: '2026-12-03',
  written_at: 1,
  mode: 'no_ai',
  new_counts: { records: 1204, sources: 3, facts: 0, notes_updated: 0 },
  new_lessons: [
    { id: 'les_1', rule: 'Before long renders, ask first.', severity: 'critical', times_corrected: 3 },
  ],
  violated_lessons: [],
  open_conflicts: 2,
  inbox_open: 5,
  on_this_day: [],
  forgotten_ideas: [],
  unconnected_thoughts: [],
  archived_lessons: [],
  recall_stats: {
    reads_today: 41,
    by_client: { 'claude-code': 41 },
    lessons_delivered: 3,
    mistakes_avoided_estimate: 1,
  },
  mistakes_avoided_benchmark: null,
  sealed: {
    day: '2026-12-02',
    status: 'stamped',
    fingerprint: '9f3a0000000000000000000000000000000000000000000000000000c21e',
  },
}

describe('morning brief (08 §5.2)', () => {
  it('reads the service payload and words the four numbers', () => {
    const b = Brief.parse(base)
    const k = kpis(b)
    expect(k.map((x) => x.label)).toEqual([
      'read by your AIs',
      'mistakes avoided',
      'new lessons',
      'to decide',
    ])
    expect(k.map((x) => x.value)).toEqual(['41', '–', '1', '2'])
    expect(k[1]?.title).toBe('Run the replay benchmark in Settings → Memory to measure this.')
    expect(shortPrint(b.sealed?.fingerprint ?? null)).toBe('9f3a…c21e')
    expect(newSince(b)).toBe('1,204 entries · 3 sources')
    expect(quiet(b)).toBe(false)
  })

  it('shows the benchmark with its interval, or says it is too few', () => {
    const b = Brief.parse({
      ...base,
      mistakes_avoided_benchmark: {
        value: 0.87,
        headline: 'repeat cases',
        n: 64,
        ci95: [0.76, 0.95],
        model: 'm',
        date: '2026-11-29',
      },
    })
    const k = kpis(b)[1]
    expect(k?.value).toBe('87%')
    expect(k?.title).toBe('(n = 64, 95 % CI 76–95 %, 2026-11-29, m)')
    const few = Brief.parse({
      ...base,
      mistakes_avoided_benchmark: { value: 0, headline: 'Too few mistakes to measure' },
    })
    expect(kpis(few)[1]?.value).toBe('–')
  })

  it('is quiet when nothing happened, five rows at most', () => {
    const empty = Brief.parse({
      ...base,
      new_counts: { ...base.new_counts, records: 0 },
      new_lessons: [],
      open_conflicts: 0,
    })
    expect(quiet(empty)).toBe(true)
    expect(firstFive([1, 2, 3, 4, 5, 6, 7], false)).toEqual({ shown: [1, 2, 3, 4, 5], more: 2 })
    expect(firstFive([1, 2, 3, 4, 5, 6, 7], true).more).toBe(0)
  })
})

describe('quick capture (08 §5.13)', () => {
  it('reads the prefixes', () => {
    expect(intent('note Buy milk')).toBe('daily')
    expect(intent('new note Pricing')).toBe('new_note')
    expect(intent('notebook')).toBe('entry')
    expect(hint('note x')).toBe("Adds to today's daily note")
    expect(hint('new note x')).toBe('Starts a new note')
    expect(hint('x')).toBe('Saved as an entry and sorted')
  })
})

describe('write editor (08 §5.14)', () => {
  it('finds the open [[ and closes it with the chosen title', () => {
    const t = 'See [[Pri'
    expect(openLink(t, t.length)).toEqual({ start: 4, typed: 'Pri' })
    expect(openLink('See [[Done]] x', 14)).toBeNull()
    expect(closeLink(t, t.length, 'Pricing')).toEqual({ text: 'See [[Pricing]]', caret: 15 })
    expect(closeLink('a [[Pr]] b', 5, 'Pricing')?.text).toBe('a [[Pricing]] b')
  })
  it('words the save status', () => {
    expect(saveStatus('saving', null)).toBe('Saving…')
    expect(saveStatus('error', null, 'disk full')).toBe('Not saved · disk full')
    expect(saveStatus('idle', null)).toBe('')
  })
})

describe('looking back (08 §5.18)', () => {
  it('words a period', () => {
    expect(period({ topic: 't', from: '2026-01', to: '2026-05', sentence: '', quotes: [], size: 1 })).toBe(
      'Jan 2026 – May 2026',
    )
  })
})

describe('energy tiles (12 §3)', () => {
  const t = (status: string, value: number | null, unit = 'Wh', uncovered = 0): Tile => ({
    tile: 'ENERGY_EST',
    status,
    label: status === 'estimate' ? '≈ estimate' : 'no reliable estimate',
    value,
    unit,
    covered: 2,
    uncovered,
  })
  it('never shows a number without a source', () => {
    expect(tileValue(t('no_reliable_estimate', null))).toBe('no reliable estimate')
    expect(tileValue(t('estimate', 0.48))).toBe('0.480 Wh')
    expect(tileValue(t('estimate', 1520, 'ml'))).toBe('1.52 l')
    expect(tileSpeech(t('estimate', 0.48))).toBe('ENERGY_EST, 0.480 Wh, estimate')
    expect(tileSpeech(t('no_reliable_estimate', null))).toBe('ENERGY_EST, no reliable estimate')
    expect(coverage(t('estimate', 1, 'Wh', 2))).toBe('2 requests without a sourced factor not counted')
  })
})
