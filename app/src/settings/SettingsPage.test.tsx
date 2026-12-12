import { act, cleanup, render, screen, within } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { useViz, VIEW_DEFAULTS } from '../canvas/vizStore'
import { usePressure } from '../lib/pressure'
import { OVER, WITHIN } from './fixtures'
import { SettingsPage } from './SettingsPage'
import { useMemory } from './store'

// the canvas store (Appearance) asks for "reduce motion" when it loads; jsdom has no matchMedia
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

let fetched = vi.fn(() => answer(WITHIN))

/** Let the answer of the service arrive and the page draw it. */
const settle = async (ms = 0): Promise<void> => {
  await act(async () => {
    await vi.advanceTimersByTimeAsync(ms)
  })
}

beforeEach(() => {
  // the Memory tests read Settings → Advanced
  window.location.hash = 'page=settings&part=advanced'
  vi.useFakeTimers()
  fetched = vi.fn(() => answer(WITHIN))
  vi.stubGlobal('fetch', fetched)
  useMemory.setState({ data: null, loading: true, error: null })
  usePressure.setState({ level: 'normal', jobsHeld: false })
})
afterEach(() => {
  cleanup()
  vi.useRealTimers()
  vi.unstubAllGlobals()
})

describe('Settings → Advanced, Memory', () => {
  it('is Settings with every part of 08 §5.31; the three not in this version open and say so', async () => {
    window.location.hash = ''
    render(<SettingsPage />)
    await settle()
    const nav = screen.getByRole('navigation', { name: 'Settings' })
    const all = within(nav).getAllByRole('button')
    expect(all.every((b) => !(b as HTMLButtonElement).disabled)).toBe(true)
    expect(all.map((b) => b.textContent)).toEqual([
      'General',
      'Profile',
      'Security',
      'Appearance',
      'What can leave this Mac',
      'Ledger & Timestamps',
      'Sources',
      'AI providers & keyslater',
      'Models',
      'Budgets & costs',
      'AI agents',
      'Memory',
      'Memory proxy',
      'Permissions',
      'Vault folder',
      'Encryption',
      'Backup & export',
      'Shortcuts',
      'Privacylater',
      'Synclater',
      'Plugins',
      'Advanced',
      'About',
    ])
    // General opens first
    expect(screen.getByRole('heading', { level: 1 }).textContent).toBe('General')
    act(() => {
      within(nav)
        .getByRole('button', { name: /Privacy/ })
        .click()
    })
    expect(screen.getByText(/Screen Memory is not in this version/)).toBeTruthy()
  })

  it('shows the total, every process, the budgets with the current state, and other models apart', async () => {
    render(<SettingsPage />)
    await settle()
    expect(fetched).toHaveBeenCalledWith('/api/memory', expect.anything())
    expect(screen.getByLabelText('CORTEX in total: 214 MB')).toBeTruthy()
    expect(screen.getByText('Within budget · 13.9 MB left')).toBeTruthy()

    const procs = screen.getByRole('table', { name: 'Memory of each process' })
    const rows = within(procs)
      .getAllByRole('row')
      .map((r) =>
        within(r)
          .queryAllByRole('cell')
          .map((c) => c.textContent),
      )
      .filter((r) => r.length > 0)
    expect(rows).toEqual([
      ['Service', '4100', '38.4 MB'],
      ['App', '4107', '41.2 MB'],
      ['Web content', '4114', '74.6 MB'],
      ['Graphics', '4121', '49.1 MB'],
      ['Network', '4128', '6.3 MB'],
      ['MCP bridge 1', '4300', '2.1 MB'],
      ['MCP bridge 2', '4311', '2.4 MB'],
      ['CORTEX in total', '', '214 MB'],
    ])

    const budgets = screen.getByRole('table', { name: 'Memory budgets' })
    const now = within(budgets)
      .getAllByRole('row')
      .filter((r) => r.getAttribute('aria-current') === 'true')
    expect(now.map((r) => r.textContent)).toEqual(['Window open, at rest≤ 220 MBNow · 214 MB'])
    expect(within(budgets).getByText('≤ 45 MB')).toBeTruthy()
    expect(within(budgets).getByText('≤ 300 MB peak')).toBeTruthy()
    expect(within(budgets).getByText('≤ 130 MB')).toBeTruthy()

    // other programs' models: listed, in their own table, not in the total
    const ext = screen.getByRole('table', { name: 'Models of other programs' })
    expect(within(ext).getByText('4,312 MB')).toBeTruthy()
    expect(within(procs).queryByText('ollama')).toBeNull()
  })

  it('says over budget plainly, in the total and on the budget row', async () => {
    fetched.mockImplementation(() => answer(OVER))
    render(<SettingsPage />)
    await settle()
    const said = screen.getByText('Over budget by 353 MB · largest: Web content, 237 MB')
    expect(said.getAttribute('data-over')).toBe('true')
    const budgets = screen.getByRole('table', { name: 'Memory budgets' })
    expect(within(budgets).getByText('Over budget · 573 MB')).toBeTruthy()
    expect(screen.getByText('No model of another program is running.')).toBeTruthy()
  })

  it('says so when other programs’ models are switched off', async () => {
    fetched.mockImplementation(() =>
      answer({ ...(WITHIN as object), external_models_shown: false, external_models: [] }),
    )
    render(<SettingsPage />)
    await settle()
    expect(screen.getByText(/ram\.show_external_models is off/)).toBeTruthy()
    expect(screen.queryByRole('table', { name: 'Models of other programs' })).toBeNull()
  })

  it('reads again every 2 s while the page is open and stops when it is closed', async () => {
    const page = render(<SettingsPage />)
    await settle()
    expect(fetched).toHaveBeenCalledTimes(1)
    await settle(2000)
    expect(fetched).toHaveBeenCalledTimes(2)
    fetched.mockImplementation(() => answer(OVER))
    await settle(2000)
    expect(fetched).toHaveBeenCalledTimes(3)
    expect(screen.getByLabelText('CORTEX in total: 573 MB')).toBeTruthy()
    page.unmount()
    await settle(10_000)
    expect(fetched).toHaveBeenCalledTimes(3)
    expect(useMemory.getState().data).toBeNull()
  })

  it('does not read while the window is hidden, and reads at once when it is back', async () => {
    render(<SettingsPage />)
    await settle()
    const hidden = vi.spyOn(document, 'hidden', 'get').mockReturnValue(true)
    await settle(6000)
    expect(fetched).toHaveBeenCalledTimes(1)
    hidden.mockReturnValue(false)
    document.dispatchEvent(new Event('visibilitychange'))
    await settle()
    expect(fetched).toHaveBeenCalledTimes(2)
    hidden.mockRestore()
  })

  it('shows the error state with Retry when the service has no such route, and asks no more', async () => {
    fetched.mockImplementation(() => answer(null, 404))
    render(<SettingsPage />)
    await settle()
    const alert = screen.getByRole('alert')
    expect(alert.textContent).toContain(
      'Memory could not be read. This service does not report its memory yet.',
    )
    expect(alert.textContent).toContain('GET /api/memory · INTERNAL')
    expect(screen.queryByRole('table')).toBeNull()
    await settle(6000)
    expect(fetched).toHaveBeenCalledTimes(1)

    fetched.mockImplementation(() => answer(WITHIN))
    await act(async () => {
      screen.getByRole('button', { name: 'Retry' }).click()
      await vi.advanceTimersByTimeAsync(0)
    })
    expect(screen.queryByRole('alert')).toBeNull()
    expect(screen.getByLabelText('CORTEX in total: 214 MB')).toBeTruthy()
    // and the page follows the service again
    await settle(2000)
    expect(fetched).toHaveBeenCalledTimes(3)
  })

  it('says that the service is not running', async () => {
    fetched.mockImplementation(() => Promise.reject(new TypeError('Failed to fetch')))
    render(<SettingsPage />)
    await settle()
    expect(screen.getByRole('alert').textContent).toContain(
      'Memory could not be read. The CORTEX service is not running.',
    )
  })

  it('takes the pressure level the service names along', async () => {
    fetched.mockImplementation(() => answer({ ...(WITHIN as object), service: { pressure: 'critical' } }))
    render(<SettingsPage />)
    await settle()
    expect(usePressure.getState().level).toBe('critical')
  })
})

