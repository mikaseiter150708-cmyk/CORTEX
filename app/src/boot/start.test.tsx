import { act, cleanup, render, screen, waitFor } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { App } from '../App'
import { api } from '../lib/api'
import { useNav } from '../lib/nav'
import { useStore } from '../lib/store'
import { useStartFlow } from './flow'
import { json, lockOf, routes } from './fixtures'
import { useLock } from './lockStore'
import { StartLayer, STATIC_WELCOME_MS } from './StartLayer'
import { afterStart, lockInPlace, startPage, watchLock } from './start'

// the canvas store asks for "reduce motion" when it loads; jsdom has no matchMedia
vi.hoisted(() => {
  window.matchMedia = ((q: string) => ({
    matches: false,
    media: q,
    addEventListener: () => undefined,
    removeEventListener: () => undefined,
  })) as unknown as typeof window.matchMedia
})

/** Routes that return something of the record (docs/api/lock.md: 423 while locked). */
const RECORD =
  /^\/api\/(records|search|viz|ledger|status|memory|sources|exports|anatomy|camera|ui|events|session)/

beforeEach(() => {
  useStartFlow.setState(useStartFlow.getInitialState(), true)
  useLock.setState({ lock: null })
  useStore.setState(useStore.getInitialState(), true)
})
afterEach(() => {
  cleanup()
  vi.unstubAllGlobals()
  vi.useRealTimers()
})

describe('the start decision (21 §1, test 12 page side)', () => {
  it('a service without the lock (404) opens the app as before', async () => {
    vi.stubGlobal('fetch', routes({}).fetch)
    await startPage(false)
    expect(useStartFlow.getState().stage).toBe('app')
  })

  it('locked: a cold start begins the whole film, a reopen the short form', async () => {
    vi.stubGlobal('fetch', routes({ 'GET /api/lock': () => json(lockOf()) }).fetch)
    await startPage(false)
    expect(useStartFlow.getState()).toMatchObject({
      stage: 'film',
      kind: 'cold',
      mode: 'unlock',
      withWindow: true,
    })
    await startPage(true)
    expect(useStartFlow.getState()).toMatchObject({ stage: 'film', kind: 'locked_reopen' })
  })

  it('first start: "Create your cortex"', async () => {
    vi.stubGlobal(
      'fetch',
      routes({ 'GET /api/lock': () => json(lockOf({ profile: null, locked: false })) }).fetch,
    )
    await startPage(false)
    expect(useStartFlow.getState()).toMatchObject({ stage: 'film', kind: 'first', mode: 'create' })
  })

  it('an unlocked reopen plays no film', async () => {
    vi.stubGlobal('fetch', routes({ 'GET /api/lock': () => json(lockOf({ locked: false })) }).fetch)
    await startPage(true)
    expect(useStartFlow.getState().stage).toBe('app')
  })

  it('a cold start with the record open locks first while the sign-in is on', async () => {
    const r = routes({
      'GET /api/lock': () => json(lockOf({ locked: false })),
      'POST /api/lock/lock': () => json({ lock: lockOf() }),
    })
    vi.stubGlobal('fetch', r.fetch)
    await startPage(false)
    expect(r.calls.map((c) => `${c.method} ${c.path}`)).toEqual(['GET /api/lock', 'POST /api/lock/lock'])
    expect(useStartFlow.getState()).toMatchObject({ stage: 'film', withWindow: true })
    expect(useLock.getState().lock?.locked).toBe(true)
  })

  it('sign-in switched off: the film goes from B to the welcome without a window', async () => {
    vi.stubGlobal(
      'fetch',
      routes({ 'GET /api/lock': () => json(lockOf({ locked: false, login_at_start: false })) }).fetch,
    )
    await startPage(false)
    expect(useStartFlow.getState().withWindow).toBe(false)
    render(<StartLayer />)
    await waitFor(() => {
      expect(useStartFlow.getState().stage).toBe('welcome')
    })
    expect(screen.queryByRole('dialog')).toBeNull()
    expect(useStartFlow.getState().displayName).toBe('Lena')
  })
})

