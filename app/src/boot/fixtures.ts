// Invented lock answers for the tests of the start and the sign-in window (no real profile, no real
// password; docs/api/lock.md).
import { vi } from 'vitest'
import type { Lock } from './lockApi'

/** The invented test password of these tests. */
export const SECRET = 'pebble-lantern-42'

export function lockOf(over: Partial<Lock> = {}): Lock {
  return {
    locked: true,
    profile: { username: 'lena', display_name: 'Lena', touch_id: true, created_at: 1796115600000 },
    strict: false,
    touch_id_available: true,
    login_at_start: true,
    cooldown_until: null,
    failures: 0,
    touch_id_auto_prompt: false,
    start_film: 'full',
    ...over,
  }
}

export const json = (body: unknown, status = 200): Promise<Response> =>
  Promise.resolve(
    new Response(JSON.stringify(body), { status, headers: { 'Content-Type': 'application/json' } }),
  )

export interface Call {
  method: string
  path: string
  body: string | null
}

/** A fetch stub answering by `METHOD /path` (without the query); unknown routes answer 404. */
export function routes(table: Record<string, (body: Record<string, unknown>) => Promise<Response>>): {
  fetch: ReturnType<typeof vi.fn>
  calls: Call[]
} {
  const calls: Call[] = []
  const fetch = vi.fn((url: string, init?: RequestInit) => {
    const method = init?.method ?? 'GET'
    const path = url.split('?')[0] ?? url
    const body = typeof init?.body === 'string' ? init.body : null
    calls.push({ method, path, body })
    const h = table[`${method} ${path}`]
    if (h === undefined) return json({ error: { code: 'NOT_FOUND', message: 'no' } }, 404)
    return h(body === null ? {} : (JSON.parse(body) as Record<string, unknown>))
  })
  return { fetch, calls }
}

/** jsdom has no matchMedia; the split-flap and the window ask it for "reduce motion". */
export function stubMatchMedia(reduce = false): void {
  window.matchMedia = ((q: string) => ({
    matches: reduce && q.includes('reduce'),
    media: q,
    addEventListener: () => undefined,
    removeEventListener: () => undefined,
  })) as unknown as typeof window.matchMedia
}

/** A pretend app shell (Tauri) answering the Touch-ID commands. */
export function stubShell(answer: (cmd: string) => unknown): ReturnType<typeof vi.fn> {
  const invoke = vi.fn((cmd: string) => Promise.resolve(answer(cmd)))
  window.__TAURI_INTERNALS__ = { invoke }
  return invoke
}
