// State of Navigator → Canvases (02 §3, 08 §5.20): the boards, the open board as the service read it
// from its `.canvas` file, the camera, the selection, a fill preview, and what the person moves.
// Moving is layout: it is saved back into the file with the hash the board was opened with (a file
// changed in Obsidian meanwhile is kept as a conflict file). Everything else is a route of the
// service, and the board is read again after it.
import { create } from 'zustand'
import { whenRecordOpen } from '../boot/flow'
import { ApiError } from '../lib/api'
import { uiClock } from '../lib/uiClock'
import { canvasApi, type Board, type BoardInfo, type ObjectRef, type Proposal } from '../superset/api'
import { morph, MORPH_MS, type Camera, type Rect } from './model'

const why = (e: unknown): string => (e instanceof ApiError ? e.message : 'Something went wrong.')

interface Node {
  id: string
  x: number
  y: number
  width: number
  height: number
  [k: string]: unknown
}

interface BoardState {
  boards: BoardInfo[]
  board: Board | null
  /** Card positions as drawn now (moves and morphs change these first). */
  rects: Map<string, Rect>
  camera: Camera
  selected: string[]
  arrow: string | null
  preview: Proposal | null
  keepSel: string[]
  toast: string | null
  error: string | null
  loading: boolean
  busy: boolean
  load: (open?: string | null) => Promise<void>
  open: (id: string) => Promise<void>
  reload: () => Promise<void>
  create: (name: string) => Promise<void>
  poll: () => Promise<void>
  setCamera: (c: Camera) => void
  select: (ids: string[]) => void
  selectArrow: (id: string | null) => void
  move: (ids: string[], dx: number, dy: number) => void
  resize: (id: string, w: number, h: number) => void
  saveLayout: () => Promise<void>
  addText: (text: string, x: number, y: number) => Promise<void>
  addRefs: (refs: ObjectRef[], x: number, y: number) => Promise<void>
  addLink: (url: string, x: number, y: number) => Promise<void>
  edit: (key: string, text: string) => Promise<void>
  remove: (keys: string[]) => Promise<void>
  group: (keys: string[], label: string) => Promise<void>
  connect: (from: string, to: string, fromSide?: string, toSide?: string) => Promise<void>
  setRel: (edge: string, rel: string) => Promise<void>
  unarrow: (edge: string, everywhere: boolean) => Promise<void>
  arrange: (by: 'time' | 'phase' | 'cluster' | 'grid') => Promise<void>
  fill: (question: string) => Promise<void>
  toggleKeep: (key: string) => void
  keep: (all: boolean) => Promise<void>
  discard: () => Promise<void>
  undo: () => Promise<void>
  say: (t: string | null) => void
}

const rectsOf = (b: Board): Map<string, Rect> =>
  new Map(b.cards.map((c) => [c.id, { id: c.id, x: c.x, y: c.y, width: c.width, height: c.height }]))

