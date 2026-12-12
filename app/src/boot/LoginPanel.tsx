// The sign-in window (spec 21 §4, §5; look of 08: black, 1-px lines, no shadow, no blur). It is real DOM
// in `--z-lock`, laid out while the film runs so the film's sparks can end on its frame (`panelRect`), and
// fades in when the film hands over (stage `signin`). Three modes: unlock, create (first start, then the
// recovery key once), forgot. Passwords and the recovery key live only in their inputs' DOM values and in
// the one request body; the inputs are cleared right after, nothing goes into a store, `localStorage`,
// a log or an error text (21 §5, test 7).
import {
  useCallback,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
  type ReactElement,
  type ReactNode,
  type RefObject,
  type SyntheticEvent,
} from 'react'
import { useViz } from '../canvas/vizStore'
import flap from '../design/splitflap.module.css'
import { useStartFlow, type SigninMode } from './flow'
import { hasShell, LockError, lockApi, ownerCheck, touchId, type Lock } from './lockApi'
import { useLock } from './lockStore'
import { trustNeeded } from './trust'
import {
  checkCreate,
  checkNewPassword,
  cooldownSpoken,
  cooldownText,
  devicePixelRect,
  displayName,
  errorText,
  fadeMs,
  FILM_HANDOVER_MS,
  mmss,
  strength,
  STRENGTH_WORD,
  TEXT,
  touchText,
  type Motion,
} from './model'
import s from './login.module.css'

function reducedMotion(): boolean {
  return (
    typeof window.matchMedia === 'function' && window.matchMedia('(prefers-reduced-motion: reduce)').matches
  )
}

/** Read a secret out of its input and empty the input at once: the value lives on only in the caller's
 *  one request (21 §5). */
function take(ref: RefObject<HTMLInputElement | null>): string {
  const el = ref.current
  if (el === null) return ''
  const v = el.value
  el.value = ''
  return v
}

function clear(...refs: RefObject<HTMLInputElement | null>[]): void {
  for (const r of refs) if (r.current !== null) r.current.value = ''
}

// ---------- parts ----------

function Wordmark(): ReactElement {
  // exactly as the website (website/styles.css `.wordmark`): "cor" 700, "tex" 400, −0.02em
  return (
    <div className={s.wordmark} aria-hidden="true" data-cx-wordmark="">
      <b>cor</b>tex
    </div>
  )
}

export function Fingerprint(): ReactElement {
  // own icon in the 12-px grid with a 1-px line (08 §2.9)
  return (
    <svg width={12} height={12} viewBox="0 0 12 12" aria-hidden="true" className={s.print}>
      <path
        d="M2.5 5.5a3.5 3.5 0 0 1 7 0M1.5 8V6.5M10.5 8.5V6.5M4 10.5V5.5a2 2 0 0 1 4 0V7M6 5.5v5M8 9v1.5"
        fill="none"
        stroke="currentColor"
        strokeWidth={1}
        strokeLinecap="square"
      />
    </svg>
  )
}

function Field({
  id,
  label,
  children,
  hint,
}: {
  id: string
  label: string
  children: ReactNode
  hint?: ReactNode
}): ReactElement {
  return (
    <div className={s.field}>
      <label className={s.label} htmlFor={id}>
        {label}
      </label>
      <div className={s.line}>{children}</div>
      {hint}
    </div>
  )
}

/** Strength as a line (21 §5): the share of the line that is white, the word beside it. */
function StrengthLine({ score, id }: { score: 0 | 1 | 2 | 3 | 4; id: string }): ReactElement {
  return (
    <div className={s.strength} id={id}>
      <span className={s.strengthTrack} aria-hidden="true">
        <span
          className={s.strengthFill}
          data-score={score}
          style={{ transform: `scaleX(${String(score / 4)})` }}
        />
      </span>
      <span className={s.strengthWord}>{STRENGTH_WORD[score]}</span>
    </div>
  )
}

