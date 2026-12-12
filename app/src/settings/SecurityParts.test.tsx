import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { json, lockOf, routes, SECRET } from '../boot/fixtures'
import { useLock } from '../boot/lockStore'
import { ProfilePart, SecurityPart } from './SecurityParts'

afterEach(() => {
  cleanup()
  vi.unstubAllGlobals()
})

const sw = (name: RegExp): HTMLElement => screen.getByRole('switch', { name })

describe('Settings → Security (21 §5, §9)', () => {
  it('turning the sign-in off asks for the password first, then saves', async () => {
    let lock = lockOf({ locked: false })
    const r = routes({
      'GET /api/lock': () => json(lock),
      'POST /api/lock/unlock': (b) =>
        b['password'] === SECRET
          ? json({ lock })
          : json({ error: { code: 'BAD_CREDENTIALS', message: 'x' } }, 401),
      'PATCH /api/lock/settings': (b) => {
        lock = { ...lock, ...b }
        return json({ lock })
      },
    })
    vi.stubGlobal('fetch', r.fetch)
    useLock.setState({ lock })
    render(<SecurityPart />)
    fireEvent.click(sw(/Ask to sign in at start/))
    const pw = screen.getByLabelText<HTMLInputElement>('Password')
    expect(r.calls.some((c) => c.method === 'PATCH')).toBe(false)
    fireEvent.change(pw, { target: { value: SECRET } })
    fireEvent.submit(screen.getByRole('button', { name: 'Turn off' }))
    await waitFor(() => {
      expect(sw(/Ask to sign in at start/).getAttribute('aria-checked')).toBe('false')
    })
    const patch = r.calls.find((c) => c.method === 'PATCH')
    expect(JSON.parse(patch?.body ?? '{}')).toEqual({ login_at_start: false })
    expect(pw.value).toBe('')
    expect(JSON.stringify(useLock.getState())).not.toContain(SECRET)
  })

  it('cannot turn the sign-in off in Strict mode', () => {
    vi.stubGlobal(
      'fetch',
      routes({ 'GET /api/lock': () => json(lockOf({ locked: false, strict: true })) }).fetch,
    )
    useLock.setState({ lock: lockOf({ locked: false, strict: true, login_at_start: false }) })
    render(<SecurityPart />)
    const s = sw(/Ask to sign in at start/) as HTMLButtonElement
    expect(s.disabled).toBe(true)
    expect(s.getAttribute('aria-checked')).toBe('true')
  })

  it('Touch ID and its prompt are off and held on a Mac without a sensor; the start film saves', async () => {
    let lock = lockOf({ locked: false, touch_id_available: false })
    const r = routes({
      'GET /api/lock': () => json(lock),
      'PATCH /api/lock/settings': (b) => {
        lock = { ...lock, ...b }
        return json({ lock })
      },
    })
    vi.stubGlobal('fetch', r.fetch)
    useLock.setState({ lock })
    render(<SecurityPart />)
    expect((sw(/^Use Touch ID/) as HTMLButtonElement).disabled).toBe(true)
    expect((sw(/Ask for Touch ID/) as HTMLButtonElement).disabled).toBe(true)
    expect(screen.getByRole('radio', { name: 'Full' }).getAttribute('aria-checked')).toBe('true')
    fireEvent.click(screen.getByRole('radio', { name: 'Short' }))
    await waitFor(() => {
      expect(screen.getByRole('radio', { name: 'Short' }).getAttribute('aria-checked')).toBe('true')
    })
    expect(JSON.parse(r.calls.find((c) => c.method === 'PATCH')?.body ?? '{}')).toEqual({
      start_film: 'short',
    })
  })
})

describe('Settings → Profile (21 §5)', () => {
  it('changes the display name the welcome writes', async () => {
    let lock = lockOf({ locked: false })
    const r = routes({
      'GET /api/lock': () => json(lock),
      'PATCH /api/lock/settings': (b) => {
        const p = lock.profile
        if (p !== null) lock = { ...lock, profile: { ...p, display_name: String(b['display_name']) } }
        return json({ lock })
      },
    })
    vi.stubGlobal('fetch', r.fetch)
    useLock.setState({ lock })
    render(<ProfilePart />)
    expect(screen.getByText('lena')).toBeTruthy()
    const input = screen.getByLabelText('Display name')
    fireEvent.change(input, { target: { value: 'Lena M.' } })
    expect(screen.getByText(/Welcome, Lena M\./)).toBeTruthy()
    fireEvent.submit(screen.getByRole('button', { name: 'Save' }))
    await screen.findByText(/^Saved\./)
    expect(useLock.getState().lock?.profile?.display_name).toBe('Lena M.')
  })
})
