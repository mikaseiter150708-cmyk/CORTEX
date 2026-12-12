// State of Learn → Cards (spec/15 A3–A6): the decks with today's counts, the review session (card,
// flipped, timing, the last answer for U), the proposals made from the record, the statistics and the
// browser. Every change goes to the service and the numbers come back from it. Nothing of the record is
// asked for before the sign-in (spec 21, `recordOpen`).
import { create } from 'zustand'
import { recordOpen } from '../boot/flow'
import { ApiError } from '../lib/api'
import {
  learnApi,
  type Counts,
  type Decks,
  type Proposal,
  type Rendered,
  type SearchRow,
  type Stats,
} from './api'

const message = (e: unknown): string => (e instanceof ApiError ? e.message : 'Something went wrong.')

export type CardsView = 'decks' | 'browse' | 'stats' | 'settings'

interface Session {
  deck: string
  deckName: string
  cram: boolean
  card: Rendered | null
  counts: Counts | null
  flipped: boolean
  shownAt: number
  done: number
  /** Something the screen says once (leech suggestion, "Undone"). */
  note: string | null
  /** Rating of the last answer (drives the light pulse on Good/Easy). */
  pulse: number
}

interface CardsState {
  view: CardsView
  decks: Decks | null
  proposals: Proposal[]
  stats: Stats | null
  period: number
  results: SearchRow[]
  total: number
  /** Every accepted card, whatever the search. */
  all: number
  query: string
  loading: boolean
  error: string | null
  session: Session | null
  setView: (v: CardsView) => void
  load: () => Promise<void>
  loadProposals: () => Promise<void>
  loadStats: (period?: number) => Promise<void>
  search: (q: string) => Promise<void>
  start: (deck: string, name: string, cram?: boolean) => Promise<void>
  flip: () => void
  rate: (rating: 1 | 2 | 3 | 4) => Promise<void>
  undo: () => Promise<void>
  act: (action: 'bury' | 'suspend' | 'flag') => Promise<void>
  edit: (fields: string[]) => Promise<void>
  end: () => void
  propose: (id: string, action: 'accept' | 'reject' | 'merge') => Promise<void>
}

let asked = 0

export const useCards = create<CardsState>((set, get) => {
  const next = async (s: Session, note: string | null = null, pulse = 0): Promise<void> => {
    try {
      const r = await learnApi.study(s.deck, s.cram)
      set({
        session: {
          ...s,
          card: r.card,
          counts: r.counts,
          flipped: false,
          shownAt: performance.now(),
          note,
          pulse,
        },
      })
    } catch (e) {
      set({ error: message(e) })
    }
  }
  return {
    view: 'decks',
    decks: null,
    proposals: [],
    stats: null,
    period: 30,
    results: [],
    total: 0,
    all: 0,
    query: '',
    loading: true,
    error: null,
    session: null,
    setView: (v) => {
      set({ view: v })
      if (v === 'stats') void get().loadStats()
      if (v === 'browse') void get().search(get().query)
    },
    load: async () => {
      if (!recordOpen()) return
      const mine = ++asked
      try {
        const decks = await learnApi.decks()
        if (mine === asked) set({ decks, loading: false, error: null })
      } catch (e) {
        if (mine === asked) set({ loading: false, error: message(e) })
      }
    },
    loadProposals: async () => {
      if (!recordOpen()) return
      try {
        set({ proposals: (await learnApi.proposals()).proposals })
      } catch (e) {
        set({ error: message(e) })
      }
    },
    loadStats: async (period) => {
      if (!recordOpen()) return
      const p = period ?? get().period
      try {
        set({ stats: await learnApi.stats(p), period: p })
      } catch (e) {
        set({ error: message(e) })
      }
    },
    search: async (q) => {
      if (!recordOpen()) return
      set({ query: q })
      try {
        const r = await learnApi.search(q)
        if (get().query === q) set({ results: r.cards, total: r.total, all: r.all ?? r.total, error: null })
      } catch (e) {
        set({ error: message(e) })
      }
    },
    start: async (deck, name, cram = false) => {
      if (!recordOpen()) return
      const s: Session = {
        deck,
        deckName: name,
        cram,
        card: null,
        counts: null,
        flipped: false,
        shownAt: 0,
        done: 0,
        note: null,
        pulse: 0,
      }
      set({ session: s })
      await next(s)
    },
    flip: () => {
      const s = get().session
      if (s?.card === null || s === null || s.flipped) return
      set({ session: { ...s, flipped: true } })
    },
    rate: async (rating) => {
      const s = get().session
      if (s?.card == null || !s.flipped) return
      const ms = Math.round(performance.now() - s.shownAt)
      try {
        const a = await learnApi.answer(s.card.card_id, rating, Math.min(ms, 60_000), s.cram)
        await next({ ...s, done: s.done + 1 }, a.suggestion, rating)
      } catch (e) {
        set({ error: message(e) })
      }
    },
    undo: async () => {
      const s = get().session
      if (s === null) return
      try {
        const r = await learnApi.undo()
        if (r.card === null) {
          set({ session: { ...s, note: 'Nothing to undo.' } })
          return
        }
        // the undone card comes back first: show it again
        const card = await learnApi.study(s.deck, s.cram)
        const rendered = card.card?.card_id === r.card ? card.card : null
        set({
          session: {
            ...s,
            card: rendered ?? card.card,
            counts: card.counts,
            flipped: false,
            shownAt: performance.now(),
            done: Math.max(0, s.done - 1),
            note: 'Last rating undone.',
            pulse: 0,
          },
        })
      } catch (e) {
        set({ error: message(e) })
      }
    },
    act: async (action) => {
      const s = get().session
      if (s?.card == null) return
      try {
        if (action === 'flag')
          await learnApi.cardAction(s.card.card_id, 'flag', { flag: s.card.flag > 0 ? 0 : 1 })
        else await learnApi.cardAction(s.card.card_id, action)
        if (action === 'flag') {
          set({ session: { ...s, card: { ...s.card, flag: s.card.flag > 0 ? 0 : 1 } } })
          return
        }
        await next(s, action === 'bury' ? 'Buried until tomorrow.' : 'Suspended.')
      } catch (e) {
        set({ error: message(e) })
      }
    },
    edit: async (fields) => {
      const s = get().session
      if (s?.card == null) return
      try {
        await learnApi.updateNote(s.card.note_id, fields)
        const r = await learnApi.study(s.deck, s.cram)
        set({ session: { ...s, card: r.card, flipped: s.flipped, note: 'Card saved.' } })
      } catch (e) {
        set({ error: message(e) })
      }
    },
    end: () => {
      set({ session: null })
      void get().load()
    },
    propose: async (id, action) => {
      try {
        await learnApi.propose(id, action)
      } catch (e) {
        set({ error: message(e) })
      }
      await Promise.all([get().loadProposals(), get().load()])
    },
  }
})

declare global {
  interface Window {
    /** Screenshots and the demo film (scripts/learn_demo.mjs) drive Learn through its store. */
    __cortexLearn?: { store: typeof useCards }
  }
}
if (typeof window !== 'undefined') window.__cortexLearn = { store: useCards }
