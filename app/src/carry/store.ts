// Carry over in the window (spec 25 §5): the sheet's state. The conversation is always chosen by the
// person — from the list of suggestions, a context menu or the entry open in the inspector — never
// guessed.
import { create } from 'zustand'
import * as api from './api'
import type { Block, Plan, Suggestion } from './model'

export type Step = 'closed' | 'choose' | 'preview'

interface CarryState {
  step: Step
  /** The AI the person named ("carry this over to Claude"), if any. */
  target: string | null
  /** A conversation the person pointed at (the entry in the inspector); offered first, not chosen. */
  pointed: string | null
  list: Suggestion[]
  allowCopy: boolean
  conversation: string | null
  block: Block | null
  loading: boolean
  error: string | null
  /** The first click on Copy while copying is off: the short explanation with "Turn on". */
  explain: boolean
  copied: boolean
  plan: Plan | null
  refreshed: boolean
  /** Open the list to choose from. */
  choose: (target?: string | null, pointed?: string | null) => Promise<void>
  /** Open the preview of one conversation (a context menu names it). */
  open: (conversation: string, target?: string | null) => Promise<void>
  close: () => void
  copy: () => Promise<void>
  turnOnCopy: () => Promise<void>
  askRefresh: () => Promise<void>
  confirmRefresh: () => Promise<void>
  cancelRefresh: () => void
}

function message(e: unknown): string {
  return e instanceof Error ? e.message : 'Something went wrong.'
}

export const useCarry = create<CarryState>((set, get) => ({
  step: 'closed',
  target: null,
  pointed: null,
  list: [],
  allowCopy: false,
  conversation: null,
  block: null,
  loading: false,
  error: null,
  explain: false,
  copied: false,
  plan: null,
  refreshed: false,
  choose: async (target = null, pointed = null) => {
    set({
      step: 'choose',
      target,
      pointed,
      loading: true,
      error: null,
      block: null,
      conversation: null,
      explain: false,
      copied: false,
      plan: null,
      refreshed: false,
    })
    try {
      const s = await api.suggestions()
      set({ list: s.conversations, allowCopy: s.allow_copy, loading: false })
    } catch (e) {
      set({ loading: false, error: message(e) })
    }
  },
  open: async (conversation, target = null) => {
    set({
      step: 'preview',
      target: target ?? get().target,
      conversation,
      block: null,
      loading: true,
      error: null,
      explain: false,
      copied: false,
      plan: null,
      refreshed: false,
    })
    try {
      const [b, s] = await Promise.all([api.block(conversation), api.suggestions()])
      if (get().conversation !== conversation) return
      set({ block: b, allowCopy: s.allow_copy, list: s.conversations, loading: false })
    } catch (e) {
      set({ loading: false, error: message(e) })
    }
  },
  close: () => {
    set({ step: 'closed', block: null, conversation: null, explain: false, plan: null })
  },
  copy: async () => {
    const b = get().block
    if (b === null) return
    if (!get().allowCopy) {
      set({ explain: true })
      return
    }
    // exactly the text the sheet shows (spec 25 §5, test 6)
    const ok = await api.copyConcealed(b.packed)
    set(ok ? { copied: true, error: null } : { error: 'Copy needs the CORTEX app.' })
  },
  turnOnCopy: async () => {
    try {
      const on = await api.allowCopy(true)
      set({ allowCopy: on, explain: false })
    } catch (e) {
      set({ error: message(e) })
    }
  },
  askRefresh: async () => {
    const c = get().conversation
    if (c === null) return
    try {
      const p = await api.plan(c)
      set({ plan: p.plan })
    } catch (e) {
      set({ error: message(e) })
    }
  },
  confirmRefresh: async () => {
    const c = get().conversation
    if (c === null) return
    try {
      await api.refresh(c)
      set({ plan: null, refreshed: true })
    } catch (e) {
      set({ error: message(e) })
    }
  },
  cancelRefresh: () => {
    set({ plan: null })
  },
}))
