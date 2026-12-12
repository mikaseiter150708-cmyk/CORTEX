import { act, cleanup, fireEvent, render, screen } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { useNav } from '../lib/nav'
import { SourcesBody } from './SourcesPage'
import { addDropped } from './store'

// a store this page reads asks for "reduce motion" when it loads; jsdom has no matchMedia
vi.hoisted(() => {
  window.matchMedia = ((q: string) => ({
    matches: false,
    media: q,
    addEventListener: () => undefined,
    removeEventListener: () => undefined,
  })) as unknown as typeof window.matchMedia
})

const answer = (body: unknown, status = 200): Promise<Response> =>
  Promise.resolve(
    new Response(JSON.stringify(body), { status, headers: { 'Content-Type': 'application/json' } }),
  )

const missing = {
  id: 'src_obsidian',
  kind: 'obsidian',
  label: 'Obsidian vault',
  group: 'notes',
  path: '/invented/old/vault',
  status: 'missing',
  actions: ['locate', 'remove'],
  live_capable: true,
  watch: false,
  whose_words: 'mine',
  asks_whose: false,
  estimate: null,
  records: 120,
  later_until: null,
  error_code: null,
  error: null,
  job: null,
  last_import_at: null,
}

const fetched = vi.fn((url: string, init?: RequestInit): Promise<Response> => {
  if (url === '/api/sources' && init?.method === 'POST')
    return answer({ ...missing, id: 'src_new', status: 'found' })
  if (url.startsWith('/api/sources/src_obsidian/locate'))
    return answer({ source: { ...missing, status: 'watching' } })
  if (url.startsWith('/api/sources')) {
    return answer({
      sources: [missing],
      record_live: { on: false, recording: false, paused_by: null },
      places: { known: true, invented: true },
    })
  }
  if (url.startsWith('/api/exports/services')) return answer({ services: [] })
  if (url.startsWith('/api/exports')) return answer({ requests: [] })
  return answer({})
})

beforeEach(() => {
  fetched.mockClear()
  vi.stubGlobal('fetch', fetched)
})
afterEach(() => {
  cleanup()
  vi.unstubAllGlobals()
})

describe('Bring-in hub, phase 7 (08 §5.33, 04 §13.2)', () => {
  it('a file dropped on the window opens the hub and is added as a source', async () => {
    useNav.setState({ page: 'brain' })
    await addDropped(['/invented/Downloads/chatgpt-export.zip'])
    expect(useNav.getState().page).toBe('files')
    expect(useNav.getState().filesTab).toBe('sources')
    const post = fetched.mock.calls.find(([u, i]) => u === '/api/sources' && i?.method === 'POST')
    expect(JSON.parse(post?.[1]?.body as string)).toEqual({ path: '/invented/Downloads/chatgpt-export.zip' })
  })

  it('a source whose place is gone offers Locate… and sends the new place', async () => {
    render(<SourcesBody />)
    await act(async () => {
      await new Promise((r) => setTimeout(r, 0))
    })
    fireEvent.click(await screen.findByRole('button', { name: 'Locate…' }))
    fireEvent.change(screen.getByLabelText('New place of Obsidian vault'), {
      target: { value: '/invented/new/vault' },
    })
    fireEvent.click(screen.getByRole('button', { name: 'Use this place' }))
    await act(async () => {
      await new Promise((r) => setTimeout(r, 0))
    })
    const call = fetched.mock.calls.find(([u]) => u.startsWith('/api/sources/src_obsidian/locate'))
    expect(JSON.parse(call?.[1]?.body as string)).toEqual({ path: '/invented/new/vault' })
  })
})
