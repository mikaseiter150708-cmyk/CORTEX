// Pure rules of the start and the sign-in window (spec 21 §1, §4, §5): which start this is, the texts,
// the cool-down clock, the password rules. No secret ever reaches this module's state; functions that see
// a password only measure it and return a number or a verdict.
import type { SigninMode, StartKind } from './flow'
import type { Lock, ShellCode } from './lockApi'

// ---------- the start (21 §1) ----------

export type StartPlan =
  { film: false } | { film: true; kind: StartKind; mode: SigninMode; withWindow: boolean; lockFirst: boolean }

/**
 * What a page that has just loaded does, from `GET /api/lock` (`null`: the service has no lock) and
 * whether this window is a reopen of a window of the same start of the app (`isReopen()`).
 */
export function planStart(lock: Lock | null, reopen: boolean): StartPlan {
  if (lock === null) return { film: false } // a service without the lock: the app as before
  if (lock.profile === null)
    return { film: true, kind: 'first', mode: 'create', withWindow: true, lockFirst: false }
  if (lock.locked)
    return {
      film: true,
      kind: reopen ? 'locked_reopen' : 'cold',
      mode: 'unlock',
      withWindow: true,
      lockFirst: false,
    }
  // open record: a reopened window comes back at once (≤ 400 ms, spec 20), no film
  if (reopen) return { film: false }
  // a cold start never skips the sign-in while it is on: the page locks first (standard mode keeps
  // recording in the background while locked, 21 §5); strict mode cannot switch it off
  if (lock.login_at_start || lock.strict)
    return { film: true, kind: 'cold', mode: 'unlock', withWindow: true, lockFirst: true }
  return { film: true, kind: 'cold', mode: 'unlock', withWindow: false, lockFirst: false }
}

/** The name the welcome writes; the service's display name, else the username with a capital (21 §5). */
export function displayName(lock: Lock | null, fallback = ''): string {
  const p = lock?.profile
  if (p === undefined || p === null) return defaultDisplayName(fallback)
  return p.display_name.trim() !== '' ? p.display_name : defaultDisplayName(p.username)
}

export function defaultDisplayName(username: string): string {
  const u = username.trim()
  return u === '' ? '' : u.charAt(0).toUpperCase() + u.slice(1)
}

// ---------- texts (21 §4, 08 §5.38; typographic apostrophes, 08 §0) ----------

export const TEXT = {
  badCredentials: 'That name and password don’t match.',
  touchNoMatch: 'Touch ID didn’t match. Try again or use your password.',
  touchNeedsPassword: 'Your fingerprints changed. Use your password once.',
  unavailable: 'The CORTEX service is not running.',
  failed: 'That did not work. Try again.',
  nameMissing: 'Choose a name.',
  nameTooLong: 'Use at most 32 characters for the name.',
  tooShort: 'Use at least 8 characters.',
  noMatch: 'The passwords don’t match.',
  badRecoveryKey: 'That recovery key doesn’t match.',
  strictNeedsKey: 'This cortex is in Strict mode: only the recovery key resets the password.',
  ownerNeedsApp: 'Only the cortex app can confirm that you own this Mac.',
  profileExists: 'This Mac already has a cortex. Sign in.',
  passwordChanged: 'Password changed. Sign in with the new one.',
} as const

/**
 * The window's text for a refusal of the service (never echoes what was typed). The contract names the
 * statuses (docs/api/lock.md): 401 wrong data, 409 a profile exists (create) or strict mode (forgot),
 * 400 a password under 8 characters.
 */
export function errorText(code: string, status: number, mode: SigninMode): string {
  if (code === 'CORTEX_UNAVAILABLE') return TEXT.unavailable
  if (code === 'BAD_CREDENTIALS' || status === 401)
    return mode === 'forgot' ? TEXT.badRecoveryKey : TEXT.badCredentials
  if (status === 409) return mode === 'create' ? TEXT.profileExists : TEXT.strictNeedsKey
  if (status === 400) return TEXT.tooShort
  return TEXT.failed
}

