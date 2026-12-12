import { act, cleanup, fireEvent, render, screen, within } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { useViz } from '../canvas/vizStore'
import { useNav } from '../lib/nav'
import { PULSE } from './fixtures'
import { PulsePage } from './PulsePage'
import { usePulse } from './store'

// the canvas store asks for "reduce motion" when it loads; jsdom has no matchMedia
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

let fetched = vi.fn(() => answer(PULSE))

const settle = async (ms = 0): Promise<void> => {
  await act(async () => {
    await vi.advanceTimersByTimeAsync(ms)
  })
}

beforeEach(() => {
  vi.useFakeTimers()
  fetched = vi.fn(() => answer(PULSE))
  vi.stubGlobal('fetch', fetched)
  usePulse.setState({ data: null, loading: true, error: null, wall: false })
  useViz.setState({ motion: 'full' })
  useNav.setState({ page: 'pulse' })
})
afterEach(() => {
  cleanup()
  vi.useRealTimers()
  vi.unstubAllGlobals()
})

describe('Pulse', () => {
  it('asks the service once and draws every tile it answered, in its order', async () => {
    render(<PulsePage />)
    await settle()
    expect(fetched).toHaveBeenCalledWith('/api/pulse', expect.anything())
    const tiles = within(screen.getByRole('list', { name: 'Tiles' })).getAllByRole('listitem')
    expect(tiles.map((t) => t.dataset['tile'])).toEqual(PULSE.tiles.map((t) => t.id))
    // grid units of 12 §1
    const heat = tiles[3]
    expect(heat?.style.gridColumn).toBe('span 2')
    expect(heat?.style.gridRow).toBe('span 2')
  })

  it('reads every tile to VoiceOver as title, value and "estimate" where it applies (12 test 20)', async () => {
    render(<PulsePage />)
    await settle()
    expect(
      screen.getByRole('button', { name: 'Context saved: 1,200, 30 days · 400 today, estimate' }),
    ).toBeTruthy()
    expect(screen.getByRole('button', { name: /^Range: No data yet/ })).toBeTruthy()
    // the estimate is also marked on the tile itself (12 test 10)
    expect(screen.getAllByText('≈ estimate').length).toBeGreaterThan(0)
  })

  it('tells each tile its source and calculation on hover', async () => {
    render(<PulsePage />)
    await settle()
    const how = document.getElementById('how-CONTEXT_SAVED')
    expect(how?.textContent).toBe(
      '≈ estimate · Source: recall_log\n≈ estimate: sum(recall_log.tokens) of the last 30 days',
    )
  })

  it('opens source and calculation for every tile under the pointer, and closes it again (12 §2)', async () => {
    render(<PulsePage />)
    await settle()
    for (const t of PULSE.tiles) {
      const el = document.querySelector<HTMLElement>(`[data-tile="${t.id}"]`)
      if (el === null) throw new Error(t.id)
      const how = el.querySelector('[role="tooltip"]')
      expect(el.hasAttribute('data-open'), t.id).toBe(false)
      expect(how?.getAttribute('aria-hidden'), t.id).toBe('true')
      const hit = el.querySelector('button')
      if (hit === null) throw new Error(t.id)
      fireEvent.pointerEnter(hit)
      expect(el.hasAttribute('data-open'), t.id).toBe(true)
      expect(how?.getAttribute('aria-hidden'), t.id).toBe('false')
      expect(how?.textContent, t.id).toContain(`Source: ${t.source}`)
      expect(how?.textContent, t.id).toContain(t.calc)
      fireEvent.pointerLeave(hit)
      expect(el.hasAttribute('data-open'), t.id).toBe(false)
    }
    // the keyboard opens it too
    const ledger = document.querySelector<HTMLElement>('[data-tile="LEDGER"]')
    fireEvent.focus(ledger?.querySelector('button') ?? document.body)
    expect(ledger?.hasAttribute('data-open')).toBe(true)
  })

  it('sizes an empty tile to its sentence: one row, not two (critic p5)', async () => {
    render(<PulsePage />)
    await settle()
    const empty = document.querySelector<HTMLElement>('[data-tile="RECALL_LATENCY"]')
    expect(empty?.style.gridRow).toBe('span 1')
    expect(document.querySelector<HTMLElement>('[data-tile="ACTIVITY_HEATMAP"]')?.style.gridRow).toBe(
      'span 2',
    )
  })

  it('stands every weekday letter on its own row of dots (critic p5)', async () => {
    render(<PulsePage />)
    await settle()
    const rows = document.querySelectorAll('[data-tile="ACTIVITY_HEATMAP"] [data-matrix] [data-row]')
    expect(rows.length).toBe(7)
    rows.forEach((r, w) => {
      expect(r.firstElementChild?.textContent).toBe(['M', 'T', 'W', 'T', 'F', 'S', 'S'][w])
      expect(r.querySelectorAll('[data-level]').length).toBe(24)
    })
  })

  it('says so when the AI numbers are a demo day', async () => {
    render(<PulsePage />)
    await settle()
    expect(document.querySelector('[data-demo]')).toBeNull()
    act(() => {
      usePulse.setState({ data: { ...PULSE, demo: true } })
    })
    expect(document.querySelector('[data-demo]')?.textContent).toBe(
      'Demo day: the AI numbers are invented sample rows',
    )
  })

  it('fills the limit bar and says why when the budget is used (12 test 13)', async () => {
    render(<PulsePage />)
    await settle()
    // the bar is drawn for the eye; VoiceOver hears the status in the tile's label
    const bar = document.querySelector('[data-tile="SPEND_MONTH"] [role="meter"]')
    expect(bar?.getAttribute('aria-valuenow')).toBe('100')
    expect(
      screen.getByRole('button', { name: /^Spend this month: \$10\.25, The monthly AI limit is used up/ }),
    ).toBeTruthy()
    expect(
      screen.getAllByText('The monthly AI limit is used up. AI work is paused until 1 Jan.').length,
    ).toBeGreaterThan(0)
  })

  it('titles every tile in plain English, never with its key (D-062)', async () => {
    render(<PulsePage />)
    await settle()
    const titles = [...document.querySelectorAll('[data-tile] header')].map((h) => h.textContent)
    expect(titles).toContain('Spend this month')
    expect(titles).toContain('When you work')
    expect(titles.some((x) => /[A-Z]+_[A-Z]+/.test(x))).toBe(false)
  })

  it('counts a number up on first sight, then flips a change in Full; Off only cross-fades (12 test 4)', async () => {
    render(<PulsePage />)
    await settle()
    // the first count runs on the UI clock and starts at zero
    const counting = document.querySelector('[data-tile="SPEND_MONTH"] [aria-label="$10.25"]')
    expect(counting?.textContent).not.toBe('$10.25')
    await settle(2500)
    const spend = (): Element | null =>
      document.querySelector(
        '[data-tile="SPEND_MONTH"] [aria-label="$10.25"], [data-tile="SPEND_MONTH"] [aria-label="$11.75"]',
      )
    expect(spend()?.querySelectorAll('[aria-hidden="true"] > span').length).toBeGreaterThan(3)
    act(() => {
      useViz.setState({ motion: 'off' })
    })
    const next = structuredClone(PULSE)
    const t = next.tiles[0]
    if (t !== undefined) t.display = '$11.75'
    act(() => {
      usePulse.setState({ data: next })
    })
    const el = spend()
    expect(el?.textContent).toBe('$11.75')
    expect(el?.className).toContain('fade')
  })

  it('opens the view of a tile on click', async () => {
    render(<PulsePage />)
    await settle()
    fireEvent.click(screen.getByRole('button', { name: 'Ledger: 4' }))
    expect(useNav.getState().page).toBe('files')
    expect(useNav.getState().filesTab).toBe('ledger')
  })

  it('wall mode: the cursor goes after 3 s still, Esc leaves and lets the screen sleep again (12 test 14)', async () => {
    const release = vi.fn(() => Promise.resolve())
    const request = vi.fn(() => Promise.resolve({ release }))
    Object.defineProperty(navigator, 'wakeLock', { value: { request }, configurable: true })
    render(<PulsePage />)
    await settle()
    fireEvent.click(screen.getByRole('button', { name: 'Wall' }))
    await settle()
    expect(usePulse.getState().wall).toBe(true)
    expect(request).toHaveBeenCalledWith('screen')
    const pageEl = screen.getByRole('region', { name: 'Pulse' })
    expect(pageEl.className).not.toContain('idle')
    await settle(3100)
    expect(pageEl.className).toContain('idle')
    fireEvent.mouseMove(window)
    await settle()
    expect(pageEl.className).not.toContain('idle')
    fireEvent.keyDown(window, { key: 'Escape' })
    await settle()
    expect(usePulse.getState().wall).toBe(false)
    expect(release).toHaveBeenCalled()
  })

  it('talks only to the local service while it is open (12 test 17)', async () => {
    const sockets: string[] = []
    const Real = window.WebSocket
    vi.stubGlobal(
      'WebSocket',
      class extends EventTarget {
        constructor(url: string) {
          super()
          sockets.push(url)
        }
        close(): void {}
      },
    )
    vi.stubGlobal(
      'EventSource',
      class extends EventTarget {
        constructor(url: string) {
          super()
          sockets.push(url)
        }
        close(): void {}
      },
    )
    render(<PulsePage />)
    // a minute open: the 5 s refresh, the hero scene, the ticker
    await settle(60_000)
    const urls = [...fetched.mock.calls.map((c) => String((c as unknown[])[0])), ...sockets]
    expect(urls.length).toBeGreaterThan(5)
    // every request is a path of the page's own origin (the local service behind it), none a host
    for (const u of urls) expect(u, u).toMatch(/^\/api\//)
    vi.stubGlobal('WebSocket', Real)
  })

  it('says what went wrong when the service cannot answer', async () => {
    fetched = vi.fn(() => answer({ error: { code: 'CORTEX_LOCKED', message: 'The record is locked.' } }, 423))
    vi.stubGlobal('fetch', fetched)
    render(<PulsePage />)
    await settle()
    expect(screen.getByRole('alert').textContent).toBeTruthy()
  })
})
