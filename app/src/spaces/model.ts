// Navigator → Spaces (08 §5.6): the space object of `GET /api/spaces` and what a row says. Pure
// functions; the service decides what a change does.
import { z } from 'zod'
import { sentenceCount } from '../lib/format'

export const AiAccess = z.enum(['none', 'local_only', 'all'])
export type AiAccess = z.infer<typeof AiAccess>

export const Space = z.object({
  id: z.string(),
  name: z.string(),
  color: z.string(),
  ai_access: AiAccess,
  sealed: z.boolean(),
  /** Opening it to every AI asks first (Medical, or a sealed space). */
  sensitive: z.boolean(),
  description: z.string().nullable(),
  sort: z.number(),
  records: z.number(),
  notes: z.number(),
})
export type Space = z.infer<typeof Space>

export const Spaces = z.object({
  spaces: z.array(Space),
  unsorted: z.object({ records: z.number(), notes: z.number() }),
})
export type Spaces = z.infer<typeof Spaces>

/** The three choices of AI ACCESS, as the dropdown names them. */
export const ACCESS: readonly { value: AiAccess; label: string }[] = [
  { value: 'none', label: 'None' },
  { value: 'local_only', label: 'Local only' },
  { value: 'all', label: 'All' },
]

export function accessLabel(a: AiAccess): string {
  return ACCESS.find((o) => o.value === a)?.label ?? a
}

/** The twelve data colours of the palette, as tokens (08 §2.3.1). */
export const PALETTE_TOKENS: readonly string[] = Array.from({ length: 12 }, (_, i) => `--data-${String(i)}`)

/** `ids` with the entry at `from` put before the entry that is at `to` now (`to` = length: at the end). */
export function moved(ids: readonly string[], from: number, to: number): string[] {
  const out = [...ids]
  const [id] = out.splice(from, 1)
  if (id === undefined) return out
  out.splice(to > from ? to - 1 : to, 0, id)
  return out
}

/** Text of the delete dialog (08 §5.6). */
export function deleteText(s: Pick<Space, 'name' | 'records' | 'notes'>): string {
  const n = s.records + s.notes
  return `Delete ${s.name}? Its ${sentenceCount(n)} ${n === 1 ? 'entry becomes' : 'entries become'} unsorted. Nothing is forgotten.`
}

/** Text of the question before a sensitive space is opened to every AI (08 §5.6). */
export function allowText(name: string, providers: readonly string[]): string {
  const to = providers.length === 0 ? 'any AI you set up' : providers.join(', ')
  return `Health details of other people are still held back. Your own entries in ${name} could be sent to ${to}.`
}

/** One sentence for what the service answered when a change did not go through. */
export function reason(code: string, message: string): string {
  if (code === 'CORTEX_UNAVAILABLE') return 'The CORTEX service is not running.'
  if (code === 'CORTEX_LOCKED') return 'cortex is locked. Sign in to go on.'
  if (code === 'CONFLICT') return 'There is already a space with this name.'
  if (code === 'NOT_FOUND') return 'This space no longer exists.'
  if (code === 'FORMAT') return 'The answer could not be read.'
  return message.replace(/^[a-z_]+: /, '')
}

/** A count in a table cell: plain digits, `–` while nothing is known. */
export function cell(n: number | null): string {
  return n === null ? '–' : String(n)
}
