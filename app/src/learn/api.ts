// Learn → Cards (spec/15 Part A): the shapes of the service's `/api/learn/*` answers (docs/api/learn.md)
// and the calls the Cards tab, the review screen and the proposals use. Parsed with zod, as every page.
import { z } from 'zod'
import { ApiError, getJson, sendConfirmed, sendJson } from '../lib/api'

export const Deck = z.object({
  id: z.string(),
  name: z.string(),
  parent_id: z.string().nullable(),
  filtered: z.boolean(),
  new_count: z.number(),
  learn_count: z.number(),
  review_count: z.number(),
  total: z.number(),
})
export type Deck = z.infer<typeof Deck>

export const Decks = z.object({ decks: z.array(Deck), proposals: z.number(), due: z.number() })
export type Decks = z.infer<typeof Decks>

export const CardState = z.object({
  state: z.enum(['new', 'learning', 'review', 'relearning']),
  due_at: z.number().nullable(),
  step: z.number(),
  stability: z.number().nullable(),
  difficulty: z.number().nullable(),
  interval_days: z.number(),
  ease: z.number().nullable(),
  reps: z.number(),
  lapses: z.number(),
  last_review_at: z.number().nullable(),
  leech: z.boolean(),
})
export type CardState = z.infer<typeof CardState>

export const Source = z.object({
  kind: z.string(),
  id: z.string(),
  label: z.string(),
  title: z.string(),
  at: z.number(),
})
export type Source = z.infer<typeof Source>

export const Rendered = z.object({
  card_id: z.string(),
  note_id: z.string(),
  deck: z.string(),
  note_type: z.string(),
  kind: z.string(),
  question: z.string(),
  answer: z.string(),
  css: z.string(),
  type_answer: z.string().nullable(),
  intervals: z.tuple([z.string(), z.string(), z.string(), z.string()]),
  source: Source.nullable(),
  card: CardState,
  flag: z.number(),
  comment: z.string().nullable(),
  tags: z.string(),
  fields: z.array(z.tuple([z.string(), z.string()])),
})
export type Rendered = z.infer<typeof Rendered>

export const Counts = z.object({ new: z.number(), learn: z.number(), review: z.number(), total: z.number() })
export type Counts = z.infer<typeof Counts>

export const Study = z.object({ card: Rendered.nullable(), counts: Counts, cram: z.boolean() })
export type Study = z.infer<typeof Study>

export const Answered = z.object({
  review_id: z.string(),
  card: CardState,
  leech: z.boolean(),
  suggestion: z.string().nullable(),
  buried: z.array(z.string()),
})
export type Answered = z.infer<typeof Answered>

export const Proposal = z.object({
  id: z.string(),
  note_type: z.string(),
  deck: z.string(),
  fields: z.array(z.string()),
  front: z.string(),
  back: z.string(),
  source: Source.nullable(),
  quote: z.string().nullable(),
  duplicate_of: z.string().nullable(),
  similarity: z.number().nullable(),
  quality: z.unknown(),
  created_at: z.number(),
})
export type Proposal = z.infer<typeof Proposal>

export const Stats = z.object({
  period_days: z.number(),
  today: z.object({
    studied: z.number(),
    seconds: z.number(),
    retention: z.number().nullable(),
    new: z.number(),
  }),
  retention: z.number().nullable(),
  reviews: z.number(),
  forecast: z.array(z.number()),
  calendar: z.record(z.string(), z.number()),
  intervals: z.array(z.tuple([z.string(), z.number()])),
  decks: z.array(z.object({ deck: z.string(), reviews: z.number(), retention: z.number() })),
  minutes: z.array(z.number()),
  streak: z.number(),
  states: z.record(z.string(), z.number()),
  text: z.string(),
})
export type Stats = z.infer<typeof Stats>

export const SearchRow = z.object({
  id: z.string(),
  note_id: z.string(),
  deck: z.string(),
  front: z.string(),
  state: z.string(),
  due_at: z.number().nullable(),
  interval_days: z.number(),
  stability: z.number().nullable(),
  lapses: z.number(),
  reps: z.number(),
  suspended: z.boolean(),
  flag: z.number(),
  leech: z.boolean(),
})
export type SearchRow = z.infer<typeof SearchRow>

export const Options = z.object({
  options: z
    .object({
      learn_steps: z.array(z.number()),
      relearn_steps: z.array(z.number()),
      new_per_day: z.number(),
      reviews_per_day: z.number(),
      leech_threshold: z.number(),
      bury_siblings: z.boolean(),
      fuzz: z.boolean(),
    })
    .loose(),
  algo: z.enum(['fsrs', 'sm2']),
  retention: z.number(),
  params: z.array(z.number()),
  filtered: z.unknown(),
  optimize: z.object({
    reviews: z.number(),
    needed: z.number(),
    optimized_at: z.number().nullable(),
    log_loss_before: z.number().nullable(),
    log_loss_after: z.number().nullable(),
  }),
})
export type Options = z.infer<typeof Options>

export const LearnSettings = z.object({
  rollover_hour: z.number(),
  lessons_to_cards: z.boolean(),
  ankiconnect: z.object({ enabled: z.boolean(), port: z.number() }),
  ankiconnect_key: z.string().nullable(),
  ankiconnect_actions: z.array(z.string()),
})
export type LearnSettings = z.infer<typeof LearnSettings>

