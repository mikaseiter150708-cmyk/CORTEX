// Reader and Daily Review (02 §8, 08 §5.24): the shapes `/api/reader` answers with
// (`docs/api/reader.md`) and the pure helpers of the pages — a paragraph cut into highlighted and plain
// runs, a DOM selection turned into character offsets as the service counts them, reading progress.
import { z } from 'zod'

export const Item = z.object({
  id: z.string(),
  title: z.string(),
  url: z.string().nullable(),
  site: z.string().nullable(),
  kind: z.string(),
  saved_at: z.number(),
  progress: z.number(),
  position: z.number(),
  paragraphs: z.number(),
  highlights: z.number(),
  conversation_id: z.string().nullable(),
})
export type Item = z.infer<typeof Item>
export const Items = z.object({ items: z.array(Item) })
export const ItemOne = z.object({ item: Item })

export const MarginNote = z.object({ record_id: z.string(), text: z.string(), created_at: z.number() })
export const Highlight = z.object({
  id: z.string(),
  item_id: z.string(),
  title: z.string(),
  url: z.string().nullable(),
  paragraph_id: z.string(),
  start: z.number(),
  end: z.number(),
  text: z.string(),
  record_id: z.string(),
  ledger_seq: z.number().nullable(),
  strength: z.number(),
  notes: z.array(MarginNote),
  card_note_id: z.string().nullable(),
  created_at: z.number(),
})
export type Highlight = z.infer<typeof Highlight>
export const HighlightOne = z.object({ highlight: Highlight })

export const Paragraph = z.object({
  i: z.number(),
  record_id: z.string(),
  text: z.string(),
  heading: z.boolean(),
  highlights: z.array(Highlight),
})
export type Paragraph = z.infer<typeof Paragraph>
export const Article = z.object({ item: Item, paragraphs: z.array(Paragraph) })
export type Article = z.infer<typeof Article>
export const ArticleOne = z.object({ article: Article })

export const Connected = z.object({
  record_id: z.string(),
  text: z.string(),
  created_at: z.number(),
  conversation: z.string().nullable(),
  score: z.number(),
})
export type Connected = z.infer<typeof Connected>
export const ConnectedList = z.object({ connected: z.array(Connected) })

export const ReviewCard = z.object({ highlight: Highlight, since: z.array(Connected) })
export type ReviewCard = z.infer<typeof ReviewCard>
export const Session = z.object({
  day: z.string(),
  cards: z.array(ReviewCard),
  drawn: z.number(),
  done: z.number(),
  total: z.number(),
  empty: z.string().nullable(),
})
export type Session = z.infer<typeof Session>
export const SessionOne = z.object({ review: Session })

/** A run of a paragraph: plain, or inside a highlight. */
export interface Run {
  text: string
  hl: string | null
}

/** Cut a paragraph into runs at its highlights (offsets in characters, as the service counts them:
 *  Unicode scalar values, not UTF-16 units). Overlaps go to the earlier highlight. */
export function runs(text: string, hls: readonly { id: string; start: number; end: number }[]): Run[] {
  const chars = Array.from(text)
  const owner: (string | null)[] = chars.map(() => null)
  const sorted = [...hls].sort((a, b) => a.start - b.start)
  for (const h of sorted) {
    for (let i = Math.max(0, h.start); i < Math.min(chars.length, h.end); i++) owner[i] ??= h.id
  }
  const out: Run[] = []
  for (let i = 0; i < chars.length; i++) {
    const o = owner[i] ?? null
    const last = out[out.length - 1]
    if (last !== undefined && last.hl === o) last.text += chars[i] ?? ''
    else out.push({ text: chars[i] ?? '', hl: o })
  }
  return out
}

/** Character count of a string as the service counts (scalar values). */
export function charLen(s: string): number {
  return Array.from(s).length
}

/** Start and end (characters) of a selection inside a paragraph, given the text before it and the
 *  selected text; null when nothing but space is selected. */
export function offsets(before: string, selected: string): { start: number; end: number } | null {
  if (selected.trim() === '') return null
  const start = charLen(before)
  return { start, end: start + charLen(selected) }
}

/** Reading progress of a scrolled column, 0–1. */
export function progressOf(scrollTop: number, clientHeight: number, scrollHeight: number): number {
  if (scrollHeight <= clientHeight) return 1
  return Math.min(1, Math.max(0, (scrollTop + clientHeight) / scrollHeight))
}

/** The address as the person typed it is a page; anything else is text to keep. */
export function isAddress(s: string): boolean {
  return /^https?:\/\/\S+$/i.test(s.trim())
}
