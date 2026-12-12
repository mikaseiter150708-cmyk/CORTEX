// State of the outline of the note open in the write editor (02 §5). Words go to the service only
// through the writer (2 s without a change, leaving a block, closing the note); structure (Enter,
// Tab, ⇧Tab, ⌘↑, ⌘↓, ⌘., ⌫ on an empty block) goes at once and is never a ledger entry.
import { create } from 'zustand'
import { whenRecordOpen } from '../boot/flow'
import { ApiError } from '../lib/api'
import { outlineApi, type Block, type BlockView, type Outline } from '../superset/api'
import { uiClock } from '../lib/uiClock'
import { makeWriter, type Later, type Writer } from './model'

/** The idle timer on the UI clock: in a film (virtual clock) 2 s of film are 2 s of the timer. */
const uiLater: Later = (ms, f) => {
  if (!uiClock.film) {
    const t = setTimeout(f, ms)
    return () => {
      clearTimeout(t)
    }
  }
  const due = uiClock.now() + ms
  let live = true
  const tick = (): void => {
    if (!live) return
    if (uiClock.now() >= due) f()
    else requestAnimationFrame(tick)
  }
  requestAnimationFrame(tick)
  return () => {
    live = false
  }
}

const why = (e: unknown): string => (e instanceof ApiError ? e.message : 'Something went wrong.')

interface OutlineState {
  outline: Outline | null
  /** Words being typed, per block, until they are committed. */
  drafts: Record<string, string>
  /** Blocks referred to from this outline, as they are now. */
  refs: Record<string, BlockView | null>
  focus: string | null
  error: string | null
  saving: boolean
  /** Blocks sealed in this session, with the version and ledger entry the seal made (critic 8A C15). */
  sealed: Record<string, { version: number; seq: number | null; at: number }>
  load: (note: string) => Promise<void>
  setMode: (note: string, mode: 'document' | 'outline') => Promise<void>
  type: (id: string, text: string) => void
  leave: (id: string) => Promise<void>
  flush: () => Promise<void>
  enter: (id: string) => Promise<void>
  move: (id: string, op: 'indent' | 'outdent' | 'up' | 'down') => Promise<void>
  fold: (id: string) => Promise<void>
  remove: (id: string) => Promise<void>
  setFocus: (id: string | null) => void
  loadRef: (id: string) => Promise<void>
  dirty: (id: string) => boolean
}

let writer: Writer | null = null

export const useOutline = create<OutlineState>((set, get) => {
  const known = (id: string): string => get().outline?.blocks.find((b) => b.id === id)?.text ?? ''
  const setBlock = (id: string, patch: Partial<Block>): void => {
    const o = get().outline
    if (o === null) return
    set({ outline: { ...o, blocks: o.blocks.map((b) => (b.id === id ? { ...b, ...patch } : b)) } })
  }
  const commit = async (id: string, text: string): Promise<void> => {
    set({ saving: true })
    try {
      const c = await outlineApi.commit(id, text)
      setBlock(id, { text, record_id: c.record_id, seq: c.seq, version: c.version, edited_at: Date.now() })
      const d = Object.fromEntries(Object.entries(get().drafts).filter(([k, v]) => k !== id || v !== text))
      set({
        drafts: d,
        saving: false,
        error: null,
        sealed: { ...get().sealed, [id]: { version: c.version, seq: c.seq, at: uiClock.now() } },
      })
    } catch (e) {
      set({ saving: false, error: why(e) })
    }
  }
  const getWriter = (): Writer => {
    writer ??= makeWriter(commit, known, undefined, uiLater)
    return writer
  }
  const replace = (o: Outline): void => {
    set({ outline: o })
  }
  return {
    outline: null,
    drafts: {},
    refs: {},
    focus: null,
    error: null,
    saving: false,
    sealed: {},
    load: async (note) => {
      await whenRecordOpen()
      try {
        const r = await outlineApi.load(note)
        set({ outline: r.outline, error: null, drafts: {} })
      } catch (e) {
        set({ error: why(e) })
      }
    },
    setMode: async (note, mode) => {
      await get().flush()
      try {
        const r = await outlineApi.mode(note, mode)
        set({ outline: r.outline, error: null })
      } catch (e) {
        set({ error: why(e) })
      }
    },
    type: (id, text) => {
      set({ drafts: { ...get().drafts, [id]: text } })
      getWriter().type(id, text)
    },
    leave: (id) => getWriter().leave(id),
    flush: () => getWriter().flush(),
    enter: async (id) => {
      const o = get().outline
      if (o === null) return
      await get().leave(id)
      try {
        const r = await outlineApi.insert(o.note_id, id, null)
        const fresh = await outlineApi.load(o.note_id)
        replace(fresh.outline)
        const b = r.block as { id?: string } | null
        if (b?.id !== undefined) set({ focus: b.id })
      } catch (e) {
        set({ error: why(e) })
      }
    },
    move: async (id, op) => {
      await get().leave(id)
      try {
        replace((await outlineApi.move(id, op)).outline)
        set({ focus: id })
      } catch (e) {
        set({ error: why(e) })
      }
    },
    fold: async (id) => {
      const b = get().outline?.blocks.find((x) => x.id === id)
      if (b === undefined) return
      setBlock(id, { collapsed: !b.collapsed })
      try {
        await outlineApi.collapse(id, !b.collapsed)
      } catch (e) {
        set({ error: why(e) })
      }
    },
    remove: async (id) => {
      const o = get().outline
      if (o === null) return
      const i = o.blocks.findIndex((b) => b.id === id)
      try {
        replace((await outlineApi.remove(id)).outline)
        const prev = o.blocks[Math.max(0, i - 1)]
        set({ focus: prev?.id ?? null })
      } catch (e) {
        set({ error: why(e) })
      }
    },
    setFocus: (id) => {
      set({ focus: id })
    },
    loadRef: async (id) => {
      if (id in get().refs) return
      set({ refs: { ...get().refs, [id]: null } })
      try {
        const r = await outlineApi.get(id)
        set({ refs: { ...get().refs, [id]: r.block } })
      } catch {
        // a block that is gone shows as missing
      }
    },
    dirty: (id) => getWriter().dirty(id),
  }
})
