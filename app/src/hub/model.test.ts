import { describe, expect, it } from 'vitest'
import {
  actionLabel,
  amount,
  buttons,
  GROUPS,
  kindLabel,
  rowsOf,
  shortPath,
  statusWord,
  waiting,
  type Source,
} from './model'

const src = (over: Partial<Source>): Source => ({
  id: 'src_1',
  kind: 'claude_code',
  label: 'Claude Code',
  group: 'ai_agents',
  path: '/Users/lena/.claude/projects',
  status: 'discovered',
  actions: ['bring-in', 'keep-out', 'later'],
  live_capable: true,
  watch: false,
  whose_words: 'mine',
  asks_whose: false,
  estimate: { label: '1,140 sessions · ~48k entries · 6 min' },
  records: 0,
  later_until: null,
  error_code: null,
  error: null,
  job: null,
  last_import_at: null,
  ...over,
})

describe('hub rows', () => {
  it('gives the reading and task tools their own headings (critic 8A X2)', () => {
    const titles = new Map(GROUPS)
    expect(titles.get('reading')).toBe('Reading & highlights')
    expect(titles.get('tasks')).toBe('Tasks')
    const rows = [
      src({ id: 'a', kind: 'kindle', label: 'Kindle', group: 'reading' }),
      src({ id: 'b', kind: 'notion', label: 'Notion', group: 'notes' }),
    ]
    expect(rowsOf(rows, 'files')).toEqual([])
    expect(rowsOf(rows, 'reading').map((r) => r.kind)).toEqual(['kindle'])
  })

  it('names actions by the state they are in', () => {
    expect(actionLabel('bring-in', 'discovered')).toBe('Bring it in')
    expect(actionLabel('bring-in', 'kept_out')).toBe('Bring it in after all')
    expect(actionLabel('import-again', 'error')).toBe('Try again')
    expect(actionLabel('import-again', 'up_to_date')).toBe('Import again')
    expect(actionLabel('remove', 'request_expired')).toBe('Dismiss')
  })

  it('shows the estimate before an import and the count after it', () => {
    expect(amount(src({}))).toBe('1,140 sessions · ~48k entries · 6 min')
    expect(amount(src({ records: 4883, status: 'up_to_date' }))).toBe('4,883 entries')
    expect(amount(src({ records: 1 }))).toBe('1 entry')
    expect(amount(src({ estimate: null }))).toBe('')
  })

  it('says the state as one word', () => {
    expect(statusWord(src({ status: 'watching' }))).toEqual({ word: 'LIVE', tone: 'live' })
    expect(statusWord(src({ status: 'up_to_date' })).word).toBe('IDLE')
    expect(
      statusWord(
        src({
          status: 'importing',
          job: { id: 'j', type: 'import_path', status: 'running', progress: 0.42 },
        }),
      ).word,
    ).toBe('IMPORTING 42%')
    expect(statusWord(src({ status: 'error' })).tone).toBe('danger')
    expect(statusWord(src({ status: 'something_new' })).word).toBe('SOMETHING NEW')
  })

  it('keeps the home folder out of paths and cuts long ones in the middle', () => {
    expect(shortPath('/Users/lena/.claude/projects')).toBe('~/.claude/projects')
    expect(shortPath(null)).toBe('')
    const long = shortPath(
      '/Users/lena/Library/Application Support/Cursor/User/workspaceStorage/abc/state.vscdb',
      40,
    )
    expect(long.length).toBe(40)
    expect(long.startsWith('~/Library')).toBe(true)
    expect(long.endsWith('state.vscdb')).toBe(true)
  })

  it('puts what waits for the person first and hides removed rows', () => {
    const rows = rowsOf(
      [
        src({ id: 'a', label: 'Zed', status: 'up_to_date' }),
        src({ id: 'b', label: 'Codex CLI', status: 'discovered' }),
        src({ id: 'c', label: 'Old', status: 'removed' }),
        src({ id: 'd', label: 'Vault', group: 'notes', status: 'awaiting_authorship' }),
        src({ id: 'e', label: 'Cursor', status: 'importing' }),
      ],
      'ai_agents',
    )
    expect(rows.map((r) => r.id)).toEqual(['b', 'e', 'a'])
    expect(waiting([src({}), src({ status: 'awaiting_authorship' }), src({ status: 'watching' })])).toBe(
      '2 sources wait for your word',
    )
    expect(waiting([src({ status: 'watching' })])).toBe('')
  })

  it('leaves the whose question to its own control', () => {
    expect(buttons(src({ status: 'awaiting_authorship', actions: ['whose'] }))).toEqual([])
    expect(buttons(src({}))).toEqual(['bring-in', 'keep-out', 'later'])
    expect(kindLabel('csv')).toBe('CSV table')
    expect(kindLabel('codex_cli')).toBe('codex cli')
  })
})
