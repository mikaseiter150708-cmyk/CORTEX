import { afterEach, describe, expect, it, vi } from 'vitest'
import {
  connectShell,
  resetTrust,
  trustNeeded,
  trustProblem,
  trustWithPassword,
  unsignedBuild,
} from './trust'
import { lockApi } from './lockApi'

function shell(answer: (cmd: string, args: unknown) => unknown): ReturnType<typeof vi.fn> {
  const invoke = vi.fn((cmd: string, args?: unknown) => Promise.resolve(answer(cmd, args)))
  window.__TAURI_INTERNALS__ = { invoke }
  return invoke
}

const LOCK = {
  locked: false,
  profile: null,
  strict: false,
  touch_id_available: false,
  login_at_start: true,
  cooldown_until: null,
  failures: 0,
}

afterEach(() => {
  delete window.__TAURI_INTERNALS__
  delete window.__CORTEX_API__
  delete window.__CORTEX_BUILD__
  resetTrust()
  vi.unstubAllGlobals()
})

describe('a window without a token (D-109)', () => {
  it('takes the token the shell got for a trusted app', async () => {
    shell(() => ({ api: { url: 'http://127.0.0.1:1', token: 't' } }))
    expect(await connectShell()).toBeUndefined()
    expect(window.__CORTEX_API__).toEqual({ url: 'http://127.0.0.1:1', token: 't' })
    expect(trustNeeded()).toBe(false)
  })

  it('an untrusted app: the lock from the socket, and the sign-in goes through the shell', async () => {
    const fetchSpy = vi.fn()
    vi.stubGlobal('fetch', fetchSpy)
    const invoke = shell((cmd) =>
      cmd === 'app_connect'
        ? { trust: { lock: LOCK, sealed: false } }
        : {
            ok: true,
            lock: {
              ...LOCK,
              profile: { username: 'tester', display_name: 'Tester', touch_id: false, created_at: 1 },
            },
            recovery_key: 'w '.repeat(24).trim(),
            api: { url: 'http://127.0.0.1:2', token: 'u' },
          },
    )
    expect(await connectShell()).toEqual(LOCK)
    expect(trustNeeded()).toBe(true)
    const r = await lockApi.create('tester', 'invented-pass', false)
    expect(r.recovery_key.split(' ')).toHaveLength(24)
    // the password went into the one shell call, never into fetch
    expect(fetchSpy).not.toHaveBeenCalled()
    expect(invoke).toHaveBeenCalledWith('app_trust', {
      body: { username: 'tester', password: 'invented-pass', create: true, touch_id: false },
    })
    expect(window.__CORTEX_API__).toEqual({ url: 'http://127.0.0.1:2', token: 'u' })
    expect(trustNeeded()).toBe(false)
  })

  it('a wrong password is a refusal the sign-in shows, and nothing is trusted', async () => {
    shell((cmd) =>
      cmd === 'app_connect' ? { trust: { lock: LOCK } } : { ok: false, code: 'BAD_CREDENTIALS' },
    )
    await connectShell()
    await expect(lockApi.unlock('tester', 'wrong-pass')).rejects.toMatchObject({
      code: 'BAD_CREDENTIALS',
      status: 401,
    })
    expect(trustNeeded()).toBe(true)
    expect(window.__CORTEX_API__).toBeUndefined()
    expect(await trustWithPassword({ password: 'x' })).toEqual({ ok: false, code: 'BAD_CREDENTIALS' })
  })

  it('a service that does not take this program for the app is said plainly', async () => {
    shell(() => ({ error: 'NOT_THE_APP' }))
    expect(await connectShell()).toBeUndefined()
    expect(trustProblem()).toBe('NOT_THE_APP')
  })

  it('in a browser (no shell) nothing changes', async () => {
    expect(await connectShell()).toBeUndefined()
    expect(trustNeeded()).toBe(false)
  })

  it('names the unsigned test build', () => {
    window.__CORTEX_BUILD__ = 'unsigned'
    expect(unsignedBuild()).toBe(true)
    window.__CORTEX_BUILD__ = 'signed'
    expect(unsignedBuild()).toBe(false)
  })
})
