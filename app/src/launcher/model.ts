// The launcher ⌥Space (02 §9): what an input means and the lines the page shows. The service decides
// the same for `cortex launch` (cortex_core::launcher::mode); this copy only shapes the window.
import { z } from 'zod'

export type Mode = 'search' | 'ask' | 'capture' | 'command' | 'save'

/** The mode of an input by its prefix (`?`, `+`, `>`, `save `) and the text after it. */
export function modeOf(input: string): { mode: Mode; text: string } {
  const t = input.trimStart()
  if (t.startsWith('?')) return { mode: 'ask', text: t.slice(1).trim() }
  if (t.startsWith('+')) return { mode: 'capture', text: t.slice(1).trim() }
  if (t.startsWith('>')) return { mode: 'command', text: t.slice(1).trim() }
  if (t.length > 5 && t.slice(0, 5).toLowerCase() === 'save ')
    return { mode: 'save', text: t.slice(5).trim() }
  return { mode: 'search', text: t.trim() }
}

export const Item = z.object({
  kind: z.string(),
  id: z.string(),
  title: z.string(),
  subtitle: z.string(),
  score: z.number(),
  plugin: z.string().optional(),
})
export type Item = z.infer<typeof Item>

export const Results = z.object({ mode: z.object({ mode: z.string() }).loose(), items: z.array(Item) })

export const Citation = z.object({
  n: z.number(),
  type: z.string(),
  id: z.string(),
  quote: z.string(),
  date: z.string().nullable().optional(),
  record_ids: z.array(z.string()).optional(),
})
export type Citation = z.infer<typeof Citation>
export const Answer = z.object({
  answer: z.string(),
  found: z.boolean(),
  mode: z.string(),
  citations: z.array(Citation),
})
export type Answer = z.infer<typeof Answer>

export const Captured = z.object({ id: z.string(), sealed_at: z.number(), verified: z.boolean() }).loose()

/** The confirmation of a capture (02 §9): `Sealed 21:14 · verified`. */
export function sealedLine(sealedAt: number, verified: boolean): string {
  const d = new Date(sealedAt)
  const hm = `${String(d.getHours()).padStart(2, '0')}:${String(d.getMinutes()).padStart(2, '0')}`
  return `Sealed ${hm} · ${verified ? 'verified' : 'not verified yet'}`
}

/** The line the window shows for the input when there is nothing to list (02 §9 modes). */
export function hint(mode: Mode, text: string): string {
  switch (mode) {
    case 'ask':
      return text === ''
        ? 'Ask your record a question'
        : 'Enter: a short answer with sources · ⌘Enter: open in CORTEX'
    case 'capture':
      return text === '' ? 'Type a thought to capture' : 'Enter: save and seal'
    case 'save':
      return 'Enter: save this address into the Reader'
    case 'command':
      return 'A CORTEX command'
    default:
      return text === '' ? 'Search notes, entries, people, folders and commands' : 'No match'
  }
}

/** Result lines the window shows whole within its 480 px (the rest scroll): nine. */
export const MAX_ROWS = Math.floor((480 - 56 - 8) / 44)

/** Height of the window for its content: 56 px line, 44 px per result, at most 480 px — and never a
 *  half row at the bottom (critic 8A X6). */
export function heightFor(lines: number, extra = 0): number {
  return Math.min(480, 56 + (lines > 0 ? 8 + Math.min(lines, MAX_ROWS) * 44 : 0) + extra)
}

/** The room an answer needs (critic 8A X4: the window grows with it): its lines at about 70
 *  characters and 20 px, the source lines at about 80 characters. */
export function answerHeight(answer: string, quotes: readonly string[]): number {
  const lines = (t: string, per: number): number => Math.max(1, Math.ceil(t.length / per))
  const body = lines(answer, 70) * 20
  const src = quotes.reduce((h, q) => h + lines(q, 80) * 20 + 4, 0)
  return 24 + body + (quotes.length > 0 ? 12 + src : 0) + 8
}

/** A result or quote as plain words: Markdown heads, list marks, `[[links]]`, emphasis and the task
 *  markers (to-do, done) of the imported tools go; a dated file name reads as a date (critic 8A X3). */
export function plainLine(t: string): string {
  const day = /^(\d{4})[_-](\d{2})[_-](\d{2})(?:\.md)?$/.exec(t.trim())
  if (day !== null) {
    const d = new Date(Date.UTC(Number(day[1]), Number(day[2]) - 1, Number(day[3])))
    return d.toLocaleDateString('en-GB', { day: 'numeric', month: 'short', year: 'numeric', timeZone: 'UTC' })
  }
  return (
    t
      .replace(/(^|\s)#{1,6}\s+/g, '$1')
      .replace(/(^|\s)[-*+]\s+/g, '$1')
      // an outline block's own address (` ^blk-…`) and an embed's (`![[Note#^blk-…]]`) are not words
      .replace(/\s\^blk-[a-z0-9]+/g, '')
      .replace(/!?\[\[([^\]#|]+)#\^blk-[a-z0-9]+\]\]/g, '$1')
      .replace(/\[\[([^\]|]+)\|([^\]]+)\]\]/g, '$2')
      .replace(/\[\[([^\]]+)\]\]/g, '$1')
      .replace(/\*\*([^*]+)\*\*/g, '$1')
      .replace(/__([^_]+)__/g, '$1')
      .replace(/\bTODO\b:?\s*/g, 'To do: ')
      .replace(/\s+/g, ' ')
      .trim()
  )
}

/** The mode's word in front of the line (the sign itself stays in what was typed, once). */
export const MODE_WORD: Record<Mode, string> = {
  search: '',
  ask: 'Ask',
  capture: 'Capture',
  command: 'Command',
  save: 'Save',
}

/** What the main window opens for a chosen line (`cortex:open` there). */
export function openTarget(item: Item): { kind: string; id: string } {
  return { kind: item.kind, id: item.id }
}

/** Move the selection with ↑ ↓, wrapping. */
export function step(sel: number, count: number, by: 1 | -1): number {
  if (count === 0) return 0
  return (sel + by + count) % count
}