/** What a Touch-ID answer means for the window: an error text, or `null` (cancelled: stay, say nothing). */
export function touchText(code: ShellCode): string | null {
  if (code === 'NO_MATCH') return TEXT.touchNoMatch
  if (code === 'NEEDS_PASSWORD') return TEXT.touchNeedsPassword
  return null
}

// ---------- cool-down (06: after 5 failures, growing to 15 min) ----------

/** `m:ss` of what is left, rounded up to the next second (never shows 0:00 while still waiting). */
export function mmss(leftMs: number): string {
  const s = Math.max(0, Math.ceil(leftMs / 1000))
  return `${String(Math.floor(s / 60))}:${String(s % 60).padStart(2, '0')}`
}

export function cooldownText(leftMs: number): string {
  return `Too many tries. Try again in ${mmss(leftMs)}.`
}

/** Spoken once when the cool-down starts (the odometer itself is decoration for VoiceOver). */
export function cooldownSpoken(leftMs: number): string {
  const s = Math.max(0, Math.ceil(leftMs / 1000))
  const m = Math.floor(s / 60)
  const parts = [
    m > 0 ? `${String(m)} minute${m === 1 ? '' : 's'}` : '',
    s % 60 > 0 ? `${String(s % 60)} seconds` : '',
  ]
  return `Too many tries. Try again in ${parts.filter((p) => p !== '').join(' ') || 'a moment'}.`
}

// ---------- passwords (21 §5: at least 8 characters, strength as a line) ----------

export const MIN_PASSWORD = 8

/** 0 (too short) … 4 (very strong): length and the kinds of characters. Returns a number, keeps nothing. */
export function strength(pw: string): 0 | 1 | 2 | 3 | 4 {
  if (pw.length < MIN_PASSWORD) return 0
  const kinds = [/[a-z]/, /[A-Z]/, /\d/, /[^A-Za-z0-9]/].filter((r) => r.test(pw)).length
  let score = 1
  if (pw.length >= 12) score++
  if (pw.length >= 16) score++
  if (kinds >= 3) score++
  if (new Set(pw).size <= 3) score = 1 // "aaaaaaaa", "abababab"
  return Math.min(4, score) as 1 | 2 | 3 | 4
}

export const STRENGTH_WORD = ['At least 8 characters', 'Weak', 'Fair', 'Strong', 'Very strong'] as const

/** The first rule a new profile breaks, or `null`. */
export function checkCreate(username: string, pw: string, repeat: string): string | null {
  const u = username.trim()
  if (u === '') return TEXT.nameMissing
  if (u.length > 32) return TEXT.nameTooLong
  return checkNewPassword(pw, repeat)
}

export function checkNewPassword(pw: string, repeat: string): string | null {
  if (pw.length < MIN_PASSWORD) return TEXT.tooShort
  if (pw !== repeat) return TEXT.noMatch
  return null
}

// ---------- motion of the window (21 §4, §7) ----------

export type Motion = 'full' | 'calm' | 'off'

/** Fade-in of the window when the film hands over: 150 ms, Calm 300 ms, Off and reduced motion at once. */
export function fadeMs(motion: Motion, reduced: boolean): number {
  if (reduced || motion === 'off') return 0
  return motion === 'calm' ? 300 : 150
}

/** The film's hand-over in Full (21 act C, critic round 2): the window fades in over the sparks that
 *  drew it, evenly over ten frames, instead of arriving in two (150 ms with the eased curve). */
export const FILM_HANDOVER_MS = 330

/** The shake of a wrong try (±6 px, 3 swings, 240 ms); Off and reduced motion only flicker the frame. */
export const SHAKE = { px: 6, swings: 3, ms: 240 } as const

/** A rectangle rounded to device pixels, so the film's sparks end exactly on the DOM frame (21 §6). */
export function devicePixelRect(r: { x: number; y: number; width: number; height: number }, dpr: number) {
  const q = (v: number): number => Math.round(v * dpr) / dpr
  const x = q(r.x)
  const y = q(r.y)
  return { x, y, w: q(r.x + r.width) - x, h: q(r.y + r.height) - y }
}
