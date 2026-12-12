// The window without a token (D-109). The service gives its token only to the copy of the app the person
// trusted with the record's password. Until then (the first start of a new install, the first start after
// an update) the page asks the shell for the lock's state and sends the sign-in — "Create your cortex" or
// the password — through the shell, which pins this app's own key with it. Passwords pass through here
// only as an argument that goes straight into the shell call; they are never kept.
import { z } from 'zod'

declare global {
  interface Window {
    /** what this build is (the shell says it): a signed release, an unsigned test build, or development */
    __CORTEX_BUILD__?: 'signed' | 'unsigned' | 'development'
  }
}

/** True in the unsigned (ad-hoc) test build: About, Settings and the sign-in say so. */
export function unsignedBuild(): boolean {
  return window.__CORTEX_BUILD__ === 'unsigned'
}

interface TrustState {
  /** The person has to trust this copy of the app with the password before the window may read. */
  needed: boolean
  /** The shell could not reach a service that takes this program for CORTEX. */
  problem: 'NOT_THE_APP' | 'NO_SERVICE' | null
}

const state: TrustState = { needed: false, problem: null }

export function trustNeeded(): boolean {
  return state.needed
}

export function trustProblem(): TrustState['problem'] {
  return state.problem
}

const Api = z.object({ url: z.string(), token: z.string() })
const Connect = z.union([
  z.object({ api: Api }),
  z.object({ trust: z.object({ lock: z.unknown(), sealed: z.unknown().optional() }) }),
  z.object({ error: z.string() }),
])

async function invoke(cmd: string, args?: unknown): Promise<unknown> {
  const t = window.__TAURI_INTERNALS__
  if (t === undefined) return undefined
  try {
    return await t.invoke(cmd, args)
  } catch {
    return undefined
  }
}

/**
 * Inside the app without a token: wait for the service and ask the shell. Returns the lock's state read on
 * the socket when the person has to trust this app first (`undefined` otherwise: the token is set, or
 * there is no shell, or no service).
 */
export async function connectShell(): Promise<unknown> {
  if (window.__CORTEX_API__ !== undefined || window.__TAURI_INTERNALS__ === undefined) return undefined
  const r = Connect.safeParse(await invoke('app_connect'))
  if (!r.success) return undefined
  const v = r.data
  if ('api' in v) {
    window.__CORTEX_API__ = v.api
    return undefined
  }
  if ('trust' in v) {
    state.needed = true
    state.problem = null
    return v.trust.lock
  }
  state.problem = v.error === 'NOT_THE_APP' ? 'NOT_THE_APP' : 'NO_SERVICE'
  return undefined
}

/** What the shell's trust step answers; on success the window has its token. */
export const TrustAnswer = z.union([
  z.object({
    ok: z.literal(true),
    lock: z.unknown(),
    recovery_key: z.string().optional(),
    api: Api.optional(),
  }),
  z.object({ ok: z.literal(false), code: z.string(), until: z.number().optional() }),
])
export type TrustAnswer = z.infer<typeof TrustAnswer>

/** The sign-in through the shell (D-109). */
export async function trustWithPassword(body: {
  password: string
  username?: string
  create?: boolean
  touch_id?: boolean
}): Promise<TrustAnswer> {
  const r = TrustAnswer.safeParse(await invoke('app_trust', { body }))
  if (!r.success) return { ok: false, code: 'CORTEX_UNAVAILABLE' }
  if (r.data.ok) {
    if (r.data.api !== undefined) window.__CORTEX_API__ = r.data.api
    state.needed = false
    // what was asked before the token (the canvas's layout) is asked again
    window.dispatchEvent(new Event('cortex:api'))
  }
  return r.data
}

/** Tests only: back to a window that knows nothing. */
export function resetTrust(): void {
  state.needed = false
  state.problem = null
}