function Problem({ text }: { text: string | null }): ReactElement {
  return (
    <p className={s.problem} role="alert">
      {text === null ? null : (
        <>
          <span className={s.dot} aria-hidden="true" />
          {text}
        </>
      )}
    </p>
  )
}

/**
 * The cool-down clock as a running odometer (split-flap cells of 09 §9.15): a digit that changes drops in
 * once (its cell gets a new key). Not the shared SplitFlap: that one waits for the app's boot roll, which
 * has not happened while the sign-in stands.
 */
function Odometer({ value, motion }: { value: string; motion: Motion }): ReactElement {
  return (
    <span className={`${flap.flap} ${s.odometer}`}>
      {Array.from(value).map((ch, i) =>
        ch >= '0' && ch <= '9' ? (
          <span key={`${String(i)}-${ch}`} className={`${flap.cell} ${motion === 'full' ? flap.drop : ''}`}>
            {ch}
          </span>
        ) : (
          <span key={`${String(i)}-${ch}`} className={flap.sep}>
            {ch}
          </span>
        ),
      )}
    </span>
  )
}

function Cooldown({ until, motion }: { until: number; motion: Motion }): ReactElement {
  const [now, setNow] = useState(() => Date.now())
  useEffect(() => {
    const t = window.setInterval(() => {
      setNow(Date.now())
    }, 250)
    return () => {
      window.clearInterval(t)
    }
  }, [])
  const left = until - now
  const [spoken] = useState(() => cooldownSpoken(until - Date.now()))
  return (
    <p className={s.problem} role="status">
      <span className={s.srOnly}>{spoken}</span>
      <span aria-hidden="true" data-cooldown={cooldownText(left)}>
        <span className={s.dot} />
        Too many tries. Try again in <Odometer value={mmss(left)} motion={motion} />.
      </span>
    </p>
  )
}

// ---------- the window ----------

type Step = 'form' | 'recovery' | 'owner' | 'newPassword'

