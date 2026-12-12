// State of Lab → Studio (02 §6, 08 §5.22): the selection and what it resolves to, the estimate of each
// tile, the run in progress (estimate → confirm → run, 02 §2.2), the outputs and the one on view.
// Every word comes from the service (`/api/studio/*`), after the sign-in (21 §0.2).
import { ZodError, z } from 'zod'
import { create } from 'zustand'
import { whenRecordOpen } from '../boot/flow'
import { ApiError, getJson, sendJson } from '../lib/api'
import type { Footnote } from '../notebooks/model'
import { Spaces } from '../spaces/model'
import {
  EstimateOne,
  List,
  OutputOne,
  Resolved,
  ready,
  type Estimate,
  type FormatInfo,
  type Output,
  type Resolved as ResolvedT,
  type Selection,
  type Summary,
} from './model'

const why = (e: unknown): string =>
  e instanceof ApiError
    ? e.message
    : e instanceof ZodError
      ? 'The service answered in a form this page does not know.'
      : 'Something went wrong.'

const enc = encodeURIComponent

/** The wire form of the page's selection (02 §2.1). */
export function wire(sel: Selection): Record<string, string> {
  if (sel.kind === 'search') return { kind: 'search', query: sel.query.trim() }
  if (sel.kind === 'space') return { kind: 'space', spaceId: sel.spaceId }
  return { kind: 'period', from: `${sel.from}T00:00:00Z`, to: `${sel.to}T00:00:00Z` }
}

export const QuizGrade = z.object({
  result: z.object({
    id: z.string(),
    score: z.number(),
    total: z.number(),
    summary: z.string(),
    results: z.array(
      z.object({
        i: z.number(),
        given: z.string(),
        answered: z.boolean().optional(),
        correct: z.boolean(),
        expected: z.string(),
        source: z.unknown(),
      }),
    ),
  }),
})
export type QuizGrade = z.infer<typeof QuizGrade>['result']

interface StudioState {
  selection: Selection
  resolved: ResolvedT | null
  spaces: { id: string; name: string }[]
  formats: FormatInfo[]
  estimates: Record<string, Estimate>
  options: Record<string, Record<string, unknown>>
  /** the tile asking for its yes (02 §2.2) */
  confirming: string | null
  running: string | null
  outputs: Summary[]
  current: Output | null
  evidence: Footnote | null
  quiz: QuizGrade | null
  error: string | null
  notice: string | null
  setSelection: (s: Selection) => void
  setOption: (format: string, key: string, value: unknown) => void
  load: () => Promise<void>
  resolve: () => Promise<void>
  ask: (format: string) => Promise<void>
  cancel: () => void
  run: (format: string) => Promise<void>
  open: (id: string) => Promise<void>
  close: () => void
  remove: (id: string) => Promise<void>
  proof: () => Promise<void>
  toNotebook: () => Promise<string | null>
  /** Without a model: hand the selection to Notebooks (through a timeline, which needs no model) so
   *  this Mac's own voice reads it aloud there. The notebook's id, or null. */
  readAloud: () => Promise<string | null>
  grade: (answers: string[]) => Promise<void>
  setEvidence: (f: Footnote | null) => void
}

export const DEFAULT_OPTIONS: Record<string, Record<string, unknown>> = {
  report: { length: '1 page' },
  outline: { slides: 10 },
  audio: { minutes: 8, voices: 'one' },
  quiz: { count: 10 },
  cards: { count: 20 },
  mindmap: {},
  timeline: {},
}

let resolveSeq = 0

