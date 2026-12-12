// The outliner's rules that need no screen (02 §5): which blocks show (folded ones hide their
// children), the dot of a block (§5.4), the references in a text, and the writer that commits a
// block only after 2 s without a change, when the cursor leaves it, or when the note closes (§5.2) —
// so typing never seals per key stroke.
import type { Block } from '../superset/api'

/** Commit after this long without a change (02 §5.2 rule 1). */
export const IDLE_MS = 2000

/** The blocks that show: children of a folded block are hidden. */
export function visibleBlocks(blocks: Block[]): Block[] {
  const out: Block[] = []
  let hideBelow: number | null = null
  for (const b of blocks) {
    if (hideBelow !== null) {
      if (b.depth > hideBelow) continue
      hideBelow = null
    }
    out.push(b)
    if (b.collapsed && b.has_children) hideBelow = b.depth
  }
  return out
}

/** The 6 px dot left of a block (02 §5.4). */
export type Dot = 'sealed' | 'open' | 'referenced'

export function dotOf(b: Block, dirty: boolean): Dot {
  if (dirty) return 'open'
  if (b.referenced_by > 0) return 'referenced'
  // a block taken over from the note's text is sealed by the note's own version
  return b.record_id !== null || b.text !== '' ? 'sealed' : 'open'
}

const REF = /(!?)\(\((blk_[0-9a-z]{10})\)\)/g

/** `((blk_…))` and `!((blk_…))` in a text, in order, each once. */
export function refsIn(text: string): { id: string; embed: boolean }[] {
  const out: { id: string; embed: boolean }[] = []
  for (const m of text.matchAll(REF)) {
    const id = m[2] ?? ''
    const embed = m[1] === '!'
    if (!out.some((x) => x.id === id && x.embed === embed)) out.push({ id, embed })
  }
  return out
}

/** Typed `((` (or `!((`) just before the caret: the words after it, for the block search. */
export function openRef(
  text: string,
  caret: number,
): { start: number; typed: string; embed: boolean } | null {
  const before = text.slice(0, caret)
  const i = before.lastIndexOf('((')
  if (i < 0) return null
  const typed = before.slice(i + 2)
  if (typed.includes('))') || typed.includes('\n') || typed.length > 60) return null
  const embed = i > 0 && before[i - 1] === '!'
  return { start: embed ? i - 1 : i, typed, embed }
}

/** Put a reference in place of the typed `((…`. */
export function closeRef(text: string, caret: number, id: string): { text: string; caret: number } | null {
  const o = openRef(text, caret)
  if (o === null) return null
  const ref = `${o.embed ? '!' : ''}((${id}))`
  return { text: text.slice(0, o.start) + ref + text.slice(caret), caret: o.start + ref.length }
}

/** `edited 3 Dec` from a time. */
export function editedLabel(ms: number): string {
  const d = new Date(ms)
  return `edited ${String(d.getDate())} ${d.toLocaleString('en', { month: 'short' })}`
}

/** The writer of one note's blocks. `commit` is called at most once per pause. */
export interface Writer {
  type: (id: string, text: string) => void
  leave: (id: string) => Promise<void>
  flush: () => Promise<void>
  dirty: (id: string) => boolean
  dispose: () => void
}

/** Run `f` after `ms`; returns a cancel. */
export type Later = (ms: number, f: () => void) => () => void

const timeout: Later = (ms, f) => {
  const t = setTimeout(f, ms)
  return () => {
    clearTimeout(t)
  }
}

/** A writer around `commit(id, text)`. `known(id)` is the text the block was loaded or last
 *  committed with: the same text again is no commit (02 §5.2 rule 3). `later` schedules the idle
 *  commit (the app passes one on the UI clock, so a film shows the 2 s as 2 s). */
export function makeWriter(
  commit: (id: string, text: string) => Promise<void>,
  known: (id: string) => string,
  idleMs = IDLE_MS,
  later: Later = timeout,
): Writer {
  const drafts = new Map<string, string>()
  const timers = new Map<string, () => void>()
  const send = async (id: string): Promise<void> => {
    timers.get(id)?.()
    timers.delete(id)
    const text = drafts.get(id)
    drafts.delete(id)
    if (text === undefined || text.trim() === known(id).trim()) return
    await commit(id, text)
  }
  return {
    type: (id, text) => {
      drafts.set(id, text)
      timers.get(id)?.()
      timers.set(
        id,
        later(idleMs, () => {
          void send(id)
        }),
      )
    },
    leave: (id) => send(id),
    flush: async () => {
      for (const id of [...drafts.keys()]) await send(id)
    },
    dirty: (id) => drafts.has(id) && drafts.get(id)?.trim() !== known(id).trim(),
    dispose: () => {
      for (const c of timers.values()) c()
      timers.clear()
    },
  }
}

/** A block as it reads when it is not being written: a reference `((blk_…))` shows the words of the
 *  block it names, an embed `!((blk_…))` drops out of the line (the block itself stands below it);
 *  never a raw id (critic 8A C14). */
export function readable(text: string, words: (id: string) => string | null | undefined): string {
  return text
    .replace(REF, (_m, bang: string, id: string) => {
      if (bang === '!') return ''
      const w = words(id)
      if (w === undefined) return '…'
      if (w === null) return '(block not found)'
      return `“${w.length > 80 ? `${w.slice(0, 80)}…` : w}”`
    })
    .replace(/[ \t]+([.,;:!?])/g, '$1')
    .replace(/:\s*$/, ':')
    .replace(/[ \t]{2,}/g, ' ')
    .trim()
}

/** The line under a block while its words wait for the 2 s and right after they were sealed (critic
 *  8A C15: the seal and a new version could not be seen). `null`: nothing to say. */
export function sealLine(
  dirty: boolean,
  sealed: { version: number; seq: number | null } | undefined,
): string | null {
  if (dirty) return 'Not sealed yet · seals 2 s after you stop'
  if (sealed === undefined) return null
  const entry = sealed.seq === null ? '' : ` · entry #${sealed.seq.toLocaleString('en')}`
  const version =
    sealed.version > 1 ? ` · version ${String(sealed.version)} (was ${String(sealed.version - 1)})` : ''
  return `Sealed${entry}${version}`
}
