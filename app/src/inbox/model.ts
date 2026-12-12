// Inbox (08 §5.5): the cards the service answers with and what each one says. Pure functions; the
// service decides which answers a card has and carries them out.
import { z } from 'zod'
import { day } from '../lib/format'

const Named = z.object({ id: z.string(), name: z.string() })
export type Named = z.infer<typeof Named>

export const Action = z.object({
  id: z.string(),
  label: z.string(),
  needs: z.enum(['space', 'project']).nullable(),
})
export type Action = z.infer<typeof Action>

export const Item = z.object({
  id: z.string(),
  kind: z.string(),
  group: z.enum(['spaces', 'lessons', 'other']),
  head: z.string(),
  title: z.string(),
  body: z.unknown(),
  actions: z.array(Action),
  status: z.string(),
  resolution: z.object({ action: z.string(), label: z.string() }).nullable(),
  created_at: z.number(),
  resolved_at: z.number().nullable(),
})
export type Item = z.infer<typeof Item>

export const Inbox = z.object({
  items: z.array(Item),
  counts: z.object({
    open: z.number(),
    done: z.number(),
    spaces: z.number(),
    lessons: z.number(),
    other: z.number(),
  }),
  spaces: z.array(Named),
  projects: z.array(Named),
})
export type Inbox = z.infer<typeof Inbox>

export type Group = 'all' | 'spaces' | 'lessons' | 'other'
export const GROUPS: readonly (readonly [Group, string])[] = [
  ['all', 'All'],
  ['spaces', 'Spaces'],
  ['lessons', 'Lessons'],
  ['other', 'Other'],
]

/** Cards of one segment. */
export function visible(items: Item[], group: Group): Item[] {
  return group === 'all' ? items : items.filter((i) => i.group === group)
}

/** The counter of a segment (open cards). */
export function groupCount(counts: Inbox['counts'], group: Group): number {
  return group === 'all' ? counts.open : counts[group]
}

const Excerpt = z.object({
  id: z.string(),
  short: z.string(),
  at: z.number(),
  speaker: z.string(),
  excerpt: z.string().nullable(),
})
export type Excerpt = z.infer<typeof Excerpt>

/** "Where does this go?" / "Which project?" */
export const PlaceBody = z.object({
  field: z.enum(['space', 'project']),
  suggestion: z.object({ id: z.string().nullable(), name: z.string(), sure: z.number().nullable() }),
  records: z.number().nullable(),
  conversation: z.object({ id: z.string(), title: z.string().nullable(), messages: z.number() }).nullable(),
  record: Excerpt.nullable(),
})
export type PlaceBody = z.infer<typeof PlaceBody>

const Brief = z.object({
  id: z.string(),
  rule: z.string(),
  severity: z.string(),
  status: z.string(),
  said_at: z.number(),
  quote: z.string().nullable(),
  record_id: z.string().nullable(),
  source: z.string().nullable(),
})
export type Brief = z.infer<typeof Brief>

/** "These two rules disagree". */
export const ConflictBody = z.object({ new: Brief, old: Brief })
/** "Suggested wording update". */
export const WordingBody = z.object({
  lesson: Brief,
  current: z.record(z.string(), z.string()),
  suggested: z.record(z.string(), z.string()),
})
/** "A rule you archived was corrected again". */
export const ArchivedBody = z.object({ lesson: Brief, record: Excerpt.nullable() })

/** What a card about a prediction shows of it (spec 24), read from the direction as it is now. */
const PredictionFacts = z.object({
  id: z.string(),
  statement: z.string(),
  criterion: z.string().nullable(),
  check_by: z.string().nullable(),
  probability: z.number().nullable(),
  commit_seq: z.number().nullable(),
  committed_at: z.number().nullable(),
  status: z.string(),
})

/** "Did it hold?" (spec 24 §5): the check date has come, or a record may have settled it. */
export const DueBody = z.object({
  direction: PredictionFacts.nullable(),
  suggested: z.string().nullable(),
  record: Excerpt.nullable(),
})
export type DueBody = z.infer<typeof DueBody>

/** The editable fields of "Add a check date?" (spec 24 §4.2). */
export const CheckFields = z.object({
  prediction: z.string(),
  holds_if: z.string(),
  check_by: z.string(),
  probability: z.number().nullable(),
})
export type CheckFields = z.infer<typeof CheckFields>

