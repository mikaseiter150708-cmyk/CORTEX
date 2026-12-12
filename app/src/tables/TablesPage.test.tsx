import { act, cleanup, fireEvent, render, screen, within } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { useStartFlow } from '../boot/flow'
import { TablesPage } from './TablesPage'
import { useTables } from './store'

// the canvas store asks for "reduce motion" when it loads; jsdom has no matchMedia, no ResizeObserver
vi.hoisted(() => {
  window.matchMedia = ((q: string) => ({
    matches: false,
    media: q,
    addEventListener: () => undefined,
    removeEventListener: () => undefined,
  })) as unknown as typeof window.matchMedia
  window.ResizeObserver = class {
    observe(): void {
      // jsdom has no layout
    }
    disconnect(): void {
      // nothing to stop
    }
  } as unknown as typeof ResizeObserver
})

const TABLE = {
  across: {
    dim: 'month',
    label: 'Month',
    values: [
      { key: '2026-03', label: 'Mar 2026', count: 5 },
      { key: '2026-04', label: 'Apr 2026', count: 7 },
    ],
    hidden: [],
  },
  down: {
    dim: 'project',
    label: 'Project',
    values: [
      { key: 'prj_a', label: 'Atlas', count: 9 },
      { key: '', label: 'No project', count: 3 },
    ],
    hidden: [],
  },
  cells: [
    [4, 5],
    [1, 2],
  ],
  total: 12,
  entries: 12,
  max: 5,
  question: 'How many entries by project and month?',
  answer: '12 in all over 2 months and 2 projects. The largest cell is Atlas in Apr 2026, with 5.',
}
const SAVED = {
  id: 'tbl_1',
  name: 'Projects by month',
  view_config: { kind: 'table', table: { across: { dim: 'week' }, down: { dim: 'speaker' } }, form: 'waves' },
  created_at: 1,
  updated_at: 1_796_288_400_000,
}

type Call = { method: string; path: string; body: unknown }
let calls: Call[] = []
let saved: unknown[] = []
const answer = (body: unknown, status = 200): Promise<Response> =>
  Promise.resolve(
    new Response(JSON.stringify(body), { status, headers: { 'Content-Type': 'application/json' } }),
  )

beforeEach(() => {
  calls = []
  saved = [SAVED]
  vi.stubGlobal(
    'fetch',
    vi.fn((url: string, init?: RequestInit) => {
      const c: Call = {
        method: init?.method ?? 'GET',
        path: url,
        body: typeof init?.body === 'string' ? (JSON.parse(init.body) as unknown) : null,
      }
      calls.push(c)
      if (url === '/api/tables/count') return answer(TABLE)
      if (url === '/api/tables/saved' && c.method === 'GET') return answer({ tables: saved })
      if (url.startsWith('/api/tables/saved')) return answer({ table: SAVED })
      if (url === '/api/tables/export')
        return answer({
          file: 'cortex-project-by-month-20261204-101500.csv',
          path: '/r/exports/x.csv',
          bytes: 9,
        })
      if (url.startsWith('/api/tables/values'))
        return answer({ dim: 'space', values: [{ key: '', label: 'Not in a space', count: 12 }] })
      return answer({ error: { code: 'NOT_FOUND', message: 'no' } }, 404)
    }),
  )
  window.location.hash = ''
  useStartFlow.setState({ stage: 'app' })
  useTables.setState(useTables.getInitialState(), true)
})
afterEach(() => {
  cleanup()
  vi.unstubAllGlobals()
})

const settle = async (): Promise<void> => {
  await act(async () => {
    await new Promise((r) => setTimeout(r, 0))
  })
}
const posted = (path: string, method = 'POST'): Call[] =>
  calls.filter((c) => c.path === path && c.method === method)

