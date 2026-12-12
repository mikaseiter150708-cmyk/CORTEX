import { describe, expect, it, vi } from 'vitest'

// the canvas store reads the reduced-motion preference when it is created
vi.hoisted(() => {
  window.matchMedia = ((q: string) => ({
    matches: false,
    media: q,
    addEventListener: () => undefined,
    removeEventListener: () => undefined,
  })) as unknown as typeof window.matchMedia
})
import {
  bannerPrefix,
  chipCode,
  clientName,
  failReason,
  isoDay,
  leftOutLine,
  noticeOf,
  pieces,
  usedCitations,
  type Citation,
} from './model'
import { parseCommand, periodOf, topicOf } from './talk'
import { actionLine, formIn } from './window'
import { periodWords, referent, refreshed, showSentence } from './store'

const c = (n: number, type = 'record', id = 'rec_01JF0K2M9QX8812'): Citation => ({
  n,
  type,
  id,
  quote: 'CORTEX app',
  record_ids: [id],
  date: '2026-03-12',
  claimed: true,
  speaker: 'user',
})

describe('answers with evidence (05 §19.3)', () => {
  it('splits an answer at its markers, world tags apart', () => {
    expect(pieces('On 30 Nov [2][3], and [world] too.')).toEqual([
      { kind: 'text', text: 'On 30 Nov ' },
      { kind: 'cite', n: 2 },
      { kind: 'cite', n: 3 },
      { kind: 'text', text: ', and ' },
      { kind: 'world' },
      { kind: 'text', text: ' too.' },
    ])
    expect(pieces('no markers')).toEqual([{ kind: 'text', text: 'no markers' }])
  })
  it('names cited objects with short mono marks', () => {
    expect(chipCode(c(1))).toBe('rec·8812')
    expect(chipCode(c(1, 'decision', 'dec_01JFA2B7X'))).toBe('dec·2B7X')
    expect(chipCode({ type: 'note', id: 'note_1', quote: 'A very long note title' })).toBe(
      'note·A very long n…',
    )
  })
  it('lists the citations a text uses in their order, all of them for an extractive answer', () => {
    const all = [c(1), c(2), c(3)]
    expect(usedCitations('b [3] a [1] again [3]', all).map((x) => x.n)).toEqual([3, 1])
    expect(usedCitations('Closest passages in your record:', all)).toHaveLength(3)
  })
  it('says dates, reasons and clients as the spec writes them', () => {
    expect(isoDay('2026-06-04')).toBe('4 Jun 2026')
    expect(failReason('BUDGET_EXCEEDED', 'x')).toBe('The budget for this month is used up.')
    expect(failReason('WHATEVER', 'as given')).toBe('as given')
    expect(clientName('claude-code')).toBe('Claude Code')
    expect(clientName('proxy:raycast')).toBe('Raycast (proxy)')
    expect(bannerPrefix('app')).toBe('YOUR AI')
    expect(bannerPrefix('claude-code')).toBe('CLAUDE CODE')
    expect(bannerPrefix('lesson')).toBe('NEW LESSON')
  })
})