export const SuggestBody = z.object({
  statement: z.string().nullable(),
  time_words: z.string().nullable(),
  suggestion: CheckFields,
  record: Excerpt.nullable(),
})
export type SuggestBody = z.infer<typeof SuggestBody>

/** `30 Jun 2027` for a calendar day of the ledger. */
export function ymdLabel(ymd: string): string {
  const [y, m, d] = ymd.split('-').map(Number)
  if (y === undefined || m === undefined || d === undefined || [y, m, d].some(Number.isNaN)) return ymd
  return day(new Date(y, m - 1, d, 12).getTime())
}

/** `Predicted 3 Dec 2026 · check by 30 Jun 2027 · 70%` — what a "Did it hold?" card is about. */
export function dueLine(b: DueBody): string {
  const d = b.direction
  if (d === null) return 'This prediction no longer exists.'
  const parts: string[] = []
  if (d.committed_at !== null) parts.push(`Predicted ${day(d.committed_at)}`)
  if (d.check_by !== null) parts.push(`check by ${ymdLabel(d.check_by)}`)
  if (d.probability !== null) parts.push(`${String(Math.round(d.probability * 100))}%`)
  return parts.join(' · ')
}

/** The words of a model's suggestion on a "Did it hold?" card. */
export function suggestedWord(s: string | null): string | null {
  if (s === null) return null
  if (s === 'confirmed') return 'Held'
  if (s === 'disproved' || s === 'refuted') return 'Failed'
  if (s === 'dropped') return 'Void'
  return null
}

/** A card of another step: what it is about, in the words that were stored. */
export const PlainBody = z.object({ statement: z.string().nullable(), record: Excerpt.nullable() })

/** `Business · 54% sure` (08 §5.5). */
export function suggestionLine(b: PlaceBody): string {
  const sure = b.suggestion.sure === null ? '' : ` · ${String(Math.round(b.suggestion.sure * 100))}% sure`
  return `${b.suggestion.name}${sure}`
}

/** What the card is about: the conversation and how much of it is unsure. */
export function placeAbout(b: PlaceBody): string {
  const parts: string[] = []
  if (b.conversation !== null) parts.push(b.conversation.title ?? 'A conversation without a title')
  if (b.records !== null) parts.push(`${String(b.records)} ${b.records === 1 ? 'entry' : 'entries'} unsure`)
  return parts.join(' · ')
}

const FIELDS: Record<string, string> = {
  rule: 'Rule',
  title: 'Title',
  applies_when: 'Applies when',
  never_when: 'Never when',
}

/** The fields of a wording suggestion as rows: name, the person's words, the suggested words. */
export function wordingRows(
  b: z.infer<typeof WordingBody>,
): { name: string; current: string; suggested: string }[] {
  return Object.entries(b.suggested).map(([k, v]) => ({
    name: FIELDS[k] ?? k.replace(/_/g, ' '),
    current: b.current[k] ?? '',
    suggested: v,
  }))
}

/** `Answered: Business · 4 Dec 2026` for a card that is done. */
export function answeredLine(i: Pick<Item, 'status' | 'resolution' | 'resolved_at'>): string {
  const when = i.resolved_at === null ? '' : ` · ${day(i.resolved_at)}`
  if (i.status === 'dismissed') return `Dismissed${when}`
  return `Answered: ${i.resolution?.label ?? '–'}${when}`
}

/**
 * The answer a key gives on a card (08 §5.5): `1`–`4` choose the actions in order, `z` puts the card
 * away. An answer that needs a space or project is chosen from its menu, not by key.
 */
export function keyAnswer(item: Item, key: string): { action: string } | 'dismiss' | null {
  if (key === 'z' || key === 'Z') return 'dismiss'
  const n = Number(key)
  if (!Number.isInteger(n) || n < 1 || n > 4) return null
  const a = item.actions[n - 1]
  return a === undefined || a.needs !== null ? null : { action: a.id }
}

/** The card `J` / `K` moves to: next or previous, staying at the ends. */
export function step(ids: string[], at: string | null, by: 1 | -1): string | null {
  if (ids.length === 0) return null
  const i = at === null ? -1 : ids.indexOf(at)
  if (i < 0) return (by === 1 ? ids[0] : ids[ids.length - 1]) ?? null
  return ids[Math.min(ids.length - 1, Math.max(0, i + by))] ?? null
}

/** The text next to "Review" in the sidebar and in the head: `3 to decide`. */
export function openLine(n: number): string {
  return n === 0 ? 'Nothing to decide' : `${String(n)} to decide`
}
