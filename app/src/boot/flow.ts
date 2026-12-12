// The start of the app (spec/21_startfilm_anmeldung.md): one small store that the film (canvas), the
// sign-in window (DOM) and the app read and move forward. It holds no secret: passwords never pass
// through here, only the outcome of a sign-in. Contract between `startfilm.ts` (film, acts A–E),
// `LoginPanel.tsx` (sign-in) and the rest of the page.
import { create } from 'zustand'

/** Where the start is. The order of a cold start is film → signin → welcome → app (21 §1–§2). */
export type Stage =
  | 'film' //      acts A–C: code draws the template brain, it lives, sparks gather (no record data)
  | 'signin' //    the sign-in window stands (create, unlock, forgot, cool-down)
  | 'welcome' //   act D: "Welcome, {name}" writes itself; the record loads in the background
  | 'app' //       act E and after: the app as before

/** Which sign-in the window shows. */
export type SigninMode = 'unlock' | 'create' | 'forgot'

/** Why the start runs (21 §1): a cold start plays the whole film, a reopen of a locked window the short form. */
export type StartKind = 'cold' | 'locked_reopen' | 'locked_in_place' | 'first'

/** A rectangle in CSS pixels of the page (from `getBoundingClientRect`). */
export interface Rect {
  x: number
  y: number
  w: number
  h: number
}

export interface StartFlow {
  stage: Stage
  kind: StartKind
  mode: SigninMode
  /** The film was skipped (click or key during acts A–C): the window has to stand within 180 ms. */
  skipped: boolean
  /** The sign-in window's frame, published by `LoginPanel` once laid out; the film's sparks end on it. */
  panelRect: Rect | null
  /** Set by a successful sign-in; the welcome act writes it. Never a password. */
  displayName: string | null
  /** A wrong try: the film may echo it (the window shakes itself). Counts up. */
  failures: number
  /** False when the sign-in is switched off (`security.login_at_start`, 21 §5): the film runs
   *  A → B → D → E without act C; the page passes the `signin` stage on at once. */
  withWindow: boolean
  /** True once the film (`startfilm.ts`) has registered itself: it then moves `film` → `signin` and
   *  `welcome` → `app`. Without a film the page does both itself (a plain fade, as Off in 21 §7). */
  filmDriven: boolean
  setStage: (s: Stage) => void
  begin: (kind: StartKind, mode: SigninMode, opts?: { withWindow?: boolean }) => void
  skip: () => void
  setPanelRect: (r: Rect | null) => void
  signedIn: (displayName: string) => void
  failed: () => void
}

export const useStartFlow = create<StartFlow>((set) => ({
  stage: 'app',
  kind: 'cold',
  mode: 'unlock',
  skipped: false,
  panelRect: null,
  displayName: null,
  failures: 0,
  withWindow: true,
  filmDriven: false,
  setStage: (s) => {
    set({ stage: s })
  },
  begin: (kind, mode, opts) => {
    set({
      stage: 'film',
      kind,
      mode,
      skipped: false,
      panelRect: null,
      displayName: null,
      failures: 0,
      withWindow: opts?.withWindow ?? true,
    })
  },
  skip: () => {
    set((st) => (st.stage === 'film' ? { skipped: true, stage: 'signin' } : st))
  },
  setPanelRect: (r) => {
    set({ panelRect: r })
  },
  signedIn: (displayName) => {
    set({ displayName, stage: 'welcome' })
  },
  failed: () => {
    set((st) => ({ failures: st.failures + 1 }))
  },
}))

/**
 * The film says it drives the start. Called once at module load of `startfilm.ts` (before the app's
 * first render), so the canvas may stand behind the sign-in: it then promises template data only (21 §0.2).
 */
export function registerFilm(): void {
  useStartFlow.setState({ filmDriven: true })
}

/**
 * May the page ask the service for record data (records, search, snapshot, ledger, status counts)?
 * Only after a successful sign-in: during act D the record loads in the background (21 §2 act E), the
 * panels show from `app` on. Before that nothing of the record is requested or shown (21 §0.2).
 */
export function recordOpen(stage: Stage = useStartFlow.getState().stage): boolean {
  return stage === 'welcome' || stage === 'app'
}

/** Resolves as soon as `recordOpen()` holds (at once if it already does). */
export function whenRecordOpen(): Promise<void> {
  if (recordOpen()) return Promise.resolve()
  return new Promise((resolve) => {
    const stop = useStartFlow.subscribe((st) => {
      if (!recordOpen(st.stage)) return
      stop()
      resolve()
    })
  })
}