describe('nothing of the record before the sign-in (21 §0.2)', () => {
  it('a locked start asks only the lock, mounts no panel and shows the window', async () => {
    const r = routes({ 'GET /api/lock': () => json(lockOf()) })
    vi.stubGlobal('fetch', r.fetch)
    render(<App />)
    await screen.findByRole('dialog', { name: 'Sign in to cortex' })
    await act(async () => {
      await new Promise((res) => setTimeout(res, 50))
    })
    expect(r.calls.map((c) => c.path).filter((p) => RECORD.test(p))).toEqual([])
    expect(screen.queryByRole('complementary', { name: 'Sidebar' })).toBeNull()
    expect(document.title).not.toMatch(/Brain|Ledger/)
  })

  it('the stores ask for nothing while the stage is not open', async () => {
    const r = routes({})
    vi.stubGlobal('fetch', r.fetch)
    useStartFlow.setState({ stage: 'signin' })
    await useStore.getState().refreshStatus()
    await useStore.getState().search('x')
    await useStore.getState().select('r1')
    expect(r.calls).toEqual([])
  })

  it('without a film the welcome stands 800 ms, then the app', () => {
    vi.useFakeTimers()
    useStartFlow.setState({ stage: 'welcome', displayName: 'Lena' })
    render(<StartLayer />)
    expect(screen.getByRole('status').textContent).toBe('Welcome, Lena')
    act(() => {
      vi.advanceTimersByTime(STATIC_WELCOME_MS)
    })
    expect(useStartFlow.getState().stage).toBe('app')
  })
})

describe('a lock while the window is open (21 §1)', () => {
  it('clears the record state and returns to the sign-in', () => {
    vi.stubGlobal('fetch', routes({ 'GET /api/lock': () => json(lockOf()) }).fetch)
    useStartFlow.setState({ stage: 'app' })
    useStore.setState({ query: 'marker', selectedId: 'r1', results: [{ id: 'r1' } as never] })
    const stop = watchLock()
    window.dispatchEvent(new Event('cortex:locked'))
    stop()
    expect(useStore.getState()).toMatchObject({ query: '', selectedId: null, results: [] })
    expect(useStartFlow.getState()).toMatchObject({ stage: 'film', kind: 'locked_in_place', mode: 'unlock' })
  })

  it('any 423 of a record route tells the page', async () => {
    vi.stubGlobal(
      'fetch',
      routes({ 'GET /api/status': () => json({ error: { code: 'CORTEX_LOCKED', message: 'x' } }, 423) })
        .fetch,
    )
    const heard = vi.fn()
    window.addEventListener('cortex:locked', heard)
    await api.status().catch(() => null)
    window.removeEventListener('cortex:locked', heard)
    expect(heard).toHaveBeenCalledTimes(1)
  })

  it('does nothing while the sign-in already stands', () => {
    useStartFlow.setState({ stage: 'signin', kind: 'cold' })
    lockInPlace()
    expect(useStartFlow.getState()).toMatchObject({ stage: 'signin', kind: 'cold' })
  })
})

describe('after the start (21 §5, 08 §5.34)', () => {
  const settle = (): Promise<void> =>
    act(async () => {
      await new Promise((res) => setTimeout(res, 0))
    })

  beforeEach(() => {
    useNav.setState({ page: 'brain' })
  })

  it('a first start opens the onboarding', async () => {
    vi.stubGlobal('fetch', routes({}).fetch)
    useStartFlow.setState({ stage: 'app', kind: 'first' })
    afterStart()
    await waitFor(() => {
      expect(useNav.getState().page).toBe('onboarding')
    })
  })

  it('a later start never shows it', async () => {
    const r = routes({})
    vi.stubGlobal('fetch', r.fetch)
    for (const kind of ['cold', 'locked_reopen', 'locked_in_place'] as const) {
      useStartFlow.setState({ stage: 'app', kind })
      afterStart()
      await settle()
      expect(useNav.getState().page).toBe('brain')
    }
    expect(r.calls).toEqual([])
  })

  it('a finished onboarding is not shown again', async () => {
    const r = routes({
      'GET /api/settings/onboarding.completed_at': () => json({ key: 'onboarding.completed_at', value: 1 }),
    })
    vi.stubGlobal('fetch', r.fetch)
    useStartFlow.setState({ stage: 'app', kind: 'first' })
    afterStart()
    await waitFor(() => {
      expect(r.calls.length).toBe(1)
    })
    await settle()
    expect(useNav.getState().page).toBe('brain')
  })
})