describe('Talk to it (08 §5.17)', () => {
  const now = new Date(2026, 11, 2, 19, 2)
  it('reads time phrases relative to now', () => {
    expect(periodOf('from last spring', now)?.label).toBe('1 Mar 2026 – 31 May 2026')
    expect(periodOf('last winter', now)?.label).toBe('1 Dec 2025 – 28 Feb 2026')
    expect(periodOf('last winter', new Date(2027, 0, 10))?.label).toBe('1 Dec 2025 – 28 Feb 2026')
    expect(periodOf('this winter', new Date(2027, 0, 10))?.label).toBe('1 Dec 2026 – 28 Feb 2027')
    expect(periodOf('last month', now)?.label).toBe('1 Nov 2026 – 30 Nov 2026')
    expect(periodOf('in March 2025', now)?.label).toBe('1 Mar 2025 – 31 Mar 2025')
    expect(periodOf('in 2024', now)?.label).toBe('1 Jan 2024 – 31 Dec 2024')
    expect(periodOf('my thesis', now)).toBeNull()
  })
  it('finds what a sentence is about', () => {
    expect(topicOf('everything about my thesis from last spring')).toBe('thesis')
    expect(topicOf('the render queue in March')).toBe('render queue')
    // a form is not a topic: "show me the clusters" claims nothing about "clusters"
    expect(parseCommand('Show me the clusters')).toMatchObject({ kind: 'show', topic: '' })
    expect(parseCommand('Show me my projects as clusters')).toMatchObject({ kind: 'show', topic: 'projects' })
    expect(topicOf('everything about the merge queue from last spring as clusters')).toBe('merge queue')
  })
  it('turns the six tutorial sentences into their commands', () => {
    const cmd = (s: string): string => parseCommand(s, now).kind
    expect(parseCommand('Show me everything about my thesis from last spring', now)).toMatchObject({
      kind: 'show',
      topic: 'thesis',
      period: { label: '1 Mar 2026 – 31 May 2026' },
    })
    expect(parseCommand('Make a table of projects by month', now)).toEqual({
      kind: 'table',
      down: 'projects',
      across: 'month',
    })
    expect(cmd('When did I first raise this idea?')).toBe('ask')
    expect(parseCommand('This is wrong, it should say 400, not 4,000', now)).toEqual({
      kind: 'correct',
      to: '400',
      from: '4,000',
    })
    expect(cmd('These two folders are the same project')).toBe('merge_folders')
    expect(cmd('Bring my notes up to date')).toBe('refresh_notes')
    expect(cmd('undo')).toBe('undo')
  })
  it('names forms and says what the AI shows', () => {
    expect(formIn('show me my projects as clusters')).toBe('clusters')
    expect(formIn('open the brain')).toBe('anatomy')
    expect(formIn('nothing here')).toBeNull()
    expect(periodWords('Show me everything about my thesis from last spring')).toBe('last spring')
    expect(showSentence('thesis', 'last spring', null)).toBe('Your AI is showing your thesis, last spring')
  })
  it('names only what was applied: a topic with no entry is not claimed as shown', () => {
    expect(showSentence('render queue', 'last spring', null, 'Your AI', 214)).toBe(
      'Your AI is showing your render queue, last spring',
    )
    expect(showSentence('render queue', 'last spring', null, 'Your AI', 0)).toBe(
      'Your AI is showing last spring; nothing about render queue',
    )
    expect(showSentence('render queue', null, null, 'Your AI', 0)).toBe(
      'Your AI found nothing about render queue to show',
    )
  })
  it('keeps the counts of the canvas in the action line', () => {
    expect(actionLine('Anatomy', '1 Mar – 31 May 2026', 16280, 'render queue', 214)).toBe(
      'Anatomy · 1 Mar – 31 May 2026 · 16,280 entries · 214 about “render queue”',
    )
    expect(actionLine('Anatomy', '1 Mar – 31 May 2026', 16280, 'render queue', 0)).toBe(
      'Anatomy · 1 Mar – 31 May 2026 · 16,280 entries · nothing about “render queue”',
    )
    expect(actionLine('Clusters', null, null, 'thesis', 3)).toBe('Clusters · 3 entries about “thesis”')
  })
  it('says what keeps the AI from answering, word for word (08 §5.9)', () => {
    expect(noticeOf('NO_PROVIDER')).toEqual({ kind: 'none' })
    expect(noticeOf('BUDGET_EXCEEDED', new Date(2026, 11, 6))).toEqual({
      kind: 'budget',
      resets: '1 Jan 2027',
    })
    expect(noticeOf('INTERNAL')).toBeNull()
    expect(leftOutLine(['Medical'])).toBe('Medical was left out: it is local only.')
    expect(leftOutLine(['Medical', 'Family'])).toBe('Medical and Family were left out: they are local only.')
    expect(leftOutLine([])).toBeNull()
  })

  it('reads "this idea" as the topic last asked to see (08 §5.17 step 3)', () => {
    expect(referent('When did I first raise this idea?', 'thesis')).toEqual({
      question: 'When did I first raise thesis?',
      lead: '“this idea” is your thesis, from what you last asked to see.',
    })
    expect(referent('When did I first raise this?', 'merge queue')?.question).toBe(
      'When did I first raise merge queue?',
    )
    expect(referent('When did I first raise this idea?', null)).toBeNull()
    expect(referent('What is my rhythm?', 'thesis')).toBeNull()
  })

  it('says what the note refresh did, with the entries the new version came from (step 6)', () => {
    const r = refreshed({
      undo: 'act_1',
      updated: [
        {
          ref: 'note_1',
          title: 'Thesis: Memory and Machines',
          version: 2,
          new_sources: 4,
          source_items: [
            {
              id: 'rec_1',
              quote: 'The method chapter is done.',
              date: '2026-12-06',
              claimed: false,
              speaker: 'user',
            },
            {
              id: 'rec_2',
              quote: 'Next: the conclusion.',
              date: '2026-12-06',
              claimed: false,
              speaker: 'user',
            },
          ],
        },
      ],
      skipped: [],
    })
    expect(r.updated).toBe(1)
    expect(r.text).toBe(
      'The note “Thesis: Memory and Machines” is up to date: version 2, from 4 entries. Its new lines come from [1] [2]. Each line names the entry it came from.',
    )
    expect(r.line).toBe('note “Thesis: Memory and Machines” · from 4 entries')
    expect(r.citations.map((c) => [c.n, c.id, c.claimed])).toEqual([
      [1, 'rec_1', false],
      [2, 'rec_2', false],
    ])
    // never "up to date" for notes that were not written
    expect(refreshed({ updated: [], skipped: [{ ref: 'note_2', reason: 'no_subject' }] }).text).toBe(
      '1 note is behind, but nothing new could be written into it.',
    )
    expect(refreshed({ updated: [], skipped: [] }).text).toBe('Every note is up to date.')
    expect(refreshed({ updated: [], skipped: [], queued: 'job_1' }).queued).toBe(true)
  })

  it('sends the person only to pages that exist (critic round 2: no LATER page)', () => {
    expect(failReason('NO_PROVIDER', '')).toBe('No AI is set up. Choose one in Settings → Models.')
  })
})

describe('the table answer', () => {
  it('says a full sentence and where the rest of the columns is', async () => {
    const { tableSentence, columnName } = await import('./model')
    expect(columnName('2026-03')).toBe('March 2026')
    expect(columnName('atlas')).toBe('atlas')
    const t = {
      across: ['2026-03', '2026-04', '2026-05', '2026-06', '2026-07', '2026-08'],
      down: ['atlas', 'harbor'],
      cells: [
        [1, 2, 3, 4, 5, 6],
        [0, 0, 0, 1, 0, 0],
      ],
    }
    expect(tableSentence('projects', 'month', t)).toBe(
      'Projects by month: 22 entries in 2 rows over 6 months, from March 2026 to August 2026. Below are the first 4; all 6 are in the table builder, open in Numbers.',
    )
    expect(tableSentence('projects', 'month', { across: ['2026-03'], down: ['atlas'], cells: [[2]] })).toBe(
      'Projects by month: 2 entries in 1 row over 1 month (March 2026). The table builder is open in Numbers with both axes set.',
    )
  })
})
