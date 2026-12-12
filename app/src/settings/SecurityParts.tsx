// Settings → Security and Settings → Profile (spec 21 §5, §9; 08 §5.31): ask to sign in at start
// (turning it off needs Touch ID or the password; never in Strict mode), Touch ID and its automatic
// prompt, the start film (Full / Short / Off), and the display name the welcome writes. All of it lives
// in the lock (`PATCH /api/lock/settings`, docs/api/lock.md); the password asked for turning the sign-in
// off stays in its input and the one request, as in the sign-in window.
import { useEffect, useRef, useState, type ReactElement } from 'react'
import { hasShell, LockError, lockApi, touchId, type FilmMode, type Lock } from '../boot/lockApi'
import { useLock } from '../boot/lockStore'
import { defaultDisplayName, TEXT } from '../boot/model'
import { Toggle } from '../design/Toggle'
import page from '../ledger/ledger.module.css'
import s from './settings.module.css'
import x from './security.module.css'

type Patch = Parameters<typeof lockApi.settings>[0]

const FILM: [FilmMode, string][] = [
  ['full', 'Full'],
  ['short', 'Short'],
  ['off', 'Off'],
]

function useSave(): {
  save: (p: Patch) => Promise<boolean>
  error: string | null
  setError: (e: string | null) => void
} {
  const [error, setError] = useState<string | null>(null)
  const save = async (p: Patch): Promise<boolean> => {
    try {
      useLock.getState().setLock(await lockApi.settings(p))
      setError(null)
      return true
    } catch (e) {
      setError(
        e instanceof LockError && e.status === 409
          ? 'Strict mode always asks to sign in.'
          : e instanceof LockError && e.code === 'CORTEX_UNAVAILABLE'
            ? TEXT.unavailable
            : 'Could not save. Try again.',
      )
      return false
    }
  }
  return { save, error, setError }
}

function Unavailable(): ReactElement {
  return <p className={s.quiet}>This part needs the cortex service with its lock. It is not answering.</p>
}

/** Turning the sign-in off asks for Touch ID or the password first (21 §5). */
function ConfirmOff({
  lock,
  onDone,
  onCancel,
}: {
  lock: Lock
  onDone: () => void
  onCancel: () => void
}): ReactElement {
  const pw = useRef<HTMLInputElement>(null)
  const [problem, setProblem] = useState<string | null>(null)
  const [busy, setBusy] = useState(false)
  const touch = hasShell() && lock.touch_id_available && lock.profile?.touch_id === true
  useEffect(() => {
    pw.current?.focus()
  }, [])
  const withPassword = async (): Promise<void> => {
    const el = pw.current
    const name = lock.profile?.username ?? ''
    if (el === null) return
    const value = el.value
    el.value = ''
    setBusy(true)
    try {
      await lockApi.unlock(name, value)
      onDone()
    } catch (e) {
      setProblem(
        e instanceof LockError && e.code === 'COOLDOWN'
          ? 'Too many tries. Try again later.'
          : TEXT.badCredentials,
      )
    } finally {
      setBusy(false)
    }
  }
  return (
    <form
      className={x.confirm}
      aria-label="Confirm turning off the sign-in"
      onSubmit={(e) => {
        e.preventDefault()
        void withPassword()
      }}
    >
      <p className={x.text}>Confirm it’s you to turn off the sign-in at start.</p>
      <label className={x.label} htmlFor="cx-settings-password">
        Password
      </label>
      <input
        ref={pw}
        id="cx-settings-password"
        className={x.input}
        type="password"
        autoComplete="current-password"
        disabled={busy}
      />
      <p className={x.problem} role="alert">
        {problem}
      </p>
      <div className={x.actions}>
        <button type="submit" className={page.button} disabled={busy}>
          Turn off
        </button>
        {touch ? (
          <button
            type="button"
            className={x.ghost}
            onClick={() => {
              void touchId('turn off the sign-in at start').then((r) => {
                if (r.ok) onDone()
                else if (r.code === 'NO_MATCH') setProblem(TEXT.touchNoMatch)
              })
            }}
          >
            Use Touch ID
          </button>
        ) : null}
        <button type="button" className={x.ghost} onClick={onCancel}>
          Cancel
        </button>
      </div>
    </form>
  )
}

