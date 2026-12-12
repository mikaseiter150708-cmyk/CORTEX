import { act, cleanup, fireEvent, render, screen, within } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { useNav } from '../lib/nav'
import { useMemoryInspector, useRecallLog } from './store'
import { YouPage } from './YouPage'

const json = (body: unknown, status = 200): Response =>
  new Response(JSON.stringify(body), { status, headers: { 'Content-Type': 'application/json' } })
const gave = { lessons: 2, notes: 1, dead_ends: 1, decisions: 0, preferences: 0, passages: 0 }
const row = (i: number, ms: number) => ({
  id: `rcl_${String(i)}`,
  at: new Date(2026, 11, 3, 19, i).getTime(),
  client: i % 2 === 0 ? 'claude-code' : 'cursor',
  channel: 'hook',
  tool: 'hook:UserPromptSubmit',
  query: `fix the render queue ${String(i)}`,
  task: null,
  gave,
  tokens: 1840,
  latency_ms: ms,
  helpful: null,
  withheld: 0,
  mode: 'full',
})
const PAGE = {
  summary: {
    reads: 2,
    avg_ms: 240,
    helpful: 0,
    by_client: [
      { client: 'claude-code', reads: 1 },
      { client: 'cursor', reads: 1 },
    ],
  },
  clients: ['claude-code', 'cursor'],
  rows: [row(2, 171), row(1, 318)],
  more: false,
}
const EMPTY = {
  summary: { reads: 0, avg_ms: null, helpful: 0, by_client: [] },
  clients: [],
  rows: [],
  more: false,
}
const DETAIL = {
  id: 'rcl_2',
  at: 0,
  client: 'claude-code',
  tool: 'recall',
  query: 'q',
  text: '<cortex_memory>\nLESSONS (must follow):\n- [high] Use pnpm. [L:7HH3ZT]\n</cortex_memory>',
  tokens: 10,
  latency_ms: 171,
  helpful: null,
  items: [],
}
const INSPECT = {
  entity: {
    id: 'ent_1',
    name: 'Unifolio',
    type: 'project',
    mentions: 4012,
    summary: null,
    first_seen: null,
    last_seen: null,
  },
  facts: [
    {
      id: 'f1',
      subject: 'Unifolio',
      predicate: 'charges',
      object: 'per seat',
      negated: false,
      valid_from: new Date(2026, 9, 1).getTime(),
      valid_to: null,
      status: 'active',
      confidence: 0.8,
      recorded_at: 0,
      asserted_by: 'user',
    },
    {
      id: 'f2',
      subject: 'Unifolio',
      predicate: 'charges',
      object: 'per project',
      negated: false,
      valid_from: new Date(2025, 2, 1).getTime(),
      valid_to: new Date(2026, 9, 1).getTime(),
      status: 'superseded',
      confidence: 0.8,
      recorded_at: 0,
      asserted_by: 'user',
    },
  ],
  notes: [{ id: 'n1', title: 'Unifolio pricing', at: 0 }],
  lessons: [],
  preferences: [],
  decisions: [],
  dead_ends: [],
  given: { count: 41, days: 30 },
}

let page: unknown = PAGE
let calls: string[] = []
beforeEach(() => {
  calls = []
  page = PAGE
  vi.stubGlobal(
    'fetch',
    vi.fn((url: string) => {
      calls.push(url)
      if (url.startsWith('/api/recall-log/rcl_2')) return Promise.resolve(json(DETAIL))
      if (url.startsWith('/api/recall-log')) return Promise.resolve(json(page))
      if (url.startsWith('/api/memory/entities'))
        return Promise.resolve(
          json({ entities: [{ id: 'ent_1', name: 'Unifolio', type: 'project', mentions: 4012 }] }),
        )
      if (url.startsWith('/api/memory/inspect')) return Promise.resolve(json(INSPECT))
      return Promise.resolve(json({ error: { code: 'NOT_FOUND', message: 'no' } }, 404))
    }),
  )
  useRecallLog.setState({
    range: 'today',
    client: 'all',
    q: '',
    page: null,
    loading: true,
    error: null,
    open: {},
  })
  useMemoryInspector.setState({
    q: '',
    entities: [],
    chosen: null,
    data: null,
    loading: false,
    error: null,
    all: false,
  })
})
afterEach(() => {
  cleanup()
  vi.unstubAllGlobals()
})
const settle = async (): Promise<void> => {
  await act(async () => {
    await new Promise((r) => setTimeout(r, 260))
  })
}

describe('You → Recall Log (08 §5.8)', () => {
  it('lists what the AIs read, with the summary line and over-budget times', async () => {
    useNav.setState({ youTab: 'recall_log' })
    render(<YouPage detailOpen={false} />)
    await settle()
    expect(screen.getByRole('heading', { name: 'Recall Log' })).toBeTruthy()
    expect(
      screen.getByText('Today: 2 reads · Claude Code 1 · Cursor 1 · avg 240 ms · 0 marked helpful'),
    ).toBeTruthy()
    const grid = screen.getByRole('grid', { name: 'Recall log' })
    expect(within(grid).getAllByRole('row')).toHaveLength(3)
    expect(grid.querySelector('[data-tip="Over budget (300 ms)"]')?.textContent).toBe('318')
    expect(within(grid).getAllByText('2 L · 1 N · 1 D')).toHaveLength(2)
    // the range goes to the service as `since`
    expect(calls[0]).toContain('since=')
    // a row opens the exact block that went to the AI
    fireEvent.click(within(grid).getAllByRole('row')[1] as HTMLElement)
    await settle()
    expect(screen.getByLabelText('What the AI was given').textContent).toContain('Use pnpm.')
    expect(screen.getByText('[L:7HH3ZT]')).toBeTruthy()
  })

  it('says so when no AI has read the record yet', async () => {
    page = EMPTY
    useNav.setState({ youTab: 'recall_log' })
    render(<YouPage detailOpen={false} />)
    await settle()
    expect(screen.getByText('No AI has read your record yet. Connect one in Set Up.')).toBeTruthy()
    // the page it sends the person to exists (critic round 2: no pointer to a LATER page)
    expect(screen.getByRole('button', { name: 'Open Set Up' })).toBeTruthy()
  })
})

describe('You → Memory (08 §5.10)', () => {
  it('asks what to inspect, then shows facts with validity and status', async () => {
    useNav.setState({ youTab: 'memory' })
    render(<YouPage detailOpen={false} />)
    await settle()
    expect(screen.getByText('Choose something to see what your AIs know about it.')).toBeTruthy()
    await act(async () => {
      await useMemoryInspector.getState().choose('ent_1')
    })
    expect(screen.getByText('Unifolio – charges – per seat')).toBeTruthy()
    expect(screen.getByText('since Oct 2026')).toBeTruthy()
    // Active hides the superseded fact; All shows it
    expect(screen.queryByText('Unifolio – charges – per project')).toBeNull()
    fireEvent.click(screen.getByRole('tab', { name: 'All' }))
    expect(screen.getByText('Unifolio – charges – per project')).toBeTruthy()
    expect(screen.getByText('SUPERSEDED')).toBeTruthy()
    expect(document.body.textContent).toContain('Given to AIs · 41× in 30 days')
  })
})
