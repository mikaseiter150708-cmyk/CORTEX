import { act, cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { useHub } from '../hub/store'
import { useLedger } from '../ledger/store'
import { useStore } from '../lib/store'
import { useNav } from '../lib/nav'
import { useStartFlow, type SigninMode } from './flow'
import { json, lockOf, routes, SECRET, stubMatchMedia, stubShell } from './fixtures'
import type { Lock } from './lockApi'
import { useLock } from './lockStore'
import { LoginPanel } from './LoginPanel'

// the canvas store asks for "reduce motion" when it loads; jsdom has no matchMedia
vi.hoisted(() => {
  window.matchMedia = ((q: string) => ({
    matches: false,
    media: q,
    addEventListener: () => undefined,
    removeEventListener: () => undefined,
  })) as unknown as typeof window.matchMedia
})

const RECOVERY = 'CX7Q-M4RD-9KTV-2HWE-LP6N-B3YZ' // invented

function open(lock: Lock, mode: SigninMode = 'unlock'): void {
  useLock.setState({ lock })
  useStartFlow.setState({
    ...useStartFlow.getInitialState(),
    stage: 'signin',
    mode,
    kind: mode === 'create' ? 'first' : 'cold',
  })
  render(<LoginPanel />)
}

const password = (): HTMLInputElement => screen.getByLabelText('Password')
const signIn = (): HTMLElement => screen.getByRole('button', { name: 'Sign in' })
const frame = (): HTMLElement => screen.getByRole('dialog')

function type(el: HTMLElement, value: string): void {
  fireEvent.input(el, { target: { value } })
  fireEvent.change(el, { target: { value } })
}

/** Everything the page keeps that could hold a secret: every store and the browser's storage. */
function kept(): string {
  const stores = [useStartFlow, useLock, useStore, useLedger, useHub, useNav].map((s) =>
    JSON.stringify(s.getState(), (_k, v: unknown) => (v instanceof Map ? [...v.entries()] : v)),
  )
  const storage = [localStorage, sessionStorage].map((st) =>
    Array.from(
      { length: st.length },
      (_, i) => `${st.key(i) ?? ''}=${st.getItem(st.key(i) ?? '') ?? ''}`,
    ).join(';'),
  )
  return [...stores, ...storage, document.cookie].join('\n')
}

beforeEach(() => {
  stubMatchMedia()
  localStorage.clear()
  sessionStorage.clear()
})
afterEach(() => {
  cleanup()
  vi.unstubAllGlobals()
  vi.restoreAllMocks()
  delete window.__TAURI_INTERNALS__
})

describe('the sign-in window (21 §4)', () => {
  it('has the fields, attributes and keyboard order of the spec', () => {
    vi.stubGlobal('fetch', routes({}).fetch)
    open(lockOf())
    const name = screen.getByLabelText<HTMLInputElement>('Username')
    expect(name.getAttribute('autocomplete')).toBe('username')
    expect(name.value).toBe('lena')
    expect(password().type).toBe('password')
    expect(password().getAttribute('autocomplete')).toBe('current-password')
    // the focus lies in the password field when a name is known
    expect(document.activeElement).toBe(password())
    // Tab order: name → password → Sign in → (Touch ID, hidden in a browser) → Forgot password?
    const order = Array.from(frame().querySelectorAll('input, button')).map((e) =>
      e instanceof HTMLInputElement ? e.name : e.textContent,
    )
    expect(order).toEqual(['username', 'password', 'Sign in', 'Forgot password?'])
    expect(screen.getByText('Stays on this Mac.')).toBeTruthy()
    expect(screen.queryByRole('button', { name: /Touch ID/ })).toBeNull()
    expect(frame().getAttribute('aria-label')).toBe('Sign in to cortex')
  })

  it('shows the wordmark as the website: "cor" bold, "tex" regular', () => {
    vi.stubGlobal('fetch', routes({}).fetch)
    open(lockOf())
    const mark = document.querySelector('[class*="wordmark"]')
    expect(mark?.innerHTML).toBe('<b>cor</b>tex')
  })

  it('is laid out but hidden while the film runs, and publishes its frame for the sparks', () => {
    vi.stubGlobal('fetch', routes({}).fetch)
    vi.spyOn(HTMLElement.prototype, 'getBoundingClientRect').mockReturnValue({
      x: 460.3,
      y: 300.2,
      width: 360,
      height: 280,
    } as DOMRect)
    useLock.setState({ lock: lockOf() })
    useStartFlow.setState({ ...useStartFlow.getInitialState(), stage: 'film' })
    render(<LoginPanel />)
    const layer = document.querySelector('[data-stage]')
    expect(layer?.getAttribute('aria-hidden')).toBe('true')
    expect(useStartFlow.getState().panelRect).toEqual({ x: 460, y: 300, w: 360, h: 280 })
    act(() => {
      useStartFlow.getState().setStage('signin')
    })
    expect(layer?.getAttribute('aria-hidden')).toBeNull()
  })

  it('Esc does nothing: the window stays and no listener behind it hears the key', () => {
    vi.stubGlobal('fetch', routes({}).fetch)
    open(lockOf())
    const behind = vi.fn()
    window.addEventListener('keydown', behind)
    const ev = new KeyboardEvent('keydown', { key: 'Escape', bubbles: true, cancelable: true })
    password().dispatchEvent(ev)
    window.removeEventListener('keydown', behind)
    expect(ev.defaultPrevented).toBe(true)
    expect(behind).not.toHaveBeenCalled()
    expect(useStartFlow.getState().stage).toBe('signin')
  })
})

describe('signing in (21 §5, test 7)', () => {
  it('the right password leads to the welcome, and the password is kept nowhere', async () => {
    const r = routes({
      'POST /api/lock/unlock': (b) =>
        b['username'] === 'lena' && b['password'] === SECRET
          ? json({ lock: lockOf({ locked: false }) })
          : json({ error: { code: 'BAD_CREDENTIALS', message: 'no' } }, 401),
    })
    vi.stubGlobal('fetch', r.fetch)
    const logs = [
      vi.spyOn(console, 'log'),
      vi.spyOn(console, 'info'),
      vi.spyOn(console, 'warn'),
      vi.spyOn(console, 'error'),
    ]
    open(lockOf())
    type(password(), SECRET)
    fireEvent.submit(signIn())
    await waitFor(() => {
      expect(useStartFlow.getState().stage).toBe('welcome')
    })
    expect(useStartFlow.getState().displayName).toBe('Lena')
    // the one request body carried it; nothing else does
    expect(r.calls.filter((c) => c.body?.includes(SECRET) === true).map((c) => c.path)).toEqual([
      '/api/lock/unlock',
    ])
    expect(password().value).toBe('')
    expect(kept()).not.toContain(SECRET)
    expect(document.body.innerHTML).not.toContain(SECRET)
    for (const l of logs) expect(JSON.stringify(l.mock.calls)).not.toContain(SECRET)
  })

  it('a wrong password and a wrong name read the same; the window shakes and the input is cleared', async () => {
    vi.stubGlobal(
      'fetch',
      routes({
        'POST /api/lock/unlock': () => json({ error: { code: 'BAD_CREDENTIALS', message: 'x' } }, 401),
      }).fetch,
    )
    open(lockOf())
    type(password(), 'wrong-one-1')
    fireEvent.submit(signIn())
    await screen.findByText('That name and password don’t match.')
    expect(password().value).toBe('')
    expect(frame().className).toMatch(/shake/)
    expect(useStartFlow.getState().failures).toBe(1)
    type(screen.getByLabelText('Username'), 'noa')
    type(password(), 'wrong-one-2')
    fireEvent.submit(signIn())
    await waitFor(() => {
      expect(useStartFlow.getState().failures).toBe(2)
    })
    expect(screen.getByRole('alert').textContent).toBe('That name and password don’t match.')
    expect(kept()).not.toContain('wrong-one')
    expect(useStartFlow.getState().stage).toBe('signin')
  })

  it('after too many tries: a cool-down with a running clock, Sign in held', async () => {
    const until = Date.now() + 134_000
    vi.stubGlobal(
      'fetch',
      routes({
        'POST /api/lock/unlock': () => json({ error: { code: 'COOLDOWN', message: 'x', until } }, 429),
      }).fetch,
    )
    open(lockOf({ failures: 4 }))
    type(password(), 'wrong-one-5')
    fireEvent.submit(signIn())
    const status = await screen.findByRole('status')
    expect(status.querySelector('[data-cooldown]')?.getAttribute('data-cooldown')).toMatch(
      /^Too many tries\. Try again in 2:1[34]\.$/,
    )
    expect(status.textContent).toContain('Too many tries. Try again in 2 minutes 1')
    expect(screen.getByRole<HTMLButtonElement>('button', { name: 'Sign in' }).disabled).toBe(true)
    expect(password().disabled).toBe(true)
  })

  it('a cool-down the service already reports holds the window from the start', () => {
    vi.stubGlobal('fetch', routes({}).fetch)
    open(lockOf({ failures: 5, cooldown_until: Date.now() + 61_000 }))
    expect(
      screen.getByRole('status').querySelector('[data-cooldown]')?.getAttribute('data-cooldown'),
    ).toMatch(/Try again in 1:0[01]\./)
  })
})

describe('Touch ID (21 §4, §5, test 8)', () => {
  it('is hidden in a browser and on a Mac without a sensor', () => {
    vi.stubGlobal('fetch', routes({}).fetch)
    open(lockOf())
    expect(screen.queryByRole('button', { name: /Touch ID/ })).toBeNull()
    cleanup()
    stubShell(() => ({ ok: true }))
    open(lockOf({ touch_id_available: false }))
    expect(screen.queryByRole('button', { name: /Touch ID/ })).toBeNull()
  })

  it('success leads to the welcome; the reason macOS shows is "unlock your cortex"', async () => {
    vi.stubGlobal('fetch', routes({ 'GET /api/lock': () => json(lockOf({ locked: false })) }).fetch)
    const invoke = stubShell(() => ({ ok: true }))
    open(lockOf())
    fireEvent.click(screen.getByRole('button', { name: 'Use Touch ID' }))
    await waitFor(() => {
      expect(useStartFlow.getState().stage).toBe('welcome')
    })
    expect(invoke).toHaveBeenCalledWith('lock_touch_id', { reason: 'unlock your cortex' })
  })

  it('no match shows the text of 08 §5.38; cancelling stays at the window and says nothing', async () => {
    vi.stubGlobal('fetch', routes({}).fetch)
    let answer: unknown = { ok: false, code: 'NO_MATCH' }
    stubShell(() => answer)
    open(lockOf())
    fireEvent.click(screen.getByRole('button', { name: 'Use Touch ID' }))
    await screen.findByText('Touch ID didn’t match. Try again or use your password.')
    answer = { ok: false, code: 'CANCELLED' }
    fireEvent.click(screen.getByRole('button', { name: 'Use Touch ID' }))
    await waitFor(() => {
      expect(screen.getByRole('button', { name: 'Use Touch ID' }).getAttribute('aria-busy')).toBeNull()
    })
    expect(useStartFlow.getState().stage).toBe('signin')
  })

  it('asks once by itself when the window stands and the auto prompt is on', async () => {
    vi.stubGlobal('fetch', routes({}).fetch)
    const invoke = stubShell(() => ({ ok: false, code: 'CANCELLED' }))
    open(lockOf({ touch_id_auto_prompt: true }))
    await waitFor(() => {
      expect(invoke).toHaveBeenCalledTimes(1)
    })
  })
})

describe('Create your cortex (21 §5, test 9)', () => {
  it('checks the rules, shows the recovery key once, then welcomes the new name', async () => {
    const r = routes({
      'POST /api/lock/create': (b) =>
        json({
          lock: lockOf({
            locked: false,
            profile: {
              username: String(b['username']),
              display_name: 'Noa',
              touch_id: b['touch_id'] === true,
              created_at: 1,
            },
          }),
          recovery_key: RECOVERY,
        }),
    })
    vi.stubGlobal('fetch', r.fetch)
    stubShell(() => ({ ok: true }))
    open(lockOf({ profile: null, locked: false }), 'create')
    expect(screen.getByRole('heading', { name: 'Create your cortex' })).toBeTruthy()
    expect(document.activeElement).toBe(screen.getByLabelText('Username'))
    expect(screen.getByRole('switch', { name: /Use Touch ID/ }).getAttribute('aria-checked')).toBe('true')
    const create = (): HTMLElement => screen.getByRole('button', { name: 'Create' })

    type(screen.getByLabelText('Username'), 'noa')
    type(password(), 'short')
    fireEvent.submit(create())
    expect(screen.getByRole('alert').textContent).toBe('Use at least 8 characters.')

    type(password(), SECRET)
    expect(screen.getByText('Very strong')).toBeTruthy()
    type(screen.getByLabelText('Repeat password'), `${SECRET}x`)
    fireEvent.submit(create())
    expect(screen.getByRole('alert').textContent).toBe('The passwords don’t match.')
    expect(r.calls).toEqual([])

    type(password(), SECRET)
    type(screen.getByLabelText('Repeat password'), SECRET)
    fireEvent.submit(create())
    await screen.findByText(RECOVERY)
    expect(JSON.parse(r.calls[0]?.body ?? '{}')).toEqual({
      username: 'noa',
      password: SECRET,
      touch_id: true,
    })
    // the key is on screen once, in no store
    expect(kept()).not.toContain(RECOVERY)
    expect(kept()).not.toContain(SECRET)
    fireEvent.click(screen.getByRole('button', { name: 'I saved it' }))
    expect(useStartFlow.getState().stage).toBe('welcome')
    expect(useStartFlow.getState().displayName).toBe('Noa')
    expect(document.body.innerHTML).not.toContain(RECOVERY)
  })
})

describe('Forgot password? (21 §5, test 10)', () => {
  it('standard mode: the Mac owner confirms, then a new password', async () => {
    const r = routes({ 'POST /api/lock/forgot': () => json({ lock: lockOf({ locked: false }) }) })
    vi.stubGlobal('fetch', r.fetch)
    const invoke = stubShell(() => ({ ok: true }))
    open(lockOf())
    fireEvent.click(screen.getByRole('button', { name: 'Forgot password?' }))
    expect(screen.queryByLabelText('Recovery key')).toBeNull()
    fireEvent.submit(screen.getByRole('button', { name: 'Confirm it’s you' }))
    await screen.findByLabelText('New password')
    expect(invoke).toHaveBeenCalledWith('lock_owner_check', expect.anything())
    type(screen.getByLabelText('New password'), SECRET)
    type(screen.getByLabelText('Repeat password'), SECRET)
    fireEvent.submit(screen.getByRole('button', { name: 'Set new password' }))
    await waitFor(() => {
      expect(useStartFlow.getState().stage).toBe('welcome')
    })
    expect(JSON.parse(r.calls[0]?.body ?? '{}')).toEqual({ new_password: SECRET })
    expect(kept()).not.toContain(SECRET)
  })

  it('standard mode in a browser: no owner check, no reset', async () => {
    vi.stubGlobal('fetch', routes({}).fetch)
    open(lockOf())
    fireEvent.click(screen.getByRole('button', { name: 'Forgot password?' }))
    fireEvent.submit(screen.getByRole('button', { name: 'Confirm it’s you' }))
    await screen.findByText('Only the cortex app can confirm that you own this Mac.')
    expect(screen.queryByLabelText('New password')).toBeNull()
  })

  it('strict mode: only with the recovery key, never the owner check', async () => {
    const r = routes({
      'POST /api/lock/forgot': (b) =>
        b['recovery_key'] === RECOVERY
          ? json({ lock: lockOf({ locked: false, strict: true }) })
          : json({ error: { code: 'BAD_CREDENTIALS', message: 'x' } }, 401),
    })
    vi.stubGlobal('fetch', r.fetch)
    const invoke = stubShell(() => ({ ok: true }))
    open(lockOf({ strict: true }))
    fireEvent.click(screen.getByRole('button', { name: 'Forgot password?' }))
    type(screen.getByLabelText('Recovery key'), 'WRONG-KEY')
    type(screen.getByLabelText('New password'), SECRET)
    type(screen.getByLabelText('Repeat password'), SECRET)
    fireEvent.submit(screen.getByRole('button', { name: 'Set new password' }))
    await screen.findByText('That recovery key doesn’t match.')
    expect(screen.getByLabelText<HTMLInputElement>('Recovery key').value).toBe('')
    type(screen.getByLabelText('Recovery key'), RECOVERY)
    type(screen.getByLabelText('New password'), SECRET)
    type(screen.getByLabelText('Repeat password'), SECRET)
    fireEvent.submit(screen.getByRole('button', { name: 'Set new password' }))
    await waitFor(() => {
      expect(useStartFlow.getState().stage).toBe('welcome')
    })
    expect(invoke).not.toHaveBeenCalledWith('lock_owner_check', expect.anything())
    expect(kept()).not.toContain(RECOVERY)
  })
})