describe('Settings → Appearance (08 §5.31)', () => {
  it('offers the eight themes and the seven palettes and saves the choice with the view settings', async () => {
    useViz.setState({ view: VIEW_DEFAULTS, motion: 'full' })
    window.location.hash = '#part=appearance'
    render(<SettingsPage />)
    await settle()
    expect(screen.getByRole('heading', { level: 1 }).textContent).toBe('Appearance')
    const themes = screen.getByRole('radiogroup', { name: 'Theme' })
    const cards = within(themes).getAllByRole('radio')
    expect(cards).toHaveLength(8)
    expect(within(themes).getByRole('radio', { checked: true }).textContent).toContain('Original')
    await act(async () => {
      within(themes)
        .getByRole('radio', { name: /Blueprint/ })
        .click()
      await vi.advanceTimersByTimeAsync(0)
    })
    expect(useViz.getState().view.theme).toBe('blueprint')
    expect(within(themes).getByRole('radio', { checked: true }).textContent).toContain('Blueprint')
    // saved like every view setting: PUT /api/ui/view after a short wait
    await settle(2000)
    const calls = fetched.mock.calls as unknown as [unknown, RequestInit?][]
    const put = calls.find((c) => String(c[0]) === '/api/ui/view')
    expect(put?.[1]?.method).toBe('PUT')
    expect(put?.[1]?.body as string).toContain('"theme":"blueprint"')

    const palettes = screen.getByRole('radiogroup', { name: 'Data colours' })
    expect(
      within(palettes)
        .getAllByRole('radio')
        .map((r) => r.textContent),
    ).toEqual(['Default', 'Lava', 'Ocean', 'Forest', 'Aurora', 'Mono', 'Sunset'])
    await act(async () => {
      within(palettes).getByRole('radio', { name: 'Lava' }).click()
      await vi.advanceTimersByTimeAsync(0)
    })
    expect(useViz.getState().view.palette).toBe('lava')
    await act(async () => {
      screen.getByRole('switch', { name: 'Colour-blind safe colours' }).click()
      await vi.advanceTimersByTimeAsync(0)
    })
    expect(useViz.getState().view.colourBlind).toBe(true)
    await act(async () => {
      screen.getByRole('radio', { name: 'Calm' }).click()
      await vi.advanceTimersByTimeAsync(0)
    })
    expect(useViz.getState().motion).toBe('calm')
    window.location.hash = ''
  })
})
