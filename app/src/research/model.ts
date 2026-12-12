// Research (02 §7, 08 §5.23): the shapes `/api/research` answers with (`docs/api/research.md`) and the
// pure helpers of the page — the markers of a sentence, its citations, the preview line.
import { z } from 'zod'

export const Cite = z.object({ kind: z.string(), ref: z.string() })
export type Cite = z.infer<typeof Cite>
export const Against = z.object({ kind: z.string(), id: z.string(), title: z.string(), reason: z.string() })
export const Sentence = z.object({
  text: z.string(),
  cites: z.array(Cite),
  mark: z.string(),
  against: Against.nullable(),
})
export type Sentence = z.infer<typeof Sentence>
export const OwnSource = z.object({
  kind: z.string(),
  id: z.string(),
  label: z.string(),
  date: z.string(),
  quote: z.string(),
  speaker: z.string().nullable(),
})
export type OwnSource = z.infer<typeof OwnSource>
export const WebSource = z.object({
  n: z.number(),
  url: z.string(),
  domain: z.string(),
  title: z.string(),
  fetched_at: z.number(),
  quote: z.string(),
})
export type WebSource = z.infer<typeof WebSource>
export const Answer = z.object({
  question: z.string(),
  depth: z.string(),
  mode: z.string(),
  model: z.string().nullable(),
  web_used: z.boolean(),
  offline: z.boolean(),
  notice: z.string().nullable(),
  code: z.string().nullable(),
  sentences: z.array(Sentence),
  own: z.array(OwnSource),
  web: z.array(WebSource),
  sent_queries: z.array(z.string()),
  provider: z.string().nullable(),
  local_only: z.number(),
  dropped: z.number(),
})
export type Answer = z.infer<typeof Answer>
export const Run = z.object({
  id: z.string(),
  created_at: z.number(),
  note_id: z.string().nullable(),
  answer: Answer,
})
export type Run = z.infer<typeof Run>
export const RunOne = z.object({ run: Run })
export const RunList = z.object({
  runs: z.array(
    z.object({
      id: z.string(),
      created_at: z.number(),
      note_id: z.string().nullable(),
      question: z.string(),
      depth: z.string(),
      web_used: z.boolean(),
      own: z.number(),
      web: z.number(),
      contradictions: z.number(),
    }),
  ),
})
export type RunRow = z.infer<typeof RunList>['runs'][number]
export const Preview = z.object({
  queries: z.array(z.string()),
  search: z.string().nullable(),
  ai: z.string(),
  web_ready: z.boolean(),
  why_not: z.string().nullable(),
  removed: z.array(z.string()),
})
export type Preview = z.infer<typeof Preview>
export const PreviewOne = z.object({ preview: Preview })

/** The badge of a sentence (08 §5.23). */
export function badge(mark: string): string {
  switch (mark) {
    case 'known':
      return 'KNOWN'
    case 'new':
      return 'NEW'
    case 'contradicts_decision':
      return 'CONTRADICTS A DECISION'
    default:
      return 'CONTRADICTS A DEAD END'
  }
}

/** A sentence without its markers, and its citations in order (`[own:rec_…]`, `[web:3]`). */
export function parts(s: Sentence): { text: string; own: string[]; web: number[] } {
  const own: string[] = []
  const web: number[] = []
  for (const c of s.cites) {
    if (c.kind === 'own') own.push(c.ref)
    else web.push(Number(c.ref))
  }
  return { text: s.text.replace(/\s*\[(own|web):[^\]]+\]/g, '').trim(), own, web }
}

/** What would leave, in one line: `search: “sync server database” → SearXNG at … · synthesis: No AI`. */
export function previewLine(p: Preview): string {
  if (!p.web_ready) return p.why_not ?? 'Web search is off.'
  const q = p.queries.map((x) => `“${x}”`).join(', ')
  return `Would send ${q} to ${p.search ?? 'the search service'} · synthesis: ${p.ai}`
}

/** The number of an own source in the FROM YOUR RECORD list (1-based), or 0. */
export function ownNumber(own: readonly OwnSource[], id: string): number {
  return own.findIndex((o) => o.id === id) + 1
}
