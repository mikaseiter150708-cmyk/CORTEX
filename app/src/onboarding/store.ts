// State of the onboarding (08 §5.34): the step, the AI mode chosen, saving and its error, and the
// canvas line "Living files are loading." while the first imports run. The sources themselves live in
// the Bring-in hub's store (hub/store.ts); this store only reads them.
import { holdForBirth, releaseBirth } from '../canvas/birthHold'
import { z } from 'zod'
import { create } from 'zustand'
import { recordOpen } from '../boot/flow'
import { runDemo } from '../canvas/signatures/demos'
import { vizIndex } from '../canvas/vizIndex'
import { useHub } from '../hub/store'
import { ApiError, getJson, sendConfirmed } from '../lib/api'
import { useNav } from '../lib/nav'
import { useStore } from '../lib/store'
import { Builtin, defaultEntry, recommended } from '../settings/builtin'
import { DEFAULT_MODE, importing, missing, shouldReload, type Mode, type Seen, type Step } from './model'

const Ok = z.unknown()
const Setting = z.object({ value: z.unknown() }).loose()

const message = (e: unknown): string => (e instanceof ApiError ? e.message : 'Something went wrong.')

interface OnboardingState {
  step: Step
  mode: Mode
  /** What `GET /api/builtin` said (null: not read, or a service without it). */
  builtin: Builtin | null
  saving: boolean
  /** What the last save answered when it failed (not a 404: that waits for Settings). */
  error: string | null
  /** The first imports run: the canvas status reads "Living files are loading." */
  living: boolean
  /** The brain read again while the first import runs: seconds after Start, entries, points shown. */
  growth: { s: number; records: number; points: number }[]
  choose: (m: Mode) => void
  back: () => void
  next: () => Promise<void>
  /** Read the built-in AI's offer; preselect it when it is recommended (spec 22 §1). */
  loadBuiltin: () => Promise<void>
  /** "Download now" (spec 22 §1, §3): the download with Touch ID, then step 3. */
  download: () => Promise<void>
  /** "Later": the built-in engine is chosen, CORTEX runs No AI until the download. */
  later: () => Promise<void>
  start: () => Promise<void>
}

const INITIAL = {
  step: 1 as Step,
  mode: DEFAULT_MODE,
  builtin: null as Builtin | null,
  saving: false,
  error: null,
  living: false,
  growth: [] as { s: number; records: number; points: number }[],
}

/** `PUT /api/settings/{key}`: null when saved or when the service does not know the key yet (404),
 *  else the sentence of what failed. */
async function put(key: string, value: unknown): Promise<string | null> {
  try {
    await sendConfirmed(Ok, `/api/settings/${key}`, { value }, 'PUT')
    return null
  } catch (e) {
    return missing(e) ? null : message(e)
  }
}

let stopWatch: (() => void) | null = null

/** Ends the "Living files are loading." line once the service reports no import job any more. */
function watchImports(): void {
  stopWatch?.()
  stopWatch = useStore.subscribe((st, before) => {
    if (st.status === before.status || st.status === null) return
    if (st.status.jobs.some((j) => j.type.startsWith('import'))) return
    useOnboarding.setState({ living: false })
    stopWatch?.()
    stopWatch = null
  })
  void useStore.getState().refreshStatus()
}

/**
 * The birth of the brain (09 §9.2) as the canvas can play it today: the `birth` signature of
 * `cortex demo birth`, over the layout on screen. Nothing happens without an engine or points.
 */
function fireBirth(): boolean {
  const e = vizIndex.engine
  const l = vizIndex.layout
  if (e === null || l === null || l.target.length === 0) return false
  runDemo('birth', e)
  // the birth starts from nothing: the held canvas shows again in its first frame
  releaseBirth()
  return true
}

/** How long the birth signature plays (demos.ts: 9.2 s); no new layout interrupts it. */
const BIRTH_MS = 9500
/** The brain is watched this long after Start at most (the acceptance: a growing brain in 5 min). */
const GROW_MS = 300_000
let growTimer = 0

function stopGrow(): void {
  window.clearTimeout(growTimer)
  growTimer = 0
}

/** Wait until a new layout landed on the canvas (or 10 s passed). */
async function landed(before: unknown): Promise<void> {
  for (let i = 0; i < 50 && vizIndex.layout === before; i++) {
    await new Promise((r) => setTimeout(r, 200))
  }
}

/**
 * The brain grows while the first import runs (08 §5.34, 09 §9.2): every 2 s the status is read; when
 * entries arrived the canvas reads the record again, and the first time there are points the birth
 * plays over them. Ends when no import runs any more and the brain was born, or after 5 minutes.
 */