export const useBoard = create<BoardState>((set, get) => {
  /** The hash this app wrote last: a different one on disk was written by someone else. */
  let mine: string | null = null
  const run = async (f: () => Promise<unknown>, after = true): Promise<boolean> => {
    if (get().busy) return false
    set({ busy: true })
    try {
      await f()
      set({ busy: false })
      if (after) await get().reload()
      return true
    } catch (e) {
      set({ busy: false, toast: why(e) })
      return false
    }
  }
  const id = (): string => get().board?.info.id ?? ''
  return {
    boards: [],
    board: null,
    rects: new Map(),
    camera: { x: 80, y: 80, zoom: 1 },
    selected: [],
    arrow: null,
    preview: null,
    keepSel: [],
    toast: null,
    error: null,
    loading: false,
    busy: false,
    load: async (open = null) => {
      await whenRecordOpen()
      set({ loading: true })
      try {
        const l = await canvasApi.list()
        set({ boards: l.boards, loading: false, error: null })
        const want = open ?? get().board?.info.id ?? l.boards[0]?.id ?? null
        if (want !== null) await get().open(want)
      } catch (e) {
        set({ loading: false, error: why(e) })
      }
    },
    open: async (bid) => {
      try {
        const r = await canvasApi.open(bid)
        mine = r.board.hash
        const same = get().board?.info.id === bid
        set({
          board: r.board,
          rects: rectsOf(r.board),
          error: null,
          ...(same ? {} : { selected: [], arrow: null, preview: null, keepSel: [] }),
        })
      } catch (e) {
        set({ error: why(e) })
      }
    },
    reload: async () => {
      const b = get().board
      if (b !== null) await get().open(b.info.id)
    },
    create: async (name) => {
      try {
        const r = await canvasApi.create(name)
        await get().load(r.board.id)
      } catch (e) {
        set({ toast: why(e) })
      }
    },
    poll: async () => {
      const b = get().board
      if (b === null || get().busy) return
      try {
        const h = await canvasApi.hash(b.info.id)
        // changed outside (Obsidian): read the file again
        if (h.hash !== b.hash && h.hash !== mine) {
          await get().open(b.info.id)
          set({ toast: 'The board changed in another app and was read again.' })
        }
      } catch {
        // the next look tries again
      }
    },
    setCamera: (c) => {
      set({ camera: c })
    },
    select: (ids) => {
      set({ selected: ids, arrow: null })
    },
    selectArrow: (a) => {
      set({ arrow: a, selected: [] })
    },
    move: (ids, dx, dy) => {
      const next = new Map(get().rects)
      for (const i of ids) {
        const r = next.get(i)
        if (r !== undefined) next.set(i, { ...r, x: r.x + dx, y: r.y + dy })
      }
      set({ rects: next })
    },
    resize: (rid, w, h) => {
      const next = new Map(get().rects)
      const r = next.get(rid)
      if (r !== undefined) next.set(rid, { ...r, width: Math.max(80, w), height: Math.max(48, h) })
      set({ rects: next })
    },
    saveLayout: async () => {
      const b = get().board
      if (b === null || b.doc === null) return
      const doc: { nodes?: Node[] } = structuredClone(b.doc)
      for (const n of doc.nodes ?? []) {
        const r = get().rects.get(n.id)
        if (r !== undefined) {
          n.x = Math.round(r.x)
          n.y = Math.round(r.y)
          n.width = Math.round(r.width)
          n.height = Math.round(r.height)
        }
      }
      try {
        const s = await canvasApi.layout(b.info.id, doc, b.hash)
        mine = s.hash
        set({
          board: { ...b, hash: s.hash, doc },
          toast:
            s.conflict === null
              ? null
              : `The board changed in another app too. Yours is here; the other is kept as ${s.conflict}.`,
        })
      } catch (e) {
        set({ toast: why(e) })
        await get().reload()
      }
    },
    addText: async (text, x, y) => {
      if (text.trim() === '') return
      await run(() => canvasApi.add(id(), { text, x: Math.round(x), y: Math.round(y) }))
    },
    addRefs: async (refs, x, y) => {
      if (refs.length === 0) return
      await run(() => canvasApi.add(id(), { refs, x: Math.round(x), y: Math.round(y) }))
    },
    addLink: async (url, x, y) => {
      await run(() => canvasApi.add(id(), { url, x: Math.round(x), y: Math.round(y) }))
    },
    edit: async (key, text) => {
      const ok = await run(() => canvasApi.edit(id(), key, text))
      if (ok) set({ toast: 'Sealed' })
    },
    remove: async (keys) => {
      if (keys.length === 0) return
      const ok = await run(() => canvasApi.remove(id(), keys))
      if (ok) set({ selected: [] })
    },
    group: async (keys, label) => {
      if (keys.length === 0) return
      await run(() => canvasApi.group(id(), keys, label))
    },
    connect: async (from, to, fromSide, toSide) => {
      let toast = ''
      const ok = await run(async () => {
        const r = await canvasApi.arrow(id(), from, to, fromSide, toSide)
        toast = r.toast
      })
      if (ok && toast !== '') set({ toast })
    },
    setRel: async (edge, rel) => {
      await run(() => canvasApi.rel(id(), edge, rel))
    },
    unarrow: async (edge, everywhere) => {
      const ok = await run(() => canvasApi.unarrow(id(), edge, everywhere))
      if (ok)
        set({ arrow: null, toast: everywhere ? 'Link removed everywhere' : 'Arrow removed; the link stays' })
    },
    arrange: async (by) => {
      const b = get().board
      if (b === null) return
      const from = new Map(get().rects)
      const ok = await run(() => canvasApi.arrange(b.info.id, by))
      const nb = get().board
      if (!ok || nb === null) return
      // the cards morph from where they were to where Arrange put them (Off: they are there at once)
      const to = nb.cards.map((c) => ({ id: c.id, x: c.x, y: c.y, width: c.width, height: c.height }))
      const motion = document.documentElement.dataset['motion'] ?? 'full'
      if (motion === 'off' || window.matchMedia('(prefers-reduced-motion: reduce)').matches) return
      const t0 = uiClock.now()
      const step = (): void => {
        const t = Math.min(1, (uiClock.now() - t0) / MORPH_MS)
        set({ rects: new Map(morph(from, to, t).map((r) => [r.id, r])) })
        if (t < 1) requestAnimationFrame(step)
      }
      step()
    },
    fill: async (question) => {
      const b = get().board
      if (b === null || question.trim() === '') return
      set({ busy: true })
      try {
        const r = await canvasApi.fill(b.info.id, question)
        set({ preview: r.proposal, keepSel: r.proposal.cards.map((c) => c.key), busy: false })
      } catch (e) {
        set({ busy: false, toast: why(e) })
      }
    },
    toggleKeep: (key) => {
      const k = get().keepSel
      set({ keepSel: k.includes(key) ? k.filter((x) => x !== key) : [...k, key] })
    },
    keep: async (all) => {
      const p = get().preview
      if (p === null) return
      const keys = all ? null : get().keepSel
      const ok = await run(() => canvasApi.keep(id(), p.fill_id, keys))
      if (ok) set({ preview: null, keepSel: [] })
    },
    discard: async () => {
      const p = get().preview
      if (p === null) return
      await run(() => canvasApi.discard(id(), p.fill_id), false)
      set({ preview: null, keepSel: [] })
    },
    undo: async () => {
      const ban = get().board?.banner
      if (ban == null) return
      const ok = await run(() => canvasApi.undo(id(), ban.fill_id))
      if (ok) set({ toast: 'Undone' })
    },
    say: (t) => {
      set({ toast: t })
    },
  }
})
