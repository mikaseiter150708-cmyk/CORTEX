// Studio (02 §6, 08 §5.22): the shapes `/api/studio` answers with (`docs/api/studio.md`) and the pure
// helpers of the page — the selection line, the tiles, the estimate, live references.
import { z } from 'zod'
import { Footnote, Item } from '../notebooks/model'

export const FormatInfo = z.object({ key: z.string(), name: z.string(), needs_model: z.boolean() })
export type FormatInfo = z.infer<typeof FormatInfo>

export const Summary = z.object({
  id: z.string(),
  format: z.string(),
  title: z.string(),
  label: z.string(),
  refs_count: z.number(),
  version: z.number(),
  mode: z.string(),
  dropped_statements: z.number(),
  sources: z.number(),
  created_at: z.number(),
})
export type Summary = z.infer<typeof Summary>
export const List = z.object({ outputs: z.array(Summary), formats: z.array(FormatInfo) })

export const LiveRef = z.object({ n: z.number(), state: z.string(), note: z.string().nullable() })
export type LiveRef = z.infer<typeof LiveRef>

export const Output = z.object({
  id: z.string(),
  format: z.string(),
  title: z.string(),
  selection: z.unknown(),
  selection_hash: z.string(),
  refs_count: z.number(),
  options: z.unknown(),
  body: z.record(z.string(), z.unknown()),
  mode: z.string(),
  model: z.string().nullable(),
  dropped_statements: z.number(),
  version: z.number(),
  notebook_id: z.string().nullable(),
  record_id: z.string().nullable(),
  fingerprint: z.string().nullable(),
  file_path: z.string().nullable(),
  created_by: z.string(),
  created_at: z.number(),
  live: z.array(LiveRef),
})
export type Output = z.infer<typeof Output>
export const OutputOne = z.object({ output: Output })

export const Estimate = z.object({
  format: z.string(),
  label: z.string(),
  entries: z.number(),
  passages: z.number(),
  input_tokens: z.number(),
  output_tokens: z.number(),
  seconds: z.number(),
  target: z.string(),
  held_back: z.number(),
  large: z.string().nullable(),
  needs_model: z.string().nullable(),
  line: z.string(),
})
export type Estimate = z.infer<typeof Estimate>
export const EstimateOne = z.object({ estimate: Estimate })

export const Resolved = z.object({
  label: z.string(),
  entries: z.number(),
  total: z.number(),
  large: z.string().nullable(),
  hash: z.string(),
})
export type Resolved = z.infer<typeof Resolved>

export const ReportSection = z.object({ key: z.string(), heading: z.string(), items: z.array(Item) })
export const Report = z.object({
  title: z.string(),
  length: z.string(),
  intro: z.string(),
  sections: z.array(ReportSection),
  footnotes: z.array(Footnote),
  mode: z.string(),
})
export type Report = z.infer<typeof Report>

export const Outline = z.object({
  title: z.string(),
  slides: z.array(z.object({ title: z.string(), bullets: z.array(z.string()), notes: z.array(Item) })),
  footnotes: z.array(Footnote),
  mode: z.string(),
})
export type Outline = z.infer<typeof Outline>

export const CardsMade = z.object({
  deck: z.string(),
  proposals: z.array(z.string()),
  merges: z.array(z.string()),
  dropped: z.number(),
  seen_before: z.number(),
  accepted: z.boolean(),
  text: z.string(),
})
export type CardsMade = z.infer<typeof CardsMade>

/** The selection the page builds (02 §2.1). */
export type Selection =
  | { kind: 'search'; query: string }
  | { kind: 'space'; spaceId: string }
  | { kind: 'period'; from: string; to: string }

/** Is the selection complete enough to resolve? */
export function ready(sel: Selection): boolean {
  if (sel.kind === 'search') return sel.query.trim().length >= 2
  if (sel.kind === 'space') return sel.spaceId !== ''
  return /^\d{4}-\d{2}-\d{2}$/.test(sel.from) && /^\d{4}-\d{2}-\d{2}$/.test(sel.to) && sel.from < sel.to
}

/** The tiles of 08 §5.22, in its order, with the one-line hint under the name. */
export const TILES: readonly { key: string; name: string; hint: string }[] = [
  { key: 'audio', name: 'Audio briefing', hint: 'A spoken briefing with chapters' },
  { key: 'mindmap', name: 'Mind map', hint: 'Topics as a radial map' },
  { key: 'cards', name: 'Cards', hint: 'Proposals for Learn' },
  { key: 'quiz', name: 'Quiz', hint: 'Questions with sources' },
  { key: 'timeline', name: 'Timeline', hint: 'What happened when' },
  { key: 'report', name: 'Report', hint: 'Seven sections, every line sourced' },
  { key: 'outline', name: 'Outline', hint: 'Slides as Markdown' },
]

/** The short estimate under a tile: "~2 s · on this Mac", or why it cannot run. */
export function tileLine(e: Estimate | undefined, format = ''): string {
  if (e === undefined) return ''
  // without a model the briefing is not written here (02 test 27), but Notebooks reads a script
  // made by rules aloud with this Mac's own voice; the tile says so and takes you there (G12)
  if (e.needs_model !== null && format === 'audio') return 'Needs an AI model · Notebooks reads it'
  if (e.needs_model !== null) return 'Needs an AI model'
  const where = e.target.startsWith('No AI') ? 'on this Mac' : e.target
  return `~${String(e.seconds)} s · ${where}`
}

/** The tombstone or edit line of a footnote (02 §2.3), or null when it is live. */
export function liveNote(live: readonly LiveRef[], n: number): LiveRef | null {
  const l = live.find((x) => x.n === n)
  return l === undefined || l.state === 'live' ? null : l
}

/** Format key → the name on its tile. */
export function formatName(key: string): string {
  return TILES.find((t) => t.key === key)?.name ?? key
}

/** Words of a bullet (≤ 12 by 02 §6.8). */
export function words(s: string): number {
  return s
    .replace(/…$/, '')
    .split(/\s+/)
    .filter((w) => w !== '').length
}
