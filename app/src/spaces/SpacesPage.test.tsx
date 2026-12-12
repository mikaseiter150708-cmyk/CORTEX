import { act, cleanup, fireEvent, render, screen, within } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { SpacesPage } from './SpacesPage'
import { useSpaces } from './store'

const space = (id: string, name: string, over: Record<string, unknown> = {}): Record<string, unknown> => ({
  id,
  name,
  slug: name.toLowerCase(),
  color: 'var(--c1)',
  icon: null,
  ai_access: 'all',
  sealed: false,
  sensitive: false,
  description: null,
  sort: 1,
  created_by: 'user',
  created_at: 1,
  records: 0,
  notes: 0,
  ...over,
})

const LIST = {
  spaces: [
    space('spc_b', 'Business', { records: 23076, notes: 6111, description: 'Offers and clients' }),
    space('spc_m', 'Medical', { ai_access: 'local_only', sensitive: true, records: 40, notes: 2 }),
  ],
  unsorted: { records: 3211, notes: 0 },
}

const answer = (body: unknown, status = 200): Promise<Response> =>
  Promise.resolve(
    new Response(JSON.stringify(body), { status, headers: { 'Content-Type': 'application/json' } }),
  )

type Call = { method: string; path: string; body: unknown }
let calls: Call[] = []
let route: (c: Call) => Promise<Response> = () => answer(LIST)