const Ok = z.looseObject({})

export const learnApi = {
  decks: () => getJson(Decks, '/api/learn/decks'),
  study: (deck: string, cram: boolean) =>
    getJson(Study, `/api/learn/study/${encodeURIComponent(deck)}${cram ? '?cram=true' : ''}`),
  answer: (card: string, rating: number, durationMs: number, cram: boolean) =>
    sendJson(Answered, '/api/learn/answer', { card, rating, duration_ms: durationMs, cram }),
  undo: () => sendJson(z.object({ card: z.string().nullable() }), '/api/learn/undo', {}),
  cardAction: (id: string, action: string, body: unknown = {}) =>
    sendJson(Ok, `/api/learn/cards/${encodeURIComponent(id)}/${action}`, body),
  updateNote: (id: string, fields: string[], tags?: string) =>
    sendJson(Ok, `/api/learn/notes/${encodeURIComponent(id)}`, { fields, tags }, 'PUT'),
  addNote: (noteType: string, deckId: string, fields: string[], tags: string) =>
    sendJson(Ok, '/api/learn/notes', { note_type: noteType, deck_id: deckId, fields, tags }),
  createDeck: (name: string) => sendJson(z.object({ id: z.string() }), '/api/learn/decks', { name }),
  createFiltered: (name: string, search: string, reschedule: boolean) =>
    sendJson(z.object({ id: z.string() }), '/api/learn/filtered', { name, search, limit: 100, reschedule }),
  deleteDeck: (id: string) => sendJson(Ok, `/api/learn/decks/${encodeURIComponent(id)}`, {}, 'DELETE'),
  options: (id: string) => getJson(Options, `/api/learn/decks/${encodeURIComponent(id)}/options`),
  setOptions: (id: string, body: unknown) =>
    sendJson(Ok, `/api/learn/decks/${encodeURIComponent(id)}/options`, body, 'PUT'),
  optimize: (id: string) => sendJson(Ok, `/api/learn/decks/${encodeURIComponent(id)}/optimize`, {}),
  proposals: () => getJson(z.object({ proposals: z.array(Proposal) }), '/api/learn/proposals'),
  propose: (id: string, action: 'accept' | 'reject' | 'merge') =>
    sendJson(Ok, `/api/learn/proposals/${encodeURIComponent(id)}/${action}`, {}),
  editProposal: (id: string, fields: string[]) =>
    sendJson(Ok, `/api/learn/proposals/${encodeURIComponent(id)}`, { fields }, 'PUT'),
  settings: () => getJson(LearnSettings, '/api/learn/settings'),
  setSettings: (body: unknown) => sendConfirmed(Ok, '/api/learn/settings', body, 'PUT'),
  stats: (period: number) => getJson(Stats, `/api/learn/stats?period=${String(period)}`),
  search: (q: string) =>
    getJson(
      z.object({ cards: z.array(SearchRow), total: z.number(), all: z.number().optional() }),
      `/api/learn/search?q=${encodeURIComponent(q)}&limit=200`,
    ),
}

/** Upload a package (`.apkg`, `.colpkg`) as the request body. */
export async function importPackage(file: File): Promise<Record<string, unknown>> {
  const t = window.__CORTEX_API__?.token
  const h: Record<string, string> = { 'Content-Type': 'application/octet-stream' }
  if (t !== undefined) h['x-cortex-token'] = t
  let res: Response
  try {
    res = await fetch(
      `${window.__CORTEX_API__?.url ?? ''}/api/learn/import?name=${encodeURIComponent(file.name)}`,
      {
        method: 'POST',
        headers: h,
        body: await file.arrayBuffer(),
      },
    )
  } catch {
    throw new ApiError('CORTEX_UNAVAILABLE', 'The CORTEX service is not running.')
  }
  const body: unknown = await res.json().catch(() => null)
  if (!res.ok) {
    const m = (body as { error?: { message?: string } } | null)?.error?.message
    throw new ApiError('IMPORT_FAILED', m ?? `HTTP ${String(res.status)}`)
  }
  return (body ?? {}) as Record<string, unknown>
}

/** Import CSV/TSV text (first row as column names when `header`). */
export function importCsv(text: string, name: string, deck: string, header: boolean): Promise<unknown> {
  return sendJson(Ok, '/api/learn/import/csv', { text, name, options: { deck, header } })
}

/** The export URL of a deck (downloaded with the token by `downloadExport`). */
export async function downloadExport(deck: Deck): Promise<void> {
  const t = window.__CORTEX_API__?.token
  const h: Record<string, string> = {}
  if (t !== undefined) h['x-cortex-token'] = t
  const res = await fetch(
    `${window.__CORTEX_API__?.url ?? ''}/api/learn/decks/${encodeURIComponent(deck.id)}/export`,
    {
      headers: h,
    },
  )
  if (!res.ok) throw new ApiError('EXPORT_FAILED', `HTTP ${String(res.status)}`)
  const blob = await res.blob()
  const a = document.createElement('a')
  a.href = URL.createObjectURL(blob)
  a.download = `${deck.name.replaceAll('::', ' - ')}.apkg`
  a.click()
  window.setTimeout(() => {
    URL.revokeObjectURL(a.href)
  }, 5000)
}
