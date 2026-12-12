// The lock of the service (docs/api/lock.md, spec 06 "Touch-ID-Sperre", 21 §5) and the Touch-ID commands
// of the app shell. Passwords and recovery keys pass through here only as an argument that goes straight
// into the one request body: they are never kept, logged, echoed or put into an error (21 §5, test 7).
import { z } from 'zod'
import { trustNeeded, trustWithPassword } from './trust'

export const Profile = z.object({
  username: z.string(),
  display_name: z.string(),
  touch_id: z.boolean(),
  created_at: z.number(),
})
export type Profile = z.infer<typeof Profile>

export const FilmMode = z.enum(['full', 'short', 'off'])
export type FilmMode = z.infer<typeof FilmMode>

export const Lock = z.object({
  locked: z.boolean(),
  profile: Profile.nullable(),
  strict: z.boolean(),
  touch_id_available: z.boolean(),
  login_at_start: z.boolean(),
  cooldown_until: z.number().nullable(),
  failures: z.number(),
  // settings the page needs before a sign-in (21 §9); older services leave them out
  touch_id_auto_prompt: z.boolean().default(true),
  start_film: FilmMode.default('full'),
})
export type Lock = z.infer<typeof Lock>

/** A refusal of the service. `until` is set for `COOLDOWN` (ms since the epoch). Never holds a secret. */
export class LockError extends Error {
  constructor(
    readonly code: string,
    readonly status: number,
    readonly until: number | null = null,
  ) {
    super(code)
  }
}

const ErrorBody = z.object({
  error: z.object({ code: z.string(), until: z.number().optional() }).loose(),
  until: z.number().optional(),
})

function headers(json: boolean): Record<string, string> {
  const h: Record<string, string> = {}
  const t = window.__CORTEX_API__?.token
  if (t !== undefined) h['x-cortex-token'] = t
  if (json) h['Content-Type'] = 'application/json'
  return h
}

async function call<T>(schema: z.ZodType<T>, method: string, path: string, body?: unknown): Promise<T> {
  let res: Response
  try {
    res = await fetch((window.__CORTEX_API__?.url ?? '') + path, {
      method,
      headers: headers(body !== undefined),
      cache: 'no-store',
      // the body is built here and handed to fetch; nothing else keeps it
      ...(body === undefined ? {} : { body: JSON.stringify(body) }),
    })
  } catch {
    throw new LockError('CORTEX_UNAVAILABLE', 0)
  }
  const answer: unknown = await res.json().catch(() => null)
  if (!res.ok) {
    const e = ErrorBody.safeParse(answer)
    const code = e.success ? e.data.error.code : `HTTP_${String(res.status)}`
    const until = e.success ? (e.data.error.until ?? e.data.until ?? null) : null
    throw new LockError(code, res.status, until)
  }
  return schema.parse(answer)
}

const WithLock = z.object({ lock: Lock })
const Created = z.object({ lock: Lock, recovery_key: z.string() })

/** HTTP status the page's errors use for a code of the shell's trust step. */
const TRUST_STATUS: Record<string, number> = {
  BAD_CREDENTIALS: 401,
  COOLDOWN: 429,
  NO_PROFILE: 409,
  CONFLICT: 409,
  INVALID_ARGUMENT: 400,
  CORTEX_UNAVAILABLE: 0,
  NOT_AVAILABLE: 0,
}

/** The sign-in of a window without a token goes through the shell, which trusts this app with it (D-109). */
async function viaShell<T>(
  schema: z.ZodType<T>,
  body: { password: string; username?: string; create?: boolean; touch_id?: boolean },
): Promise<T> {
  const r = await trustWithPassword(body)
  if (!r.ok) throw new LockError(r.code, TRUST_STATUS[r.code] ?? 403, r.until ?? null)
  return schema.parse(r)
}

export const lockApi = {
  /** The lock's state; answered while locked. `null` when the service has no lock (404: an older service). */
  state: async (): Promise<Lock | null> => {
    try {
      return await call(Lock, 'GET', '/api/lock')
    } catch (e) {
      if (e instanceof LockError && e.status === 404) return null
      throw e
    }
  },
  create: (username: string, password: string, touchId: boolean) =>
    trustNeeded()
      ? viaShell(Created, { username, password, create: true, touch_id: touchId })
      : call(Created, 'POST', '/api/lock/create', { username, password, touch_id: touchId }),
  unlock: async (username: string, password: string): Promise<Lock> =>
    trustNeeded()
      ? (await viaShell(WithLock, { username, password })).lock
      : (await call(WithLock, 'POST', '/api/lock/unlock', { username, password })).lock,
  lock: async (): Promise<Lock> => (await call(WithLock, 'POST', '/api/lock/lock', {})).lock,
  forgot: async (newPassword: string, recoveryKey: string | null): Promise<Lock> =>
    (
      await call(
        WithLock,
        'POST',
        '/api/lock/forgot',
        recoveryKey === null
          ? { new_password: newPassword }
          : { recovery_key: recoveryKey, new_password: newPassword },
      )
    ).lock,
  settings: async (patch: {
    login_at_start?: boolean
    touch_id?: boolean
    touch_id_auto_prompt?: boolean
    start_film?: FilmMode
    display_name?: string
  }): Promise<Lock> => (await call(WithLock, 'PATCH', '/api/lock/settings', patch)).lock,
}

// ---------- the app shell (Tauri commands, docs/api/lock.md "Touch ID") ----------

export type ShellCode = 'CANCELLED' | 'NO_MATCH' | 'NOT_AVAILABLE' | 'NEEDS_PASSWORD'
export type ShellAnswer = { ok: true } | { ok: false; code: ShellCode }

const ShellReply = z.union([
  z.object({ ok: z.literal(true) }),
  z.object({
    ok: z.literal(false),
    code: z.enum(['CANCELLED', 'NO_MATCH', 'NOT_AVAILABLE', 'NEEDS_PASSWORD']),
  }),
])

/** True inside the app's window; in a browser (development) the shell and with it Touch ID is missing. */
export function hasShell(): boolean {
  return window.__TAURI_INTERNALS__ !== undefined
}

async function shell(cmd: string, reason: string): Promise<ShellAnswer> {
  const t = window.__TAURI_INTERNALS__
  if (t === undefined) return { ok: false, code: 'NOT_AVAILABLE' }
  try {
    const r = ShellReply.safeParse(await t.invoke(cmd, { reason }))
    return r.success ? r.data : { ok: false, code: 'NOT_AVAILABLE' }
  } catch {
    return { ok: false, code: 'NOT_AVAILABLE' }
  }
}

/** Touch ID; on `ok` the service is unlocked. macOS shows its own dialog with `reason`. */
export function touchId(reason = 'unlock your cortex'): Promise<ShellAnswer> {
  return shell('lock_touch_id', reason)
}

/** The Mac owner's confirmation (`.deviceOwnerAuthentication`) for "Forgot password?" in standard mode. */
export function ownerCheck(reason = 'reset the password of your cortex'): Promise<ShellAnswer> {
  return shell('lock_owner_check', reason)
}
