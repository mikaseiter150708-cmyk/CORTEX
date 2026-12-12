// State of Lab → Notebooks (15 B): the list, the open notebook with its sources, the chat turns of this
// visit, the studio output on view, and the evidence panel. Every word comes from the service
// (`/api/notebooks/*`); nothing of the record is asked for before the sign-in (21 §0.2).
import { ZodError } from 'zod'
import { create } from 'zustand'
import { whenRecordOpen } from '../boot/flow'
import { ApiError, getJson, sendConfirmed, sendJson } from '../lib/api'
import {
  BuiltinStatus,
  Candidates,
  Cards,
  ChatAnswer,
  Exported,
  Interrupted,
  NotebookOne,
  OutputOne,
  QuizResult,
  SourceGuides,
  SummaryList,
  Unit,
  type Candidate,
  type CardSuggestion,
  type Footnote,
  type Notebook,
  type Output,
  type QuizResult as QuizResultT,
  type SourceGuides as SourceGuidesT,
  type Summary,
  type Unit as UnitT,
} from './model'
import { z } from 'zod'

const why = (e: unknown): string =>
  e instanceof ApiError
    ? e.message
    : e instanceof ZodError
      ? 'The service answered in a form this page does not know.'
      : 'Something went wrong.'

/** One chat turn: the question, then the answer (null while it is asked). */
export interface Turn {
  key: number
  question: string
  answer: ChatAnswer | null
  error: string | null
  /** Asked while the audio overview was interrupted at this line. */
  atLine: number | null
}

/** What the studio pane shows. */
export type View =
  | { type: 'none' }
  | { type: 'output'; output: Output }
  | { type: 'guide'; guide: SourceGuidesT }
  | { type: 'cards'; cards: CardSuggestion[] }

/** The evidence behind a footnote chip. */
export interface Evidence {
  footnote: Footnote
  unit: UnitT | null
  error: string | null
}

interface NotebooksState {
  list: Summary[]
  current: Notebook | null
  loading: boolean
  error: string | null
  turns: Turn[]
  view: View
  busy: string | null
  evidence: Evidence | null
  candidates: Candidate[]
  quiz: QuizResultT | null
  exported: string | null
  /** The built-in model may write (D-081); `testBuild`: switched on by the test build's route. */
  ai: { onModel: boolean; testBuild: boolean }
  /** Where the spoken overview is, ms, and whether it plays. */
  pos: number
  playing: boolean
  setPos: (ms: number, playing?: boolean) => void
  /** Ask the service whether the built-in model may write now (Notebooks, Studio, Research). */
  loadAi: () => Promise<void>
  load: () => Promise<void>
  open: (id: string) => Promise<void>
  create: (title: string) => Promise<void>
  rename: (title: string) => Promise<void>
  remove: () => Promise<void>
  find: (q: string) => Promise<void>
  addSource: (id: string) => Promise<void>
  toggle: (sourceId: string, enabled: boolean) => Promise<void>
  dropSource: (sourceId: string) => Promise<void>
  ask: (question: string, atLine?: number | null) => Promise<void>
  make: (kind: string, options?: unknown) => Promise<void>
  show: (outputId: string) => Promise<void>
  close: () => void
  grade: (answers: string[]) => Promise<void>
  openEvidence: (f: Footnote) => Promise<void>
  closeEvidence: () => void
  exportFolder: () => Promise<void>
}

let turnKey = 0

const enc = encodeURIComponent