export function LoginPanel(): ReactElement {
  const stage = useStartFlow((st) => st.stage)
  const flowMode = useStartFlow((st) => st.mode)
  const skipped = useStartFlow((st) => st.skipped)
  const filmDriven = useStartFlow((st) => st.filmDriven)
  const lock = useLock((st) => st.lock)
  const motion = useViz((st) => st.motion)

  const frameRef = useRef<HTMLDivElement>(null)
  const nameRef = useRef<HTMLInputElement>(null)
  const pwRef = useRef<HTMLInputElement>(null)
  const repeatRef = useRef<HTMLInputElement>(null)
  const keyRef = useRef<HTMLInputElement>(null)

  const [mode, setModeLocal] = useState<SigninMode>(flowMode)
  const [step, setStep] = useState<Step>(() =>
    flowMode === 'forgot' && lock?.strict !== true ? 'owner' : 'form',
  )
  const [username, setUsername] = useState(lock?.profile?.username ?? '')
  const [problem, setProblem] = useState<string | null>(null)
  const [note, setNote] = useState<string | null>(null)
  const [busy, setBusy] = useState(false)
  const [shake, setShake] = useState(0)
  const [asking, setAsking] = useState(false)
  const [touchGone, setTouchGone] = useState(false)
  const [until, setUntil] = useState<number | null>(() => {
    const u = lock?.cooldown_until ?? null
    return u !== null && u > Date.now() ? u : null
  })
  const [score, setScore] = useState<0 | 1 | 2 | 3 | 4>(0)
  const [useTouch, setUseTouch] = useState(lock?.touch_id_available === true && hasShell())
  // shown once after "Create", dropped with "I saved it"; never in a store
  const [recoveryKey, setRecoveryKey] = useState<string | null>(null)
  const [copied, setCopied] = useState(false)
  const autoAsked = useRef(false)

  const visible = stage === 'signin'
  const strict = lock?.strict === true
  const canTouch =
    mode === 'unlock' &&
    !touchGone &&
    hasShell() &&
    lock?.touch_id_available === true &&
    lock.profile?.touch_id === true
  // the cool-down ends by itself (the timer below sets it back to null)
  const cooling = until !== null
  const reduced = reducedMotion()

  const setMode = (m: SigninMode): void => {
    setModeLocal(m)
    useStartFlow.setState({ mode: m })
    setProblem(null)
    setScore(0)
    clear(pwRef, repeatRef, keyRef)
    setStep(m === 'forgot' && !strict ? 'owner' : 'form')
  }

  // the film's sparks end on this frame: publish it in device pixels, again on every resize (21 §6)
  useLayoutEffect(() => {
    const el = frameRef.current
    if (el === null) return undefined
    const publish = (): void => {
      const r = el.getBoundingClientRect()
      useStartFlow.getState().setPanelRect(devicePixelRect(r, window.devicePixelRatio || 1))
    }
    publish()
    const ro = typeof ResizeObserver === 'function' ? new ResizeObserver(publish) : null
    ro?.observe(el)
    window.addEventListener('resize', publish)
    return () => {
      ro?.disconnect()
      window.removeEventListener('resize', publish)
    }
  }, [mode, step])
  useEffect(
    () => () => {
      useStartFlow.getState().setPanelRect(null)
    },
    [],
  )

  // the focus lies in the password field, or in the name when none is known yet (21 §2 act C)
  useEffect(() => {
    if (!visible) return
    if (recoveryKey !== null) return
    const target =
      mode === 'unlock' && username !== ''
        ? pwRef
        : mode === 'forgot' && strict
          ? keyRef
          : nameRef.current
            ? nameRef
            : pwRef
    target.current?.focus()
    // only when the window appears or changes what it asks
  }, [visible, mode, step]) // eslint-disable-line react-hooks/exhaustive-deps

  // a wrong try: the frame shakes (±6 px, 3 swings, 240 ms) and its line flickers in --danger; Off and
  // reduced motion only flicker. The class is taken off and put back so every try plays it again.
  useEffect(() => {
    const el = frameRef.current
    if (shake === 0 || el === null) return
    const cls = reducedMotion() || useViz.getState().motion === 'off' ? s.flicker : s.shake
    el.classList.remove(s.shake, s.flicker)
    el.getBoundingClientRect() // a reflow, so the same animation starts again
    el.classList.add(cls)
  }, [shake])

  const fail = useCallback((text: string | null) => {
    setProblem(text)
    setShake((n) => n + 1)
    useStartFlow.getState().failed()
  }, [])

  const done = useCallback((l: Lock, fallbackName: string) => {
    useLock.getState().setLock(l)
    useStartFlow.getState().signedIn(displayName(l, fallbackName))
  }, [])

  const refused = useCallback(
    (e: unknown, m: SigninMode) => {
      if (e instanceof LockError && e.code === 'COOLDOWN') {
        setProblem(null)
        setUntil(e.until ?? Date.now() + 30_000)
        setShake((n) => n + 1)
        useStartFlow.getState().failed()
        return
      }
      fail(e instanceof LockError ? errorText(e.code, e.status, m) : TEXT.failed)
    },
    [fail],
  )

  // the cool-down ends by itself
  useEffect(() => {
    if (until === null) return undefined
    const t = window.setTimeout(
      () => {
        setUntil(null)
      },
      Math.max(0, until - Date.now()) + 50,
    )
    return () => {
      window.clearTimeout(t)
    }
  }, [until])

  const askTouch = useCallback(async () => {
    if (asking) return
    setAsking(true)
    setProblem(null)
    const r = await touchId()
    setAsking(false)
    if (r.ok) {
      const l = await useLock.getState().refresh()
      if (l !== null) done(l, username)
      return
    }
    if (r.code === 'NOT_AVAILABLE') {
      setTouchGone(true)
      return
    }
    const text = touchText(r.code)
    if (text !== null) fail(text)
    if (r.code === 'NEEDS_PASSWORD') pwRef.current?.focus()
  }, [asking, done, fail, username])

  // Touch ID asks once by itself when the window stands (21 §2, `security.touch_id_auto_prompt`)
  useEffect(() => {
    if (!visible || !canTouch || autoAsked.current || !lock.touch_id_auto_prompt || cooling) return
    autoAsked.current = true
    void askTouch()
  }, [visible, canTouch, lock, cooling, askTouch])

  const submitUnlock = async (): Promise<void> => {
    if (cooling) return
    const name = username.trim()
    if (name === '') {
      clear(pwRef)
      fail(TEXT.badCredentials)
      return
    }
    setBusy(true)
    try {
      const l = await lockApi.unlock(name, take(pwRef))
      done(l, name)
    } catch (e) {
      refused(e, 'unlock')
    } finally {
      clear(pwRef)
      setBusy(false)
    }
  }

  const submitCreate = async (): Promise<void> => {
    const pw = pwRef.current?.value ?? ''
    const bad = checkCreate(username, pw, repeatRef.current?.value ?? '')
    if (bad !== null) {
      clear(pwRef, repeatRef)
      setScore(0)
      fail(bad)
      return
    }
    setBusy(true)
    try {
      clear(repeatRef)
      const r = await lockApi.create(
        username.trim(),
        take(pwRef),
        useTouch && lock?.touch_id_available === true,
      )
      useLock.getState().setLock(r.lock)
      // Touch ID is set up once while the record is open (docs/api/lock.md): one finger now; if the
      // person cancels, the shell sets it up the next time the window opens, without a prompt
      if (r.lock.profile?.touch_id === true && hasShell()) await touchId('set up Touch ID for your cortex')
      setProblem(null)
      setRecoveryKey(r.recovery_key)
      setStep('recovery')
    } catch (e) {
      if (e instanceof LockError && e.status === 409) {
        void useLock.getState().refresh()
        setMode('unlock')
        setNote(TEXT.profileExists)
        return
      }
      refused(e, 'create')
    } finally {
      clear(pwRef, repeatRef)
      setScore(0)
      setBusy(false)
    }
  }

  const submitForgot = async (): Promise<void> => {
    const bad = checkNewPassword(pwRef.current?.value ?? '', repeatRef.current?.value ?? '')
    if (bad !== null) {
      clear(pwRef, repeatRef)
      setScore(0)
      fail(bad)
      return
    }
    setBusy(true)
    try {
      clear(repeatRef)
      const key = strict ? take(keyRef) : null
      const l = await lockApi.forgot(take(pwRef), key)
      if (!l.locked) {
        done(l, username)
        return
      }
      useLock.getState().setLock(l)
      setMode('unlock')
      setNote(TEXT.passwordChanged)
    } catch (e) {
      refused(e, 'forgot')
    } finally {
      clear(pwRef, repeatRef, keyRef)
      setScore(0)
      setBusy(false)
    }
  }

  const confirmOwner = async (): Promise<void> => {
    setBusy(true)
    const r = await ownerCheck()
    setBusy(false)
    if (r.ok) {
      setProblem(null)
      setStep('newPassword')
      return
    }
    if (r.code === 'NOT_AVAILABLE') fail(TEXT.ownerNeedsApp)
    else if (r.code !== 'CANCELLED') fail(TEXT.failed)
  }

  const onSubmit = (e: SyntheticEvent): void => {
    e.preventDefault()
    if (busy) return
    setNote(null)
    if (mode === 'unlock') void submitUnlock()
    else if (mode === 'create') void submitCreate()
    else if (step === 'owner') void confirmOwner()
    else void submitForgot()
  }

  // Esc does nothing here (21 §4): the sign-in cannot be left, and no listener behind it hears the key
  useEffect(() => {
    if (!visible) return undefined
    const onKey = (e: globalThis.KeyboardEvent): void => {
      if (e.key !== 'Escape') return
      e.preventDefault()
      e.stopPropagation()
    }
    window.addEventListener('keydown', onKey, true)
    return () => {
      window.removeEventListener('keydown', onKey, true)
    }
  }, [visible])

  const onStrength = (e: SyntheticEvent<HTMLInputElement>): void => {
    // the score is a number; the password itself stays in the input
    setScore(strength(e.currentTarget.value))
  }

  // the film's sparks hand over to the window: a slower, even fade in Full (they cross-fade)
  const handover = filmDriven && !skipped && motion === 'full' && !reduced && stage === 'signin'
  const fade = handover
    ? FILM_HANDOVER_MS
    : skipped
      ? Math.min(150, fadeMs(motion, reduced))
      : fadeMs(motion, reduced)
  const showClass =
    stage === 'film'
      ? s.hidden
      : stage === 'welcome'
        ? s.leaving
        : handover
          ? `${s.shown} ${s.handover}`
          : s.shown
  const title =
    recoveryKey !== null
      ? 'Your recovery key'
      : mode === 'create'
        ? 'Create your cortex'
        : mode === 'forgot'
          ? 'Reset your password'
          : null

  return (
    <div
      className={`${s.layer} ${showClass}`}
      style={{
        transitionDuration: `${String(stage === 'welcome' ? Math.min(fade, 120) : fade)}ms`,
        transitionTimingFunction: handover ? 'var(--ease-linear)' : undefined,
        ['--handover-ms' as string]: `${String(FILM_HANDOVER_MS)}ms`,
      }}
      aria-hidden={visible ? undefined : true}
      data-stage={stage}
      data-mode={recoveryKey !== null ? 'recovery' : mode}
    >
      <div className={s.column}>
        <Wordmark />
        <div
          ref={frameRef}
          className={s.frame}
          role="dialog"
          aria-modal="true"
          aria-label={title ?? 'Sign in to cortex'}
          data-shake={shake}
        >
          {title === null ? null : <h1 className={s.title}>{title}</h1>}
          {recoveryKey !== null ? (
            <Recovery
              value={recoveryKey}
              problem={problem}
              copied={copied}
              onCopy={() => {
                const copy = async (): Promise<void> => {
                  try {
                    await navigator.clipboard.writeText(recoveryKey)
                    setCopied(true)
                    window.setTimeout(() => {
                      setCopied(false)
                    }, 2000)
                  } catch {
                    setProblem('Copying did not work. Select the key and copy it.')
                  }
                }
                void copy()
              }}
              onSaved={() => {
                const l = useLock.getState().lock
                setRecoveryKey(null)
                if (l !== null) done(l, username)
              }}
            />
          ) : (
            <form className={s.form} onSubmit={onSubmit} noValidate>
              {mode === 'forgot' && step === 'owner' ? (
                <p className={s.text}>
                  Confirm that you own this Mac, then choose a new password. Your record stays as it is.
                </p>
              ) : null}
              {mode === 'unlock' && trustNeeded() ? (
                <p className={s.text} data-trust="new-app">
                  This copy of CORTEX is new to your record. Your password lets it in.
                </p>
              ) : null}
              {mode !== 'forgot' ? (
                <Field id="cx-username" label="Username">
                  <input
                    ref={nameRef}
                    id="cx-username"
                    name="username"
                    className={s.input}
                    autoComplete="username"
                    autoCapitalize="off"
                    autoCorrect="off"
                    spellCheck={false}
                    value={username}
                    disabled={busy}
                    onChange={(e) => {
                      setUsername(e.target.value)
                    }}
                  />
                </Field>
              ) : null}
              {mode === 'forgot' && strict ? (
                <Field id="cx-recovery" label="Recovery key">
                  <input
                    ref={keyRef}
                    id="cx-recovery"
                    name="recovery-key"
                    className={`${s.input} ${s.mono}`}
                    type="password"
                    autoComplete="off"
                    autoCapitalize="off"
                    autoCorrect="off"
                    spellCheck={false}
                    disabled={busy}
                  />
                </Field>
              ) : null}
              {mode === 'forgot' && step === 'owner' ? null : (
                <Field
                  id="cx-password"
                  label={mode === 'forgot' ? 'New password' : 'Password'}
                  hint={mode === 'unlock' ? undefined : <StrengthLine score={score} id="cx-strength" />}
                >
                  <input
                    ref={pwRef}
                    id="cx-password"
                    name="password"
                    className={s.input}
                    type="password"
                    autoComplete={mode === 'unlock' ? 'current-password' : 'new-password'}
                    aria-describedby={mode === 'unlock' ? undefined : 'cx-strength'}
                    disabled={busy || (mode === 'unlock' && cooling)}
                    onInput={mode === 'unlock' ? undefined : onStrength}
                  />
                </Field>
              )}
              {mode === 'unlock' || (mode === 'forgot' && step === 'owner') ? null : (
                <Field id="cx-repeat" label="Repeat password">
                  <input
                    ref={repeatRef}
                    id="cx-repeat"
                    name="repeat-password"
                    className={s.input}
                    type="password"
                    autoComplete="new-password"
                    disabled={busy}
                  />
                </Field>
              )}
              {mode === 'create' && lock?.touch_id_available === true && hasShell() ? (
                <button
                  type="button"
                  role="switch"
                  aria-checked={useTouch}
                  className={s.switchRow}
                  onClick={() => {
                    setUseTouch(!useTouch)
                  }}
                >
                  <Fingerprint />
                  <span className={s.switchLabel}>Use Touch ID</span>
                  <span className={`${s.box} ${useTouch ? s.on : ''}`} aria-hidden="true">
                    <i className={s.knob} />
                  </span>
                </button>
              ) : null}
              {cooling && mode === 'unlock' ? (
                <Cooldown key={until} until={until} motion={reduced ? 'off' : motion} />
              ) : (
                <Problem text={problem ?? note} />
              )}
              <button
                type="submit"
                className={s.primary}
                disabled={busy || (mode === 'unlock' && cooling)}
                aria-busy={busy || undefined}
              >
                {busy
                  ? 'Working…'
                  : mode === 'create'
                    ? 'Create'
                    : mode === 'forgot'
                      ? step === 'owner'
                        ? 'Confirm it’s you'
                        : 'Set new password'
                      : 'Sign in'}
              </button>
              {canTouch ? (
                <button
                  type="button"
                  className={`${s.ghost} ${s.touch} ${asking ? s.asking : ''}`}
                  aria-busy={asking || undefined}
                  disabled={cooling}
                  onClick={() => {
                    void askTouch()
                  }}
                >
                  <Fingerprint />
                  Use Touch ID
                </button>
              ) : null}
            </form>
          )}
          <div className={s.foot}>
            {recoveryKey !== null || mode === 'create' || trustNeeded() ? (
              <span />
            ) : mode === 'forgot' ? (
              <button
                type="button"
                className={s.ghost}
                onClick={() => {
                  setMode('unlock')
                }}
              >
                Back to sign in
              </button>
            ) : (
              <button
                type="button"
                className={s.ghost}
                onClick={() => {
                  setMode('forgot')
                }}
              >
                Forgot password?
              </button>
            )}
            <span className={s.stays}>Stays on this Mac.</span>
          </div>
        </div>
      </div>
    </div>
  )
}

function Recovery({
  value,
  problem,
  copied,
  onCopy,
  onSaved,
}: {
  value: string
  problem: string | null
  copied: boolean
  onCopy: () => void
  onSaved: () => void
}): ReactElement {
  const saved = useRef<HTMLButtonElement>(null)
  useEffect(() => {
    saved.current?.focus()
  }, [])
  return (
    <div className={s.form}>
      <p className={s.text}>
        It opens your cortex if you forget your password. It is shown once: keep it somewhere safe, away from
        this Mac.
      </p>
      <div className={s.field}>
        <span className={s.label} id="cx-key-label">
          Recovery key
        </span>
        <output className={s.key} aria-labelledby="cx-key-label">
          {value}
        </output>
      </div>
      <Problem text={problem} />
      <button type="button" className={s.secondary} onClick={onCopy}>
        {copied ? 'Copied' : 'Copy'}
      </button>
      <button ref={saved} type="button" className={s.primary} onClick={onSaved}>
        I saved it
      </button>
    </div>
  )
}