beforeEach(() => {
  calls = []
  route = () => answer(LIST)
  vi.stubGlobal(
    'fetch',
    vi.fn((url: string, init?: RequestInit) => {
      const c: Call = {
        method: init?.method ?? 'GET',
        path: url,
        body: typeof init?.body === 'string' ? (JSON.parse(init.body) as unknown) : null,
      }
      calls.push(c)
      return route(c)
    }),
  )
  window.location.hash = ''
  // jsdom has no layout: the dropdown scrolls its marked option into view
  Element.prototype.scrollIntoView = () => undefined
  useSpaces.setState({ data: null, loading: true, error: null, rowError: {}, asking: null })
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
const writes = (): Call[] => calls.filter((c) => c.method !== 'GET')

describe('Navigator → Spaces', () => {
  it('shows every space with its counts, and what is in no space as the last row', async () => {
    render(<SpacesPage />)
    expect(screen.getByText('Loading…')).toBeTruthy()
    await settle()
    expect(screen.getByRole('heading', { level: 1 }).textContent).toBe('Spaces')
    const rows = within(screen.getByRole('table', { name: 'Spaces' })).getAllByRole('row')
    expect(rows).toHaveLength(4)
    expect(within(rows[1] as HTMLElement).getByLabelText<HTMLInputElement>('Name of Business').value).toBe(
      'Business',
    )
    expect(rows[1]?.textContent).toContain('6111')
    expect(rows[1]?.textContent).toContain('23076')
    expect(
      within(rows[2] as HTMLElement).getByRole('combobox', { name: 'AI access of Medical: Local only' })
        .textContent,
    ).toBe('Local only')
    expect(rows[3]?.textContent).toBe('Not in a space03211')
    expect(screen.getByText(/AI access decides what may be sent to an AI for this space\./)).toBeTruthy()
    // of the Navigator's tabs Spaces, Collections and Canvases are built; Folders arrive later
    const tabs = within(screen.getByRole('tablist', { name: 'Navigator' })).getAllByRole('tab')
    expect(tabs.filter((t) => !(t as HTMLButtonElement).disabled).map((t) => t.textContent)).toEqual([
      'Spaces',
      'Collections',
      'Canvases',
    ])
  })

  it('says so when there is no space yet, and makes one', async () => {
    route = (c) =>
      c.method === 'POST'
        ? answer({ space: space('spc_n', 'Writing') })
        : answer({ spaces: [], unsorted: LIST.unsorted })
    render(<SpacesPage />)
    await settle()
    expect(
      screen.getByText('No spaces yet. Spaces appear as your record grows, or make one now.'),
    ).toBeTruthy()
    fireEvent.click(screen.getAllByRole('button', { name: 'New space' })[1] as HTMLElement)
    const field = screen.getByLabelText('Name of the new space')
    fireEvent.change(field, { target: { value: 'Writing' } })
    fireEvent.keyDown(field, { key: 'Enter' })
    await settle()
    expect(writes()).toEqual([{ method: 'POST', path: '/api/spaces', body: { name: 'Writing' } }])
    expect(screen.queryByLabelText('Name of the new space')).toBeNull()
  })

  it('shows the reason and Retry when the list cannot be read', async () => {
    route = () => Promise.reject(new TypeError('no service'))
    render(<SpacesPage />)
    await settle()
    expect(screen.getByRole('alert').textContent).toBe(
      'Could not load. The CORTEX service is not running.Retry',
    )
    route = () => answer(LIST)
    fireEvent.click(screen.getByRole('button', { name: 'Retry' }))
    await settle()
    expect(screen.queryByRole('alert')).toBeNull()
    expect(screen.getByLabelText('Name of Medical')).toBeTruthy()
  })

  it('asks before Medical is opened to every AI, and sends the yes', async () => {
    route = (c) => {
      if (c.method !== 'PATCH') return answer(LIST)
      const b = c.body as { confirm?: boolean }
      return b.confirm === true
        ? answer({ space: space('spc_m', 'Medical') })
        : answer({ error: { code: 'NEEDS_CONFIRMATION', message: 'needs_confirmation: …' } }, 409)
    }
    render(<SpacesPage />)
    await settle()
    fireEvent.click(screen.getByRole('combobox', { name: 'AI access of Medical: Local only' }))
    fireEvent.click(screen.getByRole('option', { name: 'All' }))
    await settle()
    const dialog = screen.getByRole('dialog', { name: 'Let any AI read Medical?' })
    expect(dialog.textContent).toContain(
      'Health details of other people are still held back. Your own entries in Medical could be sent to any AI you set up.',
    )
    // Cancel is the default: nothing more is sent
    expect(document.activeElement?.textContent).toBe('Cancel')
    fireEvent.click(within(dialog).getByRole('button', { name: 'Allow' }))
    await settle()
    expect(writes().map((c) => c.body)).toEqual([{ ai_access: 'all' }, { ai_access: 'all', confirm: true }])
    expect(screen.queryByRole('dialog')).toBeNull()
  })

  it('renames in place, shows why a name is refused, and deletes after the question', async () => {
    route = (c) => {
      if (c.method === 'PATCH')
        return answer(
          { error: { code: 'CONFLICT', message: 'name_taken: there is already a space called Medical' } },
          409,
        )
      if (c.method === 'DELETE') return answer({ deleted: true, records: 23076, notes: 6111 })
      return answer(LIST)
    }
    render(<SpacesPage />)
    await settle()
    const name = screen.getByLabelText('Name of Business')
    fireEvent.focus(name)
    fireEvent.change(name, { target: { value: 'medical' } })
    fireEvent.blur(name)
    await settle()
    expect(writes()[0]).toEqual({ method: 'PATCH', path: '/api/spaces/spc_b', body: { name: 'medical' } })
    expect(screen.getByRole('alert').textContent).toBe('There is already a space with this name.')

    fireEvent.click(screen.getByRole('button', { name: 'More for Business' }))
    fireEvent.click(screen.getByRole('menuitem', { name: 'Delete space…' }))
    const dialog = screen.getByRole('dialog', { name: 'Delete space' })
    expect(dialog.textContent).toContain(
      'Delete Business? Its 29,187 entries become unsorted. Nothing is forgotten.',
    )
    fireEvent.click(within(dialog).getByRole('button', { name: 'Delete space' }))
    await settle()
    expect(writes()[1]?.method).toBe('DELETE')
    expect(writes()[1]?.path).toBe('/api/spaces/spc_b')
  })

  it('moves a row with ⌥↓', async () => {
    route = (c) =>
      c.method === 'POST' ? answer({ ...LIST, spaces: [...LIST.spaces].reverse() }) : answer(LIST)
    render(<SpacesPage />)
    await settle()
    fireEvent.keyDown(screen.getByLabelText('Move Business. Press Option and an arrow key.'), {
      key: 'ArrowDown',
      altKey: true,
    })
    await settle()
    expect(writes()).toEqual([
      { method: 'POST', path: '/api/spaces/order', body: { ids: ['spc_m', 'spc_b'] } },
    ])
    const rows = within(screen.getByRole('table', { name: 'Spaces' })).getAllByRole('row')
    expect(within(rows[1] as HTMLElement).getByLabelText('Name of Medical')).toBeTruthy()
  })
})