function grow(): void {
  stopGrow()
  const t0 = Date.now()
  let last: Seen | null = null
  let quiet = 0
  let born = false
  const step = async (): Promise<void> => {
    await useStore.getState().refreshStatus()
    const st = useStore.getState().status
    const records = st?.counts.records ?? 0
    const busy = st?.jobs.some((j) => j.type.startsWith('import')) ?? false
    const now: Seen = { records, at: Date.now() }
    if (vizIndex.reload !== null && shouldReload(last, now, quiet)) {
      last = now
      const before = vizIndex.layout
      vizIndex.reload()
      await landed(before)
      const points = vizIndex.layout?.count ?? 0
      useOnboarding.setState((o) => ({
        growth: [...o.growth, { s: Math.round((now.at - t0) / 100) / 10, records, points }],
      }))
      if (!born && points > 0) {
        born = fireBirth()
        if (born) quiet = Date.now() + BIRTH_MS
      }
    }
    if (!born && Date.now() - t0 >= GROW_MS) {
      // nothing arrived in 5 minutes: show what stands rather than an empty canvas for ever
      releaseBirth()
    }
    if ((busy || !born) && Date.now() - t0 < GROW_MS) growTimer = window.setTimeout(() => void step(), 2000)
    else growTimer = 0
  }
  void step()
}

export const useOnboarding = create<OnboardingState>((set, get) => ({
  ...INITIAL,
  choose: (m) => {
    set({ mode: m, error: null })
  },
  back: () => {
    const s = get().step
    if (s > 1) set({ step: (s - 1) as Step, error: null })
  },
  next: async () => {
    const { step, saving } = get()
    if (saving || step === 3) return
    if (step === 1) {
      set({ step: 2, error: null })
      return
    }
    if (get().mode === 'builtin') {
      await get().download()
      return
    }
    set({ saving: true, error: null })
    const error = await put('memory.mode', get().mode)
    set(error === null ? { saving: false, step: 3 } : { saving: false, error })
  },
  loadBuiltin: async () => {
    try {
      const b = await getJson(Builtin, '/api/builtin')
      const pick = recommended(b) && get().mode === DEFAULT_MODE && get().step <= 2
      set(pick ? { builtin: b, mode: 'builtin' } : { builtin: b })
    } catch {
      set({ builtin: null })
    }
  },
  download: async () => {
    if (get().saving) return
    const e = defaultEntry(get().builtin)
    if (e === null) {
      set({ error: 'Built-in AI is not offered on this Mac.' })
      return
    }
    set({ saving: true, error: null })
    try {
      await sendConfirmed(Ok, '/api/builtin/download', { model: e.name })
      set({ saving: false, step: 3 })
    } catch (x) {
      set({ saving: false, error: message(x) })
    }
  },
  later: async () => {
    if (get().saving) return
    set({ saving: true, error: null })
    const error = (await put('memory.local_engine', 'builtin')) ?? (await put('memory.mode', 'no_ai'))
    set(error === null ? { saving: false, step: 3 } : { saving: false, error })
  },
  start: async () => {
    if (get().saving) return
    set({ saving: true, error: null })
    const error = await put('onboarding.completed_at', Date.now())
    if (error !== null) {
      set({ saving: false, error })
      return
    }
    const living = importing(useHub.getState().data?.sources ?? [])
    set({ ...INITIAL, mode: get().mode, builtin: get().builtin, living })
    // the brain is born from the record's points (09 §9.2): until then nothing of the start film's
    // template stands on the canvas (critic 7A finding 6: a full brain, then nothing, then growth)
    holdForBirth()
    useNav.getState().setPage('brain')
    // the brain grows with the first import and is born once it has points (09 §9.2)
    grow()
    if (living) watchImports()
  },
}))

/** Back to the first step, with no AI chosen (a new onboarding). */
export function resetOnboarding(): void {
  stopGrow()
  releaseBirth()
  stopWatch?.()
  stopWatch = null
  useOnboarding.setState(INITIAL)
}

/**
 * After a first start (21 §5): open the onboarding unless the service says it was finished before
 * (`onboarding.completed_at` has a value). A service without the key (404) still shows it.
 */
export async function openOnboarding(): Promise<boolean> {
  if (!recordOpen()) return false
  try {
    const r = await getJson(Setting, '/api/settings/onboarding.completed_at')
    if (r.value !== null && r.value !== undefined) return false
  } catch {
    // not known yet: the onboarding has not run
  }
  if (!recordOpen()) return false
  resetOnboarding()
  useNav.getState().setPage('onboarding')
  return true
}

declare global {
  interface Window {
    /** Test and film hook (first_run.mjs): the onboarding's state, the brain's growth. */
    __cortexOnboarding?: typeof useOnboarding
  }
}
window.__cortexOnboarding = useOnboarding
