// Page side of the phase-8 canvas views: what is read from the service before a layout request
// (checked with zod), the Spectrum's mode, and the overlay of the view on screen.
import { z } from 'zod'
import { create } from 'zustand'
import { fetchBinary, getJson } from '../../lib/api'
import { isLab, type LabOverlay, type LabParams } from './names'

const Item = z.object({
  ty: z.string(),
  id: z.string(),
  num: z.number().nullable(),
  at: z.number(),
  space: z.string().nullable(),
  label: z.string(),
})

export const Run = z.object({
  method: z.enum(['vectors', 'words']),
  at: z.number(),
  items: z.array(Item),
  anchors: z.array(z.number()),
  threads: z.array(
    z.object({
      a: z.number(),
      c: z.number(),
      anchor: z.number().nullable(),
      cos: z.number(),
      stage: z.enum(['band', 'near', 'graph', 'blocked', 'duplicate', 'kept']),
      score: z.number().nullable(),
      rank: z.number().nullable(),
      idea: z.string().nullable(),
    }),
  ),
  examined: z.number(),
  kept: z.number(),
  cut_pct: z.number(),
  cuts: z.object({
    band: z.number(),
    near: z.number(),
    graph: z.number(),
    blocked: z.number(),
    duplicate: z.number(),
  }),
  best: z.number().nullable(),
  shots: z.array(z.number()),
})

export const ScoreboardZ = z.object({
  demo: z.boolean(),
  runs: z.number(),
  lines: z.array(
    z.object({
      model: z.string(),
      connected: z.string(),
      points: z.array(
        z.object({
          month: z.string(),
          x: z.number(),
          wins: z.number(),
          trials: z.number(),
          share: z.number().nullable(),
        }),
      ),
      last: z.number().nullable(),
    }),
  ),
  cells: z.array(
    z.object({
      model: z.string(),
      task_kind: z.string(),
      trials: z.number(),
      score: z.number().nullable(),
      too_few: z.boolean(),
    }),
  ),
  costs: z.array(
    z.object({ task_kind: z.string(), runs: z.number(), close_minor: z.number(), check_minor: z.number() }),
  ),
  spaces: z.array(
    z.object({ space: z.string().nullable(), name: z.string(), asked: z.number(), closed: z.number() }),
  ),
})

export const Sessions = z.object({
  sessions: z.array(
    z.object({
      id: z.string(),
      title: z.string().nullable(),
      source: z.string(),
      start: z.number(),
      duration_ms: z.number(),
      events: z.number(),
      types: z.array(z.number()),
    }),
  ),
  types: z.array(z.string()),
})

export const Log = z.object({
  log: z.array(
    z.object({
      num: z.number(),
      at: z.number(),
      kind: z.number(),
      name: z.string().nullable(),
      text: z.string(),
    }),
  ),
})
export type LogLine = z.infer<typeof Log>['log'][number]

interface LabState {
  /** Spectrum: small multiples of the newest sessions instead of one big fan */
  multiples: boolean
  setMultiples: (m: boolean) => void
  /** Spectrum: the session shown big (null: the newest) */
  focus: string | null
  setFocus: (id: string | null) => void
  overlay: LabOverlay | null
  overlayForm: string
  /** the engine time the overlay arrived (its animation runs from there) */
  since: number
  setOverlay: (form: string, o: LabOverlay | null, now: number) => void
  /** Spectrum: the event log of the session shown big */
  log: LogLine[] | null
  setLog: (l: LogLine[] | null) => void
}

export const useLab = create<LabState>((set) => ({
  multiples: false,
  setMultiples: (m) => {
    set({ multiples: m })
  },
  focus: null,
  setFocus: (id) => {
    set({ focus: id })
  },
  overlay: null,
  overlayForm: '',
  since: 0,
  setOverlay: (form, o, now) => {
    set({ overlay: o, overlayForm: form, since: now })
  },
  log: null,
  setLog: (l) => {
    set({ log: l })
  },
}))

declare global {
  interface Window {
    /** the Lab views' store, for the film and screenshot scripts (scripts/p8_views.mjs) */
    __cortexLab?: typeof useLab
  }
}
if (typeof window !== 'undefined') window.__cortexLab = useLab

async function safe<T>(f: () => Promise<T>): Promise<T | null> {
  try {
    return await f()
  } catch {
    return null
  }
}

/** The parameters of a Lab view's layout request (undefined for other forms); read anew every time
 *  the view is laid out. Failed reads leave their part empty: the view then says what it has not got. */
export async function labParams(form: string): Promise<LabParams | undefined> {
  if (!isLab(form)) return undefined
  const st = useLab.getState()
  const base: LabParams = { run: null, score: null, sessions: null, events: null, multiples: st.multiples }
  if (form === 'candidates' || form === 'tree')
    return { ...base, run: await safe(() => getJson(Run, '/api/lab/run')) }
  if (form === 'scoreboard')
    return { ...base, score: await safe(() => getJson(ScoreboardZ, '/api/lab/scoreboard')) }
  const list = await safe(() => getJson(Sessions, '/api/spectrum?limit=12&min=3'))
  let sessions = list?.sessions ?? []
  if (st.focus !== null && !st.multiples) {
    const f = sessions.find((s) => s.id === st.focus)
    if (f !== undefined) sessions = [f, ...sessions.filter((s) => s !== f)]
  }
  const shown = st.multiples ? sessions : sessions.slice(0, 1)
  const events =
    shown.length === 0
      ? null
      : await safe(() =>
          fetchBinary(`/api/spectrum/events.bin?ids=${shown.map((s) => encodeURIComponent(s.id)).join(',')}`),
        )
  void loadLog(sessions[0]?.id ?? null)
  return { ...base, sessions, events }
}

/** The event log of the session shown big (14 §3: it runs below the fan, in mono). */
export async function loadLog(id: string | null): Promise<void> {
  if (id === null) {
    useLab.getState().setLog([])
    return
  }
  const l = await safe(() => getJson(Log, `/api/spectrum/log?id=${encodeURIComponent(id)}&limit=400`))
  useLab.getState().setLog(l?.log ?? [])
}
