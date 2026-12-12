// State of Lab → Research (02 §7, 08 §5.23): the question, depth and web choice, the preview of what
// would leave the Mac, the run on view and the earlier runs. Every word comes from `/api/research`.
import { ZodError, z } from 'zod'
import { create } from 'zustand'
import { whenRecordOpen } from '../boot/flow'
import { ApiError, getJson, sendJson } from '../lib/api'
import { PreviewOne, RunList, RunOne, type Preview, type Run, type RunRow } from './model'

const why = (e: unknown): string =>
  e instanceof ApiError
    ? e.message
    : e instanceof ZodError
      ? 'The service answered in a form this page does not know.'
      : 'Something went wrong.'

const enc = encodeURIComponent

interface ResearchState {
  question: string
  depth: 'quick' | 'deep'
  web: boolean
  preview: Preview | null
  running: boolean
  run: Run | null
  runs: RunRow[]
  error: string | null
  notice: string | null
  /** own source or web source in the side panel */
  focus: { kind: 'own'; id: string } | { kind: 'web'; n: number } | null
  setQuestion: (q: string) => void
  setDepth: (d: 'quick' | 'deep') => void
  setWeb: (w: boolean) => void
  load: () => Promise<void>
  doPreview: () => Promise<void>
  ask: () => Promise<void>
  open: (id: string) => Promise<void>
  saveNote: () => Promise<void>
  keep: (n: number) => Promise<void>
  setFocus: (f: ResearchState['focus']) => void
}

let previewSeq = 0

export const useResearch = create<ResearchState>((set, get) => ({
  question: '',
  depth: 'quick',
  web: true,
  preview: null,
  running: false,
  run: null,
  runs: [],
  error: null,
  notice: null,
  focus: null,
  setQuestion: (q) => {
    set({ question: q })
  },
  setDepth: (d) => {
    set({ depth: d })
  },
  setWeb: (w) => {
    set({ web: w })
  },
  load: async () => {
    await whenRecordOpen()
    try {
      set({ runs: (await getJson(RunList, '/api/research')).runs })
    } catch (e) {
      set({ error: why(e) })
    }
  },
  doPreview: async () => {
    const q = get().question.trim()
    if (q.length < 3) {
      set({ preview: null })
      return
    }
    const seq = ++previewSeq
    try {
      const p = await sendJson(PreviewOne, '/api/research/preview', { question: q })
      if (seq === previewSeq) set({ preview: p.preview })
    } catch {
      if (seq === previewSeq) set({ preview: null })
    }
  },
  ask: async () => {
    const q = get().question.trim()
    if (q.length < 3 || get().running) return
    set({ running: true, error: null, notice: null, focus: null })
    try {
      const r = await sendJson(RunOne, '/api/research', { question: q, depth: get().depth, web: get().web })
      set({ run: r.run })
      set({ runs: (await getJson(RunList, '/api/research')).runs })
    } catch (e) {
      set({ error: why(e) })
    } finally {
      set({ running: false })
    }
  },
  open: async (id) => {
    try {
      const r = await getJson(RunOne, `/api/research/${enc(id)}`)
      set({ run: r.run, question: r.run.answer.question, focus: null })
    } catch (e) {
      set({ error: why(e) })
    }
  },
  saveNote: async () => {
    const r = get().run
    if (r === null) return
    try {
      const v = await sendJson(z.object({ note_id: z.string() }), `/api/research/${enc(r.id)}/note`, {})
      set({
        run: { ...r, note_id: v.note_id },
        notice: 'Saved as a note (written by CORTEX, with its sources).',
      })
    } catch (e) {
      set({ error: why(e) })
    }
  },
  keep: async (n) => {
    const r = get().run
    if (r === null) return
    try {
      await sendJson(z.object({ item_id: z.string() }), `/api/research/${enc(r.id)}/reader`, { n })
      set({ notice: `Page W${String(n)} is in the Reader now; it stays beyond the 30 days.` })
    } catch (e) {
      set({ error: why(e) })
    }
  },
  setFocus: (f) => {
    set({ focus: f })
  },
}))