describe('Numbers → table builder', () => {
  it('shows the answer the service counted and the panel of 08 §5.15', async () => {
    render(<TablesPage />)
    await settle()
    expect(screen.getAllByText(TABLE.answer).length).toBeGreaterThan(0)
    for (const t of [
      'Start from',
      'Axes',
      'Show or hide',
      'What shows',
      'Form',
      'Merge and fold',
      'Saved tables',
    ])
      expect(screen.getByRole('button', { name: new RegExp(`^${t}$`, 'i') })).toBeTruthy()
    // the text alternative: the numbers as a table
    expect(screen.getByRole('table').textContent).toContain('Atlas')
    expect(posted('/api/tables/count')[0]?.body).toEqual({
      across: { dim: 'month' },
      down: { dim: 'project' },
    })
  })

  it('sets both axes from a template, swaps, hides a value and filters', async () => {
    render(<TablesPage />)
    await settle()
    fireEvent.click(screen.getByText('Speaker × Time'))
    await settle()
    expect(posted('/api/tables/count').at(-1)?.body).toEqual({
      across: { dim: 'month' },
      down: { dim: 'speaker' },
    })
    expect(useTables.getState().form).toBe('columns')
    fireEvent.click(screen.getByText('Swap across and down'))
    await settle()
    expect(posted('/api/tables/count').at(-1)?.body).toEqual({
      across: { dim: 'speaker' },
      down: { dim: 'month' },
    })
    // SHOW OR HIDE: unticking a row hides it
    fireEvent.click(screen.getByRole('checkbox', { name: /No project/ }))
    await settle()
    expect(useTables.getState().config.down?.hide).toEqual([''])
    // the third property
    fireEvent.change(screen.getByLabelText('Filter'), { target: { value: 'space' } })
    await settle()
    expect(calls.some((c) => c.path === '/api/tables/values?dim=space&limit=200')).toBe(true)
    fireEvent.click(screen.getByRole('checkbox', { name: /Not in a space/ }))
    await settle()
    expect(useTables.getState().config.filter).toEqual({ dim: 'space', keys: [''] })
  })

  it('merges two values chosen in MERGE AND FOLD', async () => {
    render(<TablesPage />)
    await settle()
    fireEvent.click(screen.getByRole('button', { name: /^Merge and fold$/i }))
    const fold = screen.getByText(/to merge them into one/).parentElement as HTMLElement
    fireEvent.click(within(fold).getByRole('checkbox', { name: /Atlas/ }))
    fireEvent.click(within(fold).getByRole('checkbox', { name: /No project/ }))
    fireEvent.click(screen.getByText('Merge 2'))
    await settle()
    expect(posted('/api/tables/count').at(-1)?.body).toMatchObject({
      down: { dim: 'project', merge: [{ keys: ['prj_a', ''] }] },
    })
  })

  it('saves, opens, renames, duplicates and deletes saved tables', async () => {
    render(<TablesPage />)
    await settle()
    fireEvent.change(screen.getByLabelText('Name for this table'), { target: { value: 'My table' } })
    fireEvent.click(screen.getByText('Save'))
    await settle()
    expect(posted('/api/tables/saved')[0]?.body).toEqual({
      name: 'My table',
      view_config: {
        kind: 'table',
        table: { across: { dim: 'month' }, down: { dim: 'project' } },
        form: 'columns',
        scale: 'linear',
        smoothing: 0.5,
      },
    })
    // open: the saved configuration is counted again
    fireEvent.click(screen.getByText('Projects by month'))
    await settle()
    expect(useTables.getState().form).toBe('waves')
    expect(posted('/api/tables/count').at(-1)?.body).toEqual({
      across: { dim: 'week' },
      down: { dim: 'speaker' },
    })
    // ⋯ menu
    const menu = (): void => {
      fireEvent.click(screen.getByLabelText('More for Projects by month'))
    }
    menu()
    fireEvent.click(screen.getByRole('menuitem', { name: 'Duplicate' }))
    await settle()
    expect(posted('/api/tables/saved/tbl_1/duplicate')).toHaveLength(1)
    menu()
    fireEvent.click(screen.getByRole('menuitem', { name: 'Rename' }))
    const field = screen.getByLabelText('New name for Projects by month')
    fireEvent.change(field, { target: { value: 'Weeks' } })
    fireEvent.blur(field)
    await settle()
    expect(posted('/api/tables/saved/tbl_1', 'PATCH')[0]?.body).toEqual({ name: 'Weeks' })
    menu()
    fireEvent.click(screen.getByRole('menuitem', { name: 'Delete' }))
    await settle()
    expect(posted('/api/tables/saved/tbl_1', 'DELETE')).toHaveLength(1)
  })

  it('exports the counts through the service and offers the file', async () => {
    render(<TablesPage />)
    await settle()
    fireEvent.click(screen.getByText('Export counts'))
    await settle()
    expect(posted('/api/tables/export')[0]?.body).toEqual({
      name: 'project by month',
      table: { across: { dim: 'month' }, down: { dim: 'project' } },
    })
    const toast = screen.getByRole('status')
    expect(toast.textContent).toContain('Saved cortex-project-by-month-20261204-101500.csv')
    expect(within(toast).getByText('Show file').getAttribute('href')).toBe(
      '/api/tables/exports/cortex-project-by-month-20261204-101500.csv',
    )
    // the picture formats of 08 §5.1
    fireEvent.click(screen.getByText('Export picture'))
    for (const k of ['PNG 2×', 'SVG', 'Transparent PNG'])
      expect(screen.getByRole('menuitem', { name: k })).toBeTruthy()
  })

  it('asks for nothing before the sign-in', async () => {
    useStartFlow.setState({ stage: 'signin' })
    render(<TablesPage />)
    await settle()
    expect(calls.filter((c) => c.path.startsWith('/api/tables'))).toHaveLength(0)
  })
})
