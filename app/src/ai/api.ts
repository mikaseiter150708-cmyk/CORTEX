// Typed client of the routes Your AI uses. Shapes: `POST /api/ask` (05 §19, the recall branch's
// `AskAnswer`), `POST /api/tools/{name}` (07 §7 "Tools": the app's own AI calls its commands there
// with `client = "app"`), `POST /api/recall-log/{id}/feedback` (05 §18.12), `POST /api/viz/nums`
// (record ids → record numbers for the canvas, `p4ui_api.rs`).
import { z } from 'zod'
import { sendJson } from '../lib/api'
import { AskAnswer, TableAnswer, ToolAnswer } from './model'

export function ask(question: string, worldKnowledge: boolean): Promise<AskAnswer> {
  return sendJson(AskAnswer, '/api/ask', {
    question,
    client: 'app',
    channel: 'ui',
    world_knowledge: worldKnowledge,
  })
}

/** The answer beside "show me everything about …" (`POST /api/viz/show`): how many of the topic's
 *  entries the window lit in its period, the first and the last, five sources in date order inside
 *  it. Nothing goes to an AI. */
export function showAnswer(topic: string, range: [number, number] | null): Promise<AskAnswer> {
  return sendJson(AskAnswer, '/api/viz/show', range === null ? { topic } : { topic, range })
}

/** "Save as note" (08 §3.15): the answer as a note in the record, in the AI's name (never as the
 *  person's words). */
export function saveNote(text: string): Promise<unknown> {
  return sendJson(z.object({}).loose(), '/api/add', {
    text,
    kind: 'answer',
    as_machine: true,
    client: 'Your AI',
  })
}

/** A write tool of 07 §2.8 for the app's own AI (`edit_entry`, `merge_folders`, `refresh_stale_notes`, `undo`). */
export function tool(name: string, input: Record<string, unknown>): Promise<ToolAnswer> {
  return sendJson(ToolAnswer, `/api/tools/${encodeURIComponent(name)}?client=app`, input)
}

export function buildTable(across: string, down: string): Promise<TableAnswer> {
  return sendJson(TableAnswer, '/api/tools/build_table?client=app', { across, down, form: 'table' })
}

const Feedback = z.object({ ok: z.boolean() }).loose()

export function feedback(recallId: string, helpful: boolean): Promise<unknown> {
  return sendJson(Feedback, `/api/recall-log/${encodeURIComponent(recallId)}/feedback`, { helpful })
}

const Nums = z.object({ nums: z.record(z.string(), z.number()) })

/** Record numbers of record ids (the canvas knows records by number). */
export async function recordNums(ids: readonly string[]): Promise<Record<string, number>> {
  if (ids.length === 0) return {}
  return (await sendJson(Nums, '/api/viz/nums', { ids: ids.slice(0, 200) })).nums
}

/** The table axes of 07 §2.8.6 (`Axis`) for words a person uses. */
export function axisOf(words: string): string {
  const w = words.toLowerCase().trim()
  if (/^(months?|monthly)$/.test(w)) return 'time:month'
  if (/^(weeks?|weekly)$/.test(w)) return 'time:week'
  if (/^(days?|daily)$/.test(w)) return 'time:day'
  if (/^projects?$/.test(w)) return 'project'
  if (/^folders?$/.test(w)) return 'folder'
  if (/^spaces?$/.test(w)) return 'space'
  if (/^sources?$/.test(w)) return 'source'
  if (/^(speakers?|who)$/.test(w)) return 'speaker'
  if (/^kinds?$/.test(w)) return 'kind'
  if (/^authors?$/.test(w)) return 'author'
  return w
}