export const useNotebooks = create<NotebooksState>((set, get) => {
  const path = (rest = ''): string => `/api/notebooks/${enc(get().current?.id ?? '')}${rest}`
  const setNb = (nb: Notebook): void => {
    set({ current: nb })
  }
  return {
    list: [],
    current: null,
    loading: false,
    error: null,
    turns: [],
    view: { type: 'none' },
    busy: null,
    evidence: null,
    candidates: [],
    quiz: null,
    exported: null,
    ai: { onModel: false, testBuild: false },
    pos: 0,
    playing: false,
    setPos: (ms, playing) => {
      set(playing === undefined ? { pos: ms } : { pos: ms, playing })
    },
    loadAi: async () => {
      await whenRecordOpen()
      try {
        const b = await getJson(BuiltinStatus, '/api/builtin')
        set({ ai: { onModel: b.ask_on_model === true, testBuild: b.test_build === true } })
      } catch {
        // without an answer the pages say nothing about a model
      }
    },
    load: async () => {
      await whenRecordOpen()
      set({ loading: true, error: null })
      void get().loadAi()
      try {
        const v = await getJson(SummaryList, '/api/notebooks')
        set({ list: v.notebooks, loading: false })
        const cur = get().current
        const first = v.notebooks[0]
        if (cur === null && first !== undefined) await get().open(first.id)
      } catch (e) {
        set({ loading: false, error: why(e) })
      }
    },
    open: async (id) => {
      await whenRecordOpen()
      try {
        const v = await getJson(NotebookOne, `/api/notebooks/${enc(id)}`)
        set({
          current: v.notebook,
          turns: [],
          view: { type: 'none' },
          evidence: null,
          quiz: null,
          error: null,
        })
      } catch (e) {
        set({ error: why(e) })
      }
    },
    create: async (title) => {
      await whenRecordOpen()
      try {
        const v = await sendJson(NotebookOne, '/api/notebooks', { title })
        set({ current: v.notebook, turns: [], view: { type: 'none' }, evidence: null })
        const l = await getJson(SummaryList, '/api/notebooks')
        set({ list: l.notebooks })
      } catch (e) {
        set({ error: why(e) })
      }
    },
    rename: async (title) => {
      try {
        setNb((await sendJson(NotebookOne, path(), { title }, 'PATCH')).notebook)
        set({ list: (await getJson(SummaryList, '/api/notebooks')).notebooks })
      } catch (e) {
        set({ error: why(e) })
      }
    },
    remove: async () => {
      try {
        await sendJson(z.unknown(), path(), {}, 'DELETE')
        set({ current: null, turns: [], view: { type: 'none' } })
        await get().load()
      } catch (e) {
        set({ error: why(e) })
      }
    },
    find: async (q) => {
      try {
        const v = await getJson(Candidates, `/api/notebooks/candidates?q=${enc(q)}&limit=8`)
        set({ candidates: v.candidates })
      } catch (e) {
        set({ error: why(e) })
      }
    },
    addSource: async (id) => {
      try {
        setNb((await sendJson(NotebookOne, path('/sources'), { id })).notebook)
      } catch (e) {
        set({ error: why(e) })
      }
    },
    toggle: async (sourceId, enabled) => {
      // the switch moves at once; the service's answer settles it
      const cur = get().current
      if (cur !== null)
        set({
          current: { ...cur, sources: cur.sources.map((s) => (s.id === sourceId ? { ...s, enabled } : s)) },
        })
      try {
        setNb((await sendJson(NotebookOne, path(`/sources/${enc(sourceId)}`), { enabled }, 'PATCH')).notebook)
      } catch (e) {
        set({ error: why(e), current: cur })
      }
    },
    dropSource: async (sourceId) => {
      try {
        setNb((await sendJson(NotebookOne, path(`/sources/${enc(sourceId)}`), {}, 'DELETE')).notebook)
      } catch (e) {
        set({ error: why(e) })
      }
    },
    ask: async (question, atLine = null) => {
      const q = question.trim()
      if (q === '' || get().current === null) return
      const key = ++turnKey
      set({ turns: [...get().turns, { key, question: q, answer: null, error: null, atLine }] })
      const done = (patch: Partial<Turn>): void => {
        set({ turns: get().turns.map((t) => (t.key === key ? { ...t, ...patch } : t)) })
      }
      try {
        const v = get().view
        if (atLine !== null && v.type === 'output' && v.output.kind === 'audio') {
          const r = await sendJson(Interrupted, path(`/outputs/${enc(v.output.id)}/interrupt`), {
            line: atLine,
            question: q,
          })
          done({ answer: r.answer })
        } else done({ answer: await sendJson(ChatAnswer, path('/chat'), { question: q }) })
      } catch (e) {
        done({ error: why(e) })
      }
    },
    make: async (kind, options) => {
      set({ busy: kind, error: null, quiz: null })
      try {
        if (kind === 'guide') {
          set({ view: { type: 'guide', guide: await getJson(SourceGuides, path('/guide')) } })
        } else if (kind === 'cards') {
          set({ view: { type: 'cards', cards: (await getJson(Cards, path('/cards?max=20'))).cards } })
        } else {
          const o = await sendJson(OutputOne, path(`/studio/${enc(kind)}`), { options: options ?? null })
          set({ view: { type: 'output', output: o.output }, pos: 0, playing: false })
          const cur = get().current
          // the saved list grows by one; the chat and the output on view stay
          if (cur !== null) setNb((await getJson(NotebookOne, `/api/notebooks/${enc(cur.id)}`)).notebook)
        }
      } catch (e) {
        set({ error: why(e) })
      } finally {
        set({ busy: null })
      }
    },
    show: async (outputId) => {
      try {
        const o = await getJson(OutputOne, path(`/outputs/${enc(outputId)}`))
        set({ view: { type: 'output', output: o.output }, quiz: null, pos: 0, playing: false })
      } catch (e) {
        set({ error: why(e) })
      }
    },
    close: () => {
      set({ view: { type: 'none' }, quiz: null, playing: false })
    },
    grade: async (answers) => {
      const v = get().view
      if (v.type !== 'output') return
      try {
        set({ quiz: await sendJson(QuizResult, path(`/outputs/${enc(v.output.id)}/grade`), { answers }) })
      } catch (e) {
        set({ error: why(e) })
      }
    },
    openEvidence: async (f) => {
      set({ evidence: { footnote: f, unit: null, error: null } })
      try {
        const u = await getJson(Unit, path(`/units/${enc(f.unit_id)}`))
        if (get().evidence?.footnote === f) set({ evidence: { footnote: f, unit: u.unit, error: null } })
      } catch (e) {
        if (get().evidence?.footnote === f) set({ evidence: { footnote: f, unit: null, error: why(e) } })
      }
    },
    closeEvidence: () => {
      set({ evidence: null })
    },
    exportFolder: async () => {
      try {
        const v = await sendConfirmed(Exported, path('/export'), {})
        set({ exported: v.export.path })
      } catch (e) {
        set({ error: why(e) })
      }
    },
  }
})