export const useStudio = create<StudioState>((set, get) => ({
  selection: { kind: 'search', query: '' },
  resolved: null,
  spaces: [],
  formats: [],
  estimates: {},
  options: DEFAULT_OPTIONS,
  confirming: null,
  running: null,
  outputs: [],
  current: null,
  evidence: null,
  quiz: null,
  error: null,
  notice: null,
  setSelection: (s) => {
    set({ selection: s, estimates: {}, confirming: null })
  },
  setOption: (format, key, value) => {
    const o = get().options
    set({ options: { ...o, [format]: { ...o[format], [key]: value } }, confirming: null })
  },
  load: async () => {
    await whenRecordOpen()
    try {
      const v = await getJson(List, '/api/studio')
      set({ outputs: v.outputs, formats: v.formats, error: null })
    } catch (e) {
      set({ error: why(e) })
    }
    try {
      const sp = await getJson(Spaces, '/api/spaces')
      set({ spaces: sp.spaces.map((x) => ({ id: x.id, name: x.name })) })
    } catch {
      // the space picker stays empty: search and period still work
    }
  },
  resolve: async () => {
    const sel = get().selection
    if (!ready(sel)) {
      set({ resolved: null, estimates: {} })
      return
    }
    const seq = ++resolveSeq
    try {
      const r = await sendJson(Resolved, '/api/studio/resolve', { selection: wire(sel) })
      if (seq !== resolveSeq) return
      set({ resolved: r, error: null })
      // every tile's estimate (02 §2.2), quietly
      const est: Record<string, Estimate> = {}
      for (const f of ['report', 'outline', 'audio', 'mindmap', 'cards', 'quiz', 'timeline']) {
        try {
          const e = await sendJson(EstimateOne, '/api/studio/estimate', {
            format: f,
            selection: wire(sel),
            options: get().options[f] ?? {},
          })
          est[f] = e.estimate
        } catch {
          // a tile without its estimate still runs and says why it cannot
        }
      }
      if (seq === resolveSeq) set({ estimates: est })
    } catch (e) {
      if (seq === resolveSeq) set({ resolved: null, error: why(e) })
    }
  },
  ask: async (format) => {
    const est = get().estimates[format]
    if (est?.needs_model != null) {
      set({ notice: est.needs_model, confirming: null })
      return
    }
    set({ confirming: format, notice: null })
    await Promise.resolve()
  },
  cancel: () => {
    set({ confirming: null })
  },
  run: async (format) => {
    const sel = get().selection
    if (!ready(sel)) return
    set({ running: format, confirming: null, error: null, notice: null, quiz: null })
    try {
      const o = await sendJson(OutputOne, '/api/studio', {
        format,
        selection: wire(sel),
        options: get().options[format] ?? {},
      })
      set({ current: o.output })
      const v = await getJson(List, '/api/studio')
      set({ outputs: v.outputs })
    } catch (e) {
      set({ error: why(e) })
    } finally {
      set({ running: null })
    }
  },
  open: async (id) => {
    try {
      const o = await getJson(OutputOne, `/api/studio/${enc(id)}`)
      set({ current: o.output, quiz: null, evidence: null, notice: null })
    } catch (e) {
      set({ error: why(e) })
    }
  },
  close: () => {
    set({ current: null, quiz: null, evidence: null })
  },
  remove: async (id) => {
    try {
      await sendJson(z.unknown(), `/api/studio/${enc(id)}`, {}, 'DELETE')
      const v = await getJson(List, '/api/studio')
      set({ outputs: v.outputs, current: get().current?.id === id ? null : get().current })
    } catch (e) {
      set({ error: why(e) })
    }
  },
  proof: async () => {
    const c = get().current
    if (c === null) return
    try {
      const o = await sendJson(OutputOne, `/api/studio/${enc(c.id)}/proof`, {})
      set({ current: o.output, notice: 'Sealed as an entry. Its fingerprint is in the footer.' })
    } catch (e) {
      set({ error: why(e) })
    }
  },
  readAloud: async () => {
    if (get().current === null) await get().run('timeline')
    if (get().current === null) return null
    return get().toNotebook()
  },
  toNotebook: async () => {
    const c = get().current
    if (c === null) return null
    try {
      const v = await sendJson(
        z.object({ notebook: z.object({ id: z.string() }) }),
        `/api/studio/${enc(c.id)}/notebook`,
        {},
      )
      return v.notebook.id
    } catch (e) {
      set({ error: why(e) })
      return null
    }
  },
  grade: async (answers) => {
    const c = get().current
    if (c === null) return
    try {
      const v = await sendJson(QuizGrade, `/api/studio/${enc(c.id)}/grade`, { answers })
      set({ quiz: v.result })
    } catch (e) {
      set({ error: why(e) })
    }
  },
  setEvidence: (f) => {
    set({ evidence: f })
  },
}))