export function SecurityPart(): ReactElement {
  const lock = useLock((st) => st.lock)
  const [confirming, setConfirming] = useState(false)
  const { save, error } = useSave()
  useEffect(() => {
    void useLock.getState().refresh()
  }, [])
  if (lock === null) return <Unavailable />
  const strict = lock.strict
  const touchAvailable = lock.touch_id_available
  const touchOn = lock.profile?.touch_id === true
  return (
    <>
      <section className={s.section} aria-label="Sign-in">
        <div className={s.sectionHead}>
          <h2 className="label">Sign-in</h2>
          <span className={s.note}>{strict ? 'Strict mode' : 'Standard mode'} · stays on this Mac</span>
        </div>
        <div className={x.rows}>
          <Toggle
            label="Ask to sign in at start"
            checked={lock.login_at_start || strict}
            disabled={strict || confirming}
            {...(strict ? { hint: 'Strict mode always asks to sign in.' } : {})}
            onChange={(v) => {
              if (v) void save({ login_at_start: true })
              else setConfirming(true)
            }}
          />
          {confirming ? (
            <ConfirmOff
              lock={lock}
              onCancel={() => {
                setConfirming(false)
              }}
              onDone={() => {
                setConfirming(false)
                void save({ login_at_start: false })
              }}
            />
          ) : null}
          <Toggle
            label="Use Touch ID"
            checked={touchAvailable && touchOn}
            disabled={!touchAvailable}
            {...(touchAvailable ? {} : { hint: 'This Mac has no Touch ID sensor.' })}
            onChange={(v) => {
              void save({ touch_id: v }).then((saved) => {
                // switched on: set Touch ID up now, while the record is open (docs/api/lock.md)
                if (saved && v && hasShell()) void touchId('set up Touch ID for your cortex')
              })
            }}
          />
          <Toggle
            label="Ask for Touch ID when the window opens"
            checked={touchAvailable && touchOn && lock.touch_id_auto_prompt}
            disabled={!touchAvailable || !touchOn}
            onChange={(v) => {
              void save({ touch_id_auto_prompt: v })
            }}
          />
        </div>
        {strict ? (
          <p className={s.quiet}>
            Strict mode: new fingerprints need your password once, and only the recovery key resets a
            forgotten password.
          </p>
        ) : null}
      </section>
      <section className={s.section} aria-label="At start">
        <div className={s.sectionHead}>
          <h2 className="label">At start</h2>
          <span className={s.note}>start.film · Calm, Off and Reduce motion apply as well</span>
        </div>
        <div className={x.segRow}>
          <span>Start film</span>
          <div className={x.seg} role="radiogroup" aria-label="Start film">
            {FILM.map(([v, label]) => (
              <button
                key={v}
                type="button"
                role="radio"
                aria-checked={lock.start_film === v}
                tabIndex={lock.start_film === v ? 0 : -1}
                onClick={() => {
                  void save({ start_film: v })
                }}
                onKeyDown={(e) => {
                  const i = FILM.findIndex(([f]) => f === lock.start_film)
                  const step =
                    e.key === 'ArrowRight' || e.key === 'ArrowDown'
                      ? 1
                      : e.key === 'ArrowLeft' || e.key === 'ArrowUp'
                        ? -1
                        : 0
                  if (step === 0) return
                  e.preventDefault()
                  const next = FILM[(i + step + FILM.length) % FILM.length]
                  if (next !== undefined) void save({ start_film: next[0] })
                }}
              >
                {label}
              </button>
            ))}
          </div>
        </div>
        <p className={s.quiet}>
          Full: code draws the brain, then the sign-in. Short: the drawing in 1.2 s. Off: the brain fades in
          and the sign-in stands at once.
        </p>
      </section>
      {error === null ? null : (
        <p className={x.problem} role="alert">
          {error}
        </p>
      )}
    </>
  )
}

export function ProfilePart(): ReactElement {
  const lock = useLock((st) => st.lock)
  const [name, setName] = useState<string | null>(null)
  const [saved, setSaved] = useState(false)
  const { save, error, setError } = useSave()
  useEffect(() => {
    void useLock.getState().refresh()
  }, [])
  if (lock === null || lock.profile === null) return <Unavailable />
  const current = lock.profile.display_name
  const value = name ?? current
  const submit = async (): Promise<void> => {
    const v = value.trim()
    if (v === '') {
      setError('Choose a name to be welcomed with.')
      return
    }
    if (v.length > 40) {
      setError('Use at most 40 characters.')
      return
    }
    if (await save({ display_name: v })) {
      setName(null)
      setSaved(true)
    }
  }
  return (
    <section className={s.section} aria-label="Profile">
      <div className={s.sectionHead}>
        <h2 className="label">Profile</h2>
        <span className={s.note}>profile.json · no account, no server</span>
      </div>
      <dl className={x.facts}>
        <dt>Username</dt>
        <dd className={x.mono}>{lock.profile.username}</dd>
        <dt>Created</dt>
        <dd className={x.mono}>{new Date(lock.profile.created_at).toISOString().slice(0, 10)}</dd>
      </dl>
      <form
        className={x.nameForm}
        onSubmit={(e) => {
          e.preventDefault()
          void submit()
        }}
      >
        <label className={x.label} htmlFor="cx-display-name">
          Display name
        </label>
        <div className={x.nameRow}>
          <input
            id="cx-display-name"
            className={x.input}
            value={value}
            placeholder={defaultDisplayName(lock.profile.username)}
            spellCheck={false}
            onChange={(e) => {
              setName(e.target.value)
              setSaved(false)
            }}
          />
          <button type="submit" className={page.button} disabled={value.trim() === current}>
            Save
          </button>
        </div>
        <p className={x.help}>
          {saved ? 'Saved. ' : ''}The start writes “Welcome, {value.trim() === '' ? current : value.trim()}”.
        </p>
        {error === null ? null : (
          <p className={x.problem} role="alert">
            {error}
          </p>
        )}
      </form>
    </section>
  )
}
