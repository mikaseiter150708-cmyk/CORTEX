import { describe, expect, it } from 'vitest'
import { Output, Report, ready, tileLine, liveNote, words, TILES, type Estimate } from './model'
import { wire } from './store'

const est = (over: Partial<Estimate>): Estimate => ({
  format: 'report',
  label: 'Search “sync”',
  entries: 9,
  passages: 9,
  input_tokens: 0,
  output_tokens: 0,
  seconds: 1,
  target: 'No AI · on this Mac',
  held_back: 0,
  large: null,
  needs_model: null,
  line: 'No AI · on this Mac · ~1 s · 9 entries',
  ...over,
})

describe('Studio model (02 §6, 08 §5.22)', () => {
  it('has the seven tiles of 08 §5.22 in order', () => {
    expect(TILES.map((t) => t.name)).toEqual([
      'Audio briefing',
      'Mind map',
      'Cards',
      'Quiz',
      'Timeline',
      'Report',
      'Outline',
    ])
  })
  it('estimates read as the tile line, and a format that needs a model says so', () => {
    expect(tileLine(est({}))).toBe('~1 s · on this Mac')
    expect(tileLine(est({ needs_model: 'Needs an AI model. Choose one in Settings → AI.' }))).toBe(
      'Needs an AI model',
    )
    expect(tileLine(undefined)).toBe('')
    // the audio tile without a model points at Notebooks, which reads aloud with this Mac's voice
    expect(tileLine(est({ needs_model: 'Needs an AI model. Choose one in Settings → AI.' }), 'audio')).toBe(
      'Needs an AI model · Notebooks reads it',
    )
  })
  it('selections are complete before they resolve, and go out in the spec form', () => {
    expect(ready({ kind: 'search', query: 's' })).toBe(false)
    expect(ready({ kind: 'search', query: 'sync server' })).toBe(true)
    expect(ready({ kind: 'period', from: '2026-12-01', to: '2026-11-01' })).toBe(false)
    expect(ready({ kind: 'period', from: '2026-11-01', to: '2026-12-01' })).toBe(true)
    expect(wire({ kind: 'space', spaceId: 'spc_1' })).toEqual({ kind: 'space', spaceId: 'spc_1' })
    expect(wire({ kind: 'period', from: '2026-11-01', to: '2026-12-01' })).toEqual({
      kind: 'period',
      from: '2026-11-01T00:00:00Z',
      to: '2026-12-01T00:00:00Z',
    })
  })
  it('live references: a forgotten source is a tombstone, a live one nothing (02 §2.3)', () => {
    const live = [
      { n: 1, state: 'live', note: null },
      { n: 2, state: 'forgotten', note: 'Forgotten on 3 December 2026' },
    ]
    expect(liveNote(live, 1)).toBeNull()
    expect(liveNote(live, 2)?.note).toBe('Forgotten on 3 December 2026')
  })
  it('bullets count their words like 02 §6.8', () => {
    expect(words('one two three four five six seven eight nine ten eleven twelve…')).toBe(12)
  })
  it('parses an output and its report body', () => {
    const o = Output.parse({
      id: 'std_1',
      format: 'report',
      title: 'Report: x',
      selection: { kind: 'search', query: 'x' },
      selection_hash: 'a'.repeat(64),
      refs_count: 2,
      options: {},
      body: {
        title: 'Report: x',
        length: '1 page',
        intro: 'From 2 sources.',
        sections: [{ key: 'summary', heading: 'Summary', items: [{ text: 'It works.', refs: [1] }] }],
        footnotes: [],
        mode: 'extractive',
      },
      mode: 'extractive',
      model: null,
      dropped_statements: 0,
      version: 1,
      notebook_id: null,
      record_id: null,
      fingerprint: null,
      file_path: null,
      created_by: 'human',
      created_at: 1,
      live: [],
    })
    expect(Report.parse(o.body).sections[0]?.heading).toBe('Summary')
  })
})
