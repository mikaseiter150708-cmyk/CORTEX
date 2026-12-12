// State of the Inbox page: the open or the decided cards, the last answer (for Undo), and the two
// numbers the sidebar shows. Every answer goes to the service; its list replaces what is shown.
import { z } from 'zod'
import { create } from 'zustand'
import { recordOpen } from '../boot/flow'
import { ApiError, getJson, sendConfirmed } from '../lib/api'
import { Inbox, Item, type Group } from './model'

const Acted = z.object({ item: Item })
const Counts = z.object({ lessons_new: z.number(), inbox_open: z.number() })

const message = (e: unknown): string => (e instanceof ApiError ? e.message : 'Something went wrong.')

interface InboxState {
  tab: 'open' | 'done'
  group: Group
  data: Inbox | null
  loading: boolean
  error: string | null
  /** Cards with an answer on its way. */
  busy: Record<string, boolean>
  /** What a card's last answer said when it failed. */
  cardError: Record<string, string>
  /** The card decided last, while its "Decided · Undo" toast shows. */
  decided: { id: string; text: string } | null
  /** The card the keyboard is on. */
  at: string | null
  /** Sidebar numbers: lessons not looked at, open cards. */
  counts: { lessons_new: number; inbox_open: number } | null
  setTab: (t: 'open' | 'done') => void
  setGroup: (g: Group) => void
  setAt: (id: string | null) => void
  load: () => Promise<void>
  loadCounts: () => Promise<void>
  answer: (id: string, action: string, value?: string) => Promise<void>
  dismiss: (id: string) => Promise<void>
  undo: (id: string) => Promise<void>
  clearDecided: () => void
}

let asked = 0

export const useInbox = create<InboxState>((set, get) => {
  const send = async (id: string, path: string, body: unknown, text: string | null): Promise<void> => {
    if (get().busy[id] === true) return
    set((st) => ({ busy: { ...st.busy, [id]: true }, cardError: { ...st.cardError, [id]: '' } }))
    try {
      const r = await sendConfirmed(Acted, `/api/inbox/${encodeURIComponent(id)}/${path}`, body)
      set({ decided: text === null ? null : { id, text: `${text}${r.item.resolution?.label ?? ''}` } })
    } catch (e) {
      set((st) => ({ cardError: { ...st.cardError, [id]: message(e) } }))
    }
    await get().load()
    set((st) => ({ busy: { ...st.busy, [id]: false } }))
  }
  return {
    tab: 'open',
    group: 'all',
    data: null,
    loading: true,
    error: null,
    busy: {},
    cardError: {},
    decided: null,
    at: null,
    counts: null,
    setTab: (t) => {
      set({ tab: t, data: null, loading: true, at: null })
      void get().load()
    },
    setGroup: (g) => {
      set({ group: g })
    },
    setAt: (id) => {
      set({ at: id })
    },
    load: async () => {
      // nothing of the record is asked for before the sign-in (spec 21)
      if (!recordOpen()) return
      const mine = ++asked
      try {
        const data = await getJson(Inbox, `/api/inbox?status=${get().tab}`)
        if (mine !== asked) return
        set((st) => ({
          data,
          loading: false,
          error: null,
          counts: { lessons_new: st.counts?.lessons_new ?? 0, inbox_open: data.counts.open },
        }))
      } catch (e) {
        if (mine === asked) set({ loading: false, error: message(e) })
      }
    },
    loadCounts: async () => {
      if (!recordOpen()) return
      try {
        set({ counts: await getJson(Counts, '/api/inbox/counts') })
      } catch {
        // the numbers are an extra: without them the sidebar shows none
      }
    },
    answer: (id, action, value) =>
      send(id, 'resolve', value === undefined ? { action } : { action, value }, 'Decided · '),
    dismiss: (id) => send(id, 'dismiss', {}, ''),
    undo: (id) => send(id, 'undo', {}, null),
    clearDecided: () => {
      set({ decided: null })
    },
  }
})
