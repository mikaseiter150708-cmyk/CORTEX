import { describe, expect, it } from 'vitest'
import {
  LessonList,
  START,
  changes,
  confidenceWord,
  correctedLine,
  draftError,
  emptyText,
  eventWord,
  isFiltered,
  listQuery,
  roleWord,
  scopeEdit,
  scopeValue,
  scopeWord,
  severityWord,
  sourceLine,
  usage,
  type Lesson,
} from './model'

const PRJ = 'prj_01M8YY1FZQYYBN4GS3R4PWNMXR'
const SPC = 'spc_01M8YY1FZQYYBN4GS3R4PWNMXR'

const lesson: Lesson = {
  id: 'les_01M8YY1FZQYYBN4GS3R4PWNMXR',
  title: 'Ask before long renders',
  rule: 'Before long renders, ask first.',
  kind: 'avoid',
  severity: 'critical',
  confidence: 0.4,
  status: 'active',
  scope: 'global',
  space: null,
  project: null,
  times_corrected: 3,
  times_triggered: 41,
  times_violated: 2,
  last_corrected_at: new Date(2026, 10, 28, 12).getTime(),
  last_triggered_at: null,
  last_seen_at: new Date(2026, 10, 28, 12).getTime(),
  created_at: new Date(2026, 10, 1, 12).getTime(),
  created_by: 'rules',
  reviewed: false,
  merged_into: null,
  sources: 3,
  clients: ['Claude Code'],
  marks: { created: false, confirmed: false, edited: false, archived: false, fields: [] },
}

describe('lessons: what the service is asked', () => {
  it('opens on the active lessons, said last first', () => {
    expect(listQuery(START)).toBe('status=active&sort=last')
    expect(isFiltered(START)).toBe(false)
  })
  it('sends each filter as the route names it', () => {
    const q = new URLSearchParams(
      listQuery({
        ...START,
        status: 'all',
        severity: 'high',
        scope: PRJ,
        q: '  render ',
        violated: true,
        sort: 'rule',
      }),
    )
    expect(Object.fromEntries(q)).toEqual({
      status: 'all',
      sort: 'rule',
      severity: 'high',
      project: PRJ,
      q: 'render',
      violated_days: '7',
    })
    expect(listQuery({ ...START, scope: SPC })).toContain(`space=${SPC}`)
    expect(listQuery({ ...START, scope: 'global' })).toContain('scope=global')
    expect(isFiltered({ ...START, violated: true })).toBe(true)
    expect(isFiltered({ ...START, sort: 'rule', status: 'archived' })).toBe(false)
  })
  it('reads the list the service answers with', () => {
    const list = LessonList.parse({
      total: 1,
      counts: { all: 1, active: 1, archived: 0, new: 1, violated_7d: 0 },
      lessons: [{ ...lesson, category: null, updated_at: 1 }],
      spaces: [],
      projects: [{ id: PRJ, name: 'drift-film' }],
    })
    expect(list.lessons[0]?.rule).toBe(lesson.rule)
  })
})

describe('lessons: what a card says', () => {
  it('names severity, use and corrections as 08 §5.4 does', () => {
    expect(severityWord('med')).toBe('MED')
    expect(usage(lesson)).toEqual({ text: '41× · 2×', title: 'Used 41 times · broken 2 times' })
    expect(usage({ times_triggered: 1, times_violated: 0 }).title).toBe('Used 1 time · broken 0 times')
    expect(correctedLine(lesson)).toBe('corrected 3× · last 28 Nov 2026')
    expect(
      correctedLine({ ...lesson, kind: 'keep_doing', times_corrected: 1, last_corrected_at: null }),
    ).toBe('praised 1× · last 1 Nov 2026')
    expect(sourceLine(lesson)).toBe('Claude Code · 3 sources')
    expect(sourceLine({ clients: [], sources: 1 })).toBe('1 source')
  })
  it('shows confidence as a share until the person confirms', () => {
    expect(confidenceWord(lesson)).toBe('40%')
    expect(confidenceWord({ confidence: 1, marks: { ...lesson.marks, confirmed: true } })).toBe('confirmed')
  })
  it('says where a rule applies', () => {
    expect(scopeWord(lesson)).toBe('Everywhere')
    const inProject = { scope: 'project' as const, space: null, project: { id: PRJ, name: 'atlas' } }
    expect(scopeWord(inProject)).toBe('atlas')
    expect(scopeValue(inProject)).toBe(PRJ)
    expect(scopeValue(lesson)).toBe('global')
    expect(scopeEdit(PRJ)).toEqual({ scope: 'project', project_id: PRJ })
    expect(scopeEdit(SPC)).toEqual({ scope: 'space', space_id: SPC })
    expect(scopeEdit('global')).toEqual({ scope: 'global' })
  })
  it('heads the evidence and the history in words', () => {
    expect(roleWord({ role: 'correction', mine: true })).toBe('What you said')
    expect(roleWord({ role: 'mistake', mine: false })).toBe('What the AI did')
    expect(roleWord({ role: 'new_role', mine: true })).toBe('What you said')
    expect(eventWord({ event: 'corrected_again', client: null })).toBe('Corrected again')
    expect(eventWord({ event: 'archived', client: 'app' })).toBe('Archived by you')
    expect(eventWord({ event: 'archived', client: null })).toBe('Archived')
    expect(eventWord({ event: 'something_new', client: null })).toBe('something new')
  })
})

describe('lessons: empty states', () => {
  const counts = { all: 3, active: 2, archived: 1, new: 0, violated_7d: 0 }
  it('uses the sentences of 08 §5.4', () => {
    expect(emptyText(START, null)).toBe('No lessons yet. They appear when you correct an AI.')
    expect(emptyText(START, { ...counts, all: 0 })).toBe(
      'No lessons yet. They appear when you correct an AI.',
    )
    expect(emptyText({ ...START, violated: true }, counts)).toBe('No lesson was broken in the last 7 days.')
    expect(emptyText({ ...START, violated: true, q: 'x' }, counts)).toBe('No lesson matches these filters.')
    expect(emptyText({ ...START, status: 'archived' }, counts)).toBe('Nothing is archived.')
  })
})

describe('lessons: the edit form', () => {
  const d = { ...lesson, never_when: '' }
  const same = { rule: d.rule, title: d.title, never_when: '', severity: d.severity, scope: 'global' }
  it('sends only what changed', () => {
    expect(changes(d, same)).toBeNull()
    expect(changes(d, { ...same, rule: ` ${d.rule} ` })).toBeNull()
    expect(changes(d, { ...same, rule: 'Ask first.', severity: 'low', scope: PRJ })).toEqual({
      rule: 'Ask first.',
      severity: 'low',
      scope: 'project',
      project_id: PRJ,
    })
  })
  it('holds the limits of 05 §8.8', () => {
    expect(draftError(same)).toBeNull()
    expect(draftError({ ...same, rule: '  ' })).toBe('A lesson needs a rule.')
    expect(draftError({ ...same, rule: 'x'.repeat(161) })).toBe('The rule has at most 160 characters.')
    expect(draftError({ ...same, title: '' })).toBe('A lesson needs a title.')
    expect(draftError({ ...same, never_when: 'x'.repeat(241) })).toContain('240')
  })
})
