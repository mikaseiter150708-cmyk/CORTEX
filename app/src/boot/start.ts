// The page's side of the start (spec 21 §1): ask the lock which start this is, begin the flow, and go
// back to the sign-in when the record locks while the window is open. Until the flow says `welcome` or
// `app` (`recordOpen`) the page asks the service for nothing of the record (21 §0.2).
import { useHub } from '../hub/store'
import { useLedger } from '../ledger/store'
import { openOnboarding } from '../onboarding/store'
import { isReopen } from '../lib/shellBridge'
import { useStore } from '../lib/store'
import { useStartFlow } from './flow'
import { Lock, LockError, lockApi } from './lockApi'
import { useLock } from './lockStore'
import { planStart } from './model'
import { connectShell } from './trust'

/** How long a page waits for a service that does not answer yet before it shows the app offline. */
const PATIENCE_MS = 3000
const RETRY_MS = 250

const sleep = (ms: number): Promise<void> =>
  new Promise((r) => {
    window.setTimeout(r, ms)
  })

/** `GET /api/lock`, retried while the service is starting; `undefined` when it never answered. */
async function askLock(): Promise<Lock | null | undefined> {
  const until = Date.now() + PATIENCE_MS
  for (;;) {
    try {
      return await lockApi.state()
    } catch (e) {
      const down = e instanceof LockError && (e.code === 'CORTEX_UNAVAILABLE' || e.status >= 500)
      if (!down || Date.now() >= until) return undefined
      await sleep(RETRY_MS)
    }
  }
}

/**
 * Decide the start and begin it. Resolves when the page may render: either the flow has begun (the
 * stage is `film`) or the app opens as before (`app`: no lock in the service, an unlocked reopen, or
 * no service at all — then every record route fails anyway, and a later 423 brings the sign-in back).
 */
export async function startPage(reopen = isReopen()): Promise<void> {
  // D-109: inside the app without a token, the shell waits for the service and says whether the person
  // has to trust this copy of the app with the password first
  const shellLock = Lock.safeParse(await connectShell())
  if (shellLock.success) {
    const l = shellLock.data
    useLock.getState().setLock(l)
    const first = l.profile === null
    useStartFlow.getState().begin(first ? 'first' : 'cold', first ? 'create' : 'unlock', { withWindow: true })
    return
  }
  const lock = await askLock()
  if (lock === undefined) return
  useLock.getState().setLock(lock)
  const plan = planStart(lock, reopen)
  if (!plan.film || lock === null) return
  if (plan.lockFirst) {
    try {
      useLock.getState().setLock(await lockApi.lock())
    } catch {
      // the lock answers 423 for every record route while locked; if it cannot even lock, the window
      // still asks for the sign-in and a sign-in with the right password opens the record
      useLock.getState().setLock({ ...lock, locked: true })
    }
  }
  useStartFlow.getState().begin(plan.kind, plan.mode, { withWindow: plan.withWindow })
}

/** Forget everything of the record the page holds (21 §1: a lock clears the UI state; spec 06). */
export function clearRecordState(): void {
  useStore.setState(useStore.getInitialState(), true)
  useLedger.setState(useLedger.getInitialState(), true)
  useHub.setState(useHub.getInitialState(), true)
}

/**
 * The record locked while the window is open (idle, screen lock, sleep, `⌃⌘L`): clear the page's record
 * state and return to the sign-in; the film flies the particles back into the template (21 §1).
 */
export function lockInPlace(): void {
  if (useStartFlow.getState().stage !== 'app' && useStartFlow.getState().stage !== 'welcome') return
  clearRecordState()
  useStartFlow.getState().begin('locked_in_place', 'unlock')
  void useLock.getState().refresh()
}

/** Event the shell sends (and `lib/api` on any 423 `CORTEX_LOCKED`) when the record locks. */
export const LOCKED_EVENT = 'cortex:locked'

/** Listen for a lock while the page runs; returns the function that stops listening. */
export function watchLock(): () => void {
  const on = (): void => {
    lockInPlace()
  }
  window.addEventListener(LOCKED_EVENT, on)
  return () => {
    window.removeEventListener(LOCKED_EVENT, on)
  }
}

/** The service's `lock.state` event: `{locked: true}` while the window is open returns to the sign-in. */
export function onLockEvent(data: unknown): void {
  if (typeof data === 'object' && data !== null && (data as { locked?: unknown }).locked === true)
    lockInPlace()
}

/**
 * The app has opened after a start. A first start ends in the onboarding (21 §5, 08 §5.34), unless the
 * service says it was finished before; every later start opens where the window was.
 */
export function afterStart(): void {
  if (useStartFlow.getState().kind !== 'first') return
  void openOnboarding()
}
