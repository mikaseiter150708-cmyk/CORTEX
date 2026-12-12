// Carry over (spec 25): a conversation taken to another AI. The shapes of the service's answers and
// the pure functions over them. The block is the `<cortex_memory source="carry_over">` text of
// `POST /api/tools/recall` (mode `carry_over`); the sheet shows exactly that text, line by line, and
// only styles it (labels, refs as chips) — what is shown is what is copied.
import { z } from 'zod'

export const Suggestion = z.object({
  id: z.string(),
  title: z.string(),
  source: z.string(),
  source_kind: z.string(),
  last_human_at: z.number(),
  resting: z.boolean(),
  mcp: z.boolean(),
  space_id: z.string().nullable().optional(),
})
export type Suggestion = z.infer<typeof Suggestion>

export const Suggestions = z.object({
  conversations: z.array(Suggestion),
  allow_copy: z.boolean(),
})
export type Suggestions = z.infer<typeof Suggestions>

export const Block = z
  .object({
    recall: z.string(),
    packed: z.string(),
    tokens: z.number(),
    hidden: z.object({ count: z.number(), reason: z.string() }).nullable().optional(),
    carry: z
      .object({
        conversation: z.string(),
        title: z.string().nullable(),
        source: z.string(),
        source_kind: z.string(),
        resting: z.boolean(),
        mcp_source: z.boolean(),
        last_words: z.array(z.string()),
        open: z.array(z.string()),
      })
      .optional(),
  })
  .loose()
export type Block = z.infer<typeof Block>

export const Plan = z.object({
  conversation: z.string(),
  steps: z.array(z.string()),
  mode: z.string(),
  records: z.number(),
  tokens: z.number(),
  cost_usd: z.number(),
  suggest_wrap_up: z.boolean(),
  line: z.string(),
})
export type Plan = z.infer<typeof Plan>

export const PlanAnswer = z.object({
  plan: Plan,
  queued: z.boolean().optional(),
  jobs: z.array(z.string()).optional(),
})
export type PlanAnswer = z.infer<typeof PlanAnswer>

/** The refresh steps in plain words (the service names its jobs; the person never sees those). */
const STEP_WORDS: Record<string, string> = {
  classify: 'sort the entries',
  detect_lessons: 'find corrections',
  merge_lessons: 'update your lessons',
  extract_prefs_decisions: 'note preferences and decisions',
  extract_directions: 'note open questions and plans',
}

/** "Steps: sort the entries, find corrections, …" — one plain phrase per step, in order. */
export function stepWords(steps: readonly string[]): string {
  return steps.map((x) => STEP_WORDS[x] ?? x.replace(/_/g, ' ')).join(', ')
}

/** One piece of a line: plain text, or a reference shown as a chip (the characters stay the same). */
export interface Piece {
  text: string
  ref: boolean
}

/** One line of the block as the sheet draws it. */
export interface Line {
  /** `head` (the opening or closing tag), `label` (FROM, LAST WORDS …), `mark` (not processed), `item`. */
  kind: 'head' | 'label' | 'mark' | 'item'
  pieces: Piece[]
}

const REF = /\[(?:src: [^\]]+|[LPDXCO]:[A-Za-z0-9]+)\]/g

/** Split a line at its references. Joining the pieces gives the line back, character for character. */
export function piecesOf(line: string): Piece[] {
  const out: Piece[] = []
  let at = 0
  REF.lastIndex = 0
  for (let m = REF.exec(line); m !== null; m = REF.exec(line)) {
    if (m.index > at) out.push({ text: line.slice(at, m.index), ref: false })
    out.push({ text: m[0], ref: true })
    at = m.index + m[0].length
  }
  if (at < line.length || out.length === 0) out.push({ text: line.slice(at), ref: false })
  return out
}

export const NOT_PROCESSED = 'not yet processed – the last part is quoted, not summarised'

/** The block as lines for the sheet. `linesOf(t).map(join).join('\n') === t` always holds. */
export function linesOf(text: string): Line[] {
  return text.split('\n').map((l) => {
    const kind: Line['kind'] =
      l.startsWith('<cortex_memory') || l.startsWith('</cortex_memory')
        ? 'head'
        : l === NOT_PROCESSED
          ? 'mark'
          : /^[A-Z][A-Z ]+(?: \(.*\))?:$/.test(l)
            ? 'label'
            : 'item'
    return { kind, pieces: piecesOf(l) }
  })
}

/** A line back as text. */
export function join(l: Line): string {
  return l.pieces.map((p) => p.text).join('')
}

/** The label of a section header without its explanation: `LAST WORDS (verbatim, …):` → `LAST WORDS`. */
export function labelWord(line: string): string {
  return line.replace(/ \(.*\)/, '').replace(/:$/, '')
}

/** Content lines (`- …`) that carry no reference: there must be none (spec 25 §3). */
export function linesWithoutRef(text: string): string[] {
  return text
    .split('\n')
    .filter((l) => l.startsWith('- '))
    .filter((l) => !/\]\s*$/.test(l) || piecesOf(l).every((p) => !p.ref))
}

/** Which AI a sentence names ("carry this over to Claude" → `Claude`), or null. */
export function targetOf(sentence: string): string | null {
  const m = /\b(?:over\s+)?to\s+([A-Za-z][\w .-]{0,30}?)\s*[.!?]*$/i.exec(sentence.trim())
  if (m === null) return null
  const t = (m[1] ?? '').trim()
  return t === '' ? null : t
}

/** Can this target fetch the block itself (MCP)? Then copying is not needed (spec 25 §5). */
export function targetHasMcp(target: string | null): boolean {
  if (target === null) return false
  return /\b(claude code|codex|gemini cli|cursor|windsurf|claude desktop)\b/i.test(target)
}
