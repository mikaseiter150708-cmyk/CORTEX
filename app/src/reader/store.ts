// State of Files → Reader and Review → Daily Review (02 §8, 08 §5.24): the library, the article on the
// reading column, the highlight in focus and its margin note, CONNECTED for the paragraph in view, and
// today's review. Every word comes from `/api/reader`; a page is loaded only on the person's Save.
import { ZodError, z } from 'zod'
import { create } from 'zustand'
import { whenRecordOpen } from '../boot/flow'
import { ApiError, getJson, sendJson } from '../lib/api'
import {
  ArticleOne,
  ConnectedList,
  HighlightOne,
  ItemOne,
  Items,
  SessionOne,
  isAddress,
  type Article,
  type Connected,
  type Item,
  type Session,
} from './model'

const why = (e: unknown): string =>
  e instanceof ApiError
    ? e.message
    : e instanceof ZodError
      ? 'The service answered in a form this page does not know.'
      : 'Something went wrong.'

const enc = encodeURIComponent

interface ReaderState {
  items: Item[]
  article: Article | null
  saving: boolean
  error: string | null
  notice: string | null
  active: string | null
  noting: string | null
  inView: string | null
  connected: Record<string, Connected[]>
  review: Session | null
  load: () => Promise<void>
  save: (input: string) => Promise<void>
  open: (id: string) => Promise<void>
  highlight: (paragraph: string, start: number, end: number) => Promise<void>
  setActive: (id: string | null) => void
  startNote: (id: string | null) => void
  note: (id: string, text: string) => Promise<void>
  see: (paragraph: string) => Promise<void>
  progress: (progress: number, position: number) => Promise<void>
  loadReview: () => Promise<void>
  act: (id: string, action: 'keep' | 'less' | 'card' | 'done') => Promise<void>
}

export const useReader = create<ReaderState>((set, get) => ({
  items: [],
  article: null,
  saving: false,
  error: null,
  notice: null,
  active: null,
  noting: null,
  inView: null,
  connected: {},
  review: null,
  load: async () => {
    await whenRecordOpen()
    try {
      const v = await getJson(Items, '/api/reader')
      set({ items: v.items, error: null })
      const first = v.items[0]
      if (get().article === null && first !== undefined) await get().open(first.id)
    } catch (e) {
      set({ error: why(e) })
    }
  },
  save: async (input) => {
    const t = input.trim()
    if (t === '') return
    set({ saving: true, error: null, notice: null })
    try {
      const body = isAddress(t) ? { url: t } : { text: t }
      const v = await sendJson(ItemOne, '/api/reader/save', body)
      set({ items: (await getJson(Items, '/api/reader')).items, notice: `Saved “${v.item.title}”.` })
      await get().open(v.item.id)
    } catch (e) {
      set({ error: why(e) })
    } finally {
      set({ saving: false })
    }
  },
  open: async (id) => {
    try {
      const v = await getJson(ArticleOne, `/api/reader/${enc(id)}`)
      set({ article: v.article, active: null, noting: null, inView: null })
    } catch (e) {
      set({ error: why(e) })
    }
  },
  highlight: async (paragraph, start, end) => {
    const a = get().article
    if (a === null) return
    try {
      const h = await sendJson(HighlightOne, `/api/reader/${enc(a.item.id)}/highlights`, {
        paragraph,
        start,
        end,
      })
      const v = await getJson(ArticleOne, `/api/reader/${enc(a.item.id)}`)
      set({
        article: v.article,
        active: h.highlight.id,
        notice: 'Highlighted. Press N to add a note in the margin.',
      })
      set({ items: get().items.map((i) => (i.id === a.item.id ? v.article.item : i)) })
    } catch (e) {
      set({ error: why(e) })
    }
  },
  setActive: (id) => {
    set({ active: id })
  },
  startNote: (id) => {
    set({ noting: id })
  },
  note: async (id, text) => {
    const a = get().article
    if (a === null || text.trim() === '') return
    try {
      await sendJson(HighlightOne, `/api/reader/highlights/${enc(id)}/note`, { text })
      const v = await getJson(ArticleOne, `/api/reader/${enc(a.item.id)}`)
      set({ article: v.article, noting: null })
    } catch (e) {
      set({ error: why(e) })
    }
  },
  see: async (paragraph) => {
    if (get().inView === paragraph) return
    set({ inView: paragraph })
    if (get().connected[paragraph] !== undefined) return
    try {
      const v = await getJson(ConnectedList, `/api/reader/connected/${enc(paragraph)}`)
      set({ connected: { ...get().connected, [paragraph]: v.connected } })
    } catch {
      // CONNECTED stays empty for this paragraph
    }
  },
  progress: async (progress, position) => {
    const a = get().article
    if (a === null) return
    try {
      await sendJson(z.unknown(), `/api/reader/${enc(a.item.id)}/progress`, { progress, position })
    } catch {
      // the position is a convenience; the next scroll tries again
    }
  },
  loadReview: async () => {
    await whenRecordOpen()
    try {
      set({ review: (await getJson(SessionOne, '/api/reader/review')).review, error: null })
    } catch (e) {
      set({ error: why(e) })
    }
  },
  act: async (id, action) => {
    try {
      await sendJson(z.unknown(), `/api/reader/review/${enc(id)}`, { action })
      set({
        notice:
          action === 'card'
            ? 'A cloze card is in Learn now; it comes back when it is due.'
            : action === 'keep'
              ? 'Kept: it comes back a little more often.'
              : action === 'less'
                ? 'It comes back less often.'
                : null,
      })
      set({ review: (await getJson(SessionOne, '/api/reader/review')).review })
    } catch (e) {
      set({ error: why(e) })
    }
  },
}))
