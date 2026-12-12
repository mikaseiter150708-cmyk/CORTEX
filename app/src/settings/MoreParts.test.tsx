import { act, cleanup, fireEvent, render, screen, within } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { LeavePart } from './LeavePart'
import { GeneralPart, LaterPart, ShortcutsPart } from './MoreParts'

const answer = (body: unknown, status = 200): Promise<Response> =>
  Promise.resolve(
    new Response(JSON.stringify(body), { status, headers: { 'Content-Type': 'application/json' } }),
  )

const ways = [
  {
    id: 'ai_provider',
    name: 'AI provider (sorting, chat, embeddings)',
    state: 'off',
    sends: 'the text of entries to sort',
    target: 'nobody: No AI',
    last_used: null,
    where: 'Settings → Models',
    keys: ['memory.mode'],
  },
  {
    id: 'agents',
    name: 'AI agents (MCP and hooks)',
    state: 'on',
    sends: 'what an agent reads goes on to its provider',
    target: '1 allowed: Claude Code · 23 entries read by your AIs in the last 24 hours',
    last_used: Date.UTC(2026, 11, 12, 9),
    where: 'Settings → AI agents',
    keys: [],
  },
  {
    id: 'research_web',
    name: 'Research web search',
    state: 'off',
    sends: 'only the words of your question',
    target: 'no search service chosen yet',
    last_used: null,
    where: 'Settings → What can leave this Mac',
    keys: ['research.web', 'research.web.provider'],
  },
  {
    id: 'model_download',
    name: 'Model download',
    state: 'click',
    sends: 'a request for the model file',
    target: 'huggingface.co',
    last_used: null,
    where: 'Settings → Models',
    keys: [],
  },
  {
    id: 'sync',
    name: 'Sync folder',
    state: 'later',
    sends: '—',
    target: '—',
    last_used: null,
    where: 'not in this version',
    keys: [],
  },
]

const fetched = vi.fn((url: string, init?: RequestInit): Promise<Response> => {
  if (init?.method === 'PUT') return answer({ key: url.slice(14), value: true })
  if (url.startsWith('/api/outbound')) return answer({ ways, on: 1 })
  if (url.startsWith('/api/settings/')) return answer({ key: url.slice(14), value: true })
  if (url.startsWith('/api/status')) return answer({})
  return answer({}, 404)
})

const settle = async (): Promise<void> => {
  await act(async () => {
    await Promise.resolve()
    await new Promise((r) => setTimeout(r, 0))
  })
}

beforeEach(() => {
  fetched.mockClear()
  vi.stubGlobal('fetch', fetched)
})
afterEach(() => {
  cleanup()
  vi.unstubAllGlobals()
})

describe('What can leave this Mac shows the service’s rows (D-100)', () => {
  it('has one table row per way of GET /api/outbound, with the same state', async () => {
    render(<LeavePart />)
    await settle()
    const table = screen.getByRole('table', { name: 'Ways out of this Mac' })
    const rows = within(table).getAllByRole('row').slice(1)
    expect(rows.map((r) => r.getAttribute('data-way'))).toEqual(ways.map((w) => w.id))
    expect(rows.map((r) => r.getAttribute('data-state'))).toEqual(ways.map((w) => w.state))
    // the agents' row says on and names the same number Today shows
    expect(rows[1]?.textContent).toContain('ON')
    expect(rows[1]?.textContent).toContain('23 entries read by your AIs')
    expect(rows[3]?.textContent).toContain('EACH TIME YOU CLICK')
    expect(rows[4]?.textContent).toContain('NOT IN THIS VERSION')
    expect(screen.getByText('1 switched on')).toBeTruthy()
  })

  it('switches a way of this page through /api/settings', async () => {
    render(<LeavePart />)
    await settle()
    const sw = screen.getByRole('switch', { name: /Research web search/ })
    // the row names the way once: the switch beside it has no second visible label (agent S)
    expect(sw.textContent).toBe('')
    fireEvent.click(sw)
    await settle()
    const put = fetched.mock.calls.find(([u, i]) => u === '/api/settings/research.web' && i?.method === 'PUT')
    expect(put).toBeTruthy()
    expect(JSON.parse(put?.[1]?.body as string)).toEqual({ value: true })
  })
})

describe('Settings → General, Shortcuts, parts not in this version', () => {
  it('saves the menu-bar switch through /api/settings', async () => {
    fetched.mockImplementation((url: string) =>
      url.startsWith('/api/settings/')
        ? answer({ key: url.slice(14), value: url.endsWith('menubar_icon') })
        : answer({}),
    )
    render(<GeneralPart />)
    await settle()
    const sw = screen.getByRole('switch', { name: /Show the menu-bar item/ })
    expect(sw.getAttribute('aria-checked')).toBe('true')
    fireEvent.click(sw)
    await settle()
    const put = fetched.mock.calls.find(
      ([u, i]) => u === '/api/settings/app.menubar_icon' && i?.method === 'PUT',
    )
    expect(JSON.parse(put?.[1]?.body as string)).toEqual({ value: false })
  })

  it('lists the shortcuts and says what is not in this version', () => {
    render(<ShortcutsPart />)
    expect(screen.getByText('Quick Capture')).toBeTruthy()
    cleanup()
    render(<LaterPart part="Sync" />)
    expect(screen.getByText(/Sync between your Macs is not in this version/)).toBeTruthy()
  })
})
