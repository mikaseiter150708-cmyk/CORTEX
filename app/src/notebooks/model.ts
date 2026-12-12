// Notebooks (spec 15 Part B): the shapes the service answers with (`docs/api/notebooks.md`) and the
// pure helpers of the page — footnote markers in an answer, the radial mind map layout, labels.
import { z } from 'zod'

export const Source = z.object({
  type: z.string(),
  id: z.string(),
  enabled: z.boolean(),
  added_at: z.number(),
  label: z.string(),
  units: z.number(),
  missing: z.boolean(),
  date: z.string().optional(),
})
export type Source = z.infer<typeof Source>

export const OutputInfo = z.object({
  id: z.string(),
  kind: z.string(),
  title: z.string().nullable(),
  created_at: z.number(),
})
export type OutputInfo = z.infer<typeof OutputInfo>

export const Notebook = z.object({
  id: z.string(),
  title: z.string(),
  description: z.string().nullable(),
  created_at: z.number(),
  updated_at: z.number(),
  sources: z.array(Source),
  outputs: z.array(OutputInfo),
})
export type Notebook = z.infer<typeof Notebook>
export const NotebookOne = z.object({ notebook: Notebook })

export const Summary = z.object({
  id: z.string(),
  title: z.string(),
  description: z.string().nullable(),
  sources: z.number(),
  enabled: z.number(),
  outputs: z.number(),
  updated_at: z.number(),
})
export type Summary = z.infer<typeof Summary>
export const SummaryList = z.object({ notebooks: z.array(Summary) })

export const Footnote = z.object({
  n: z.number(),
  source_type: z.string(),
  source_id: z.string(),
  label: z.string(),
  unit_type: z.string(),
  unit_id: z.string(),
  quote: z.string(),
  start_char: z.number(),
  end_char: z.number(),
  date: z.string().nullable(),
  claimed: z.boolean(),
  speaker: z.string().nullable(),
  page: z.number().nullable(),
  time_ms: z.number().nullable(),
})
export type Footnote = z.infer<typeof Footnote>

export const ChatAnswer = z.object({
  question: z.string(),
  answer: z.string(),
  mode: z.string(),
  found: z.boolean(),
  footnotes: z.array(Footnote),
  sources_read: z.number(),
  passages_read: z.number(),
  uncited: z.array(z.string()),
  removed_markers: z.number(),
  model: z.string().nullable(),
  refused: z.string().nullable(),
  suggested: z.array(z.string()),
  latency_ms: z.number(),
})
export type ChatAnswer = z.infer<typeof ChatAnswer>
export const Interrupted = z.object({ answer: ChatAnswer, resume_at: z.number() })

/** How an output was made (D-081): by the model, or laid out by rules, with the reason. */
export const Made = z.object({ by: z.string(), model: z.string().optional(), note: z.string() })
export type Made = z.infer<typeof Made>

/** What the built-in AI can do now (`GET /api/builtin`, the parts this page needs). */
export const BuiltinStatus = z.object({
  ask_on_model: z.boolean().optional(),
  test_build: z.boolean().optional(),
  model: z.string().nullable().optional(),
})

export const Item = z.object({ label: z.string().optional(), text: z.string(), refs: z.array(z.number()) })
export type Item = z.infer<typeof Item>
export const Doc = z.object({
  kind: z.string(),
  title: z.string(),
  intro: z.string(),
  sections: z.array(z.object({ heading: z.string(), items: z.array(Item) })),
  footnotes: z.array(Footnote),
  research: z.array(z.object({ question: z.string(), needs_consent: z.boolean() })).optional(),
  mode: z.string(),
  made: Made.optional(),
})
export type Doc = z.infer<typeof Doc>

export interface MindNode {
  id: string
  label: string
  weight: number
  refs: number[]
  question: string
  children: MindNode[]
}
export const MindNode: z.ZodType<MindNode> = z.lazy(() =>
  z.object({
    id: z.string(),
    label: z.string(),
    weight: z.number(),
    refs: z.array(z.number()),
    question: z.string(),
    children: z.array(MindNode),
  }),
)
export const MindMap = z.object({
  title: z.string(),
  root: MindNode,
  nodes: z.number(),
  footnotes: z.array(Footnote),
  made: Made.optional(),
})
export type MindMap = z.infer<typeof MindMap>

export const Deck = z.object({
  title: z.string(),
  slides: z.array(
    z.object({
      title: z.string(),
      bullets: z.array(Item),
      chart: z.object({ title: z.string(), bars: z.array(z.tuple([z.string(), z.number()])) }).optional(),
    }),
  ),
  footnotes: z.array(Footnote),
  made: Made.optional(),
})
export type Deck = z.infer<typeof Deck>

export const ScriptLine = z.object({
  i: z.number(),
  voice: z.string(),
  chapter: z.number(),
  text: z.string(),
  refs: z.array(z.number()),
  statement: z.boolean(),
  start_ms: z.number().optional(),
  end_ms: z.number().optional(),
})
export type ScriptLine = z.infer<typeof ScriptLine>
export const Script = z.object({
  title: z.string(),
  options: z.object({ minutes: z.number(), tone: z.string(), language: z.string() }),
  target_words: z.number(),
  words: z.number(),
  chapters: z.array(z.string()),
  lines: z.array(ScriptLine),
  footnotes: z.array(Footnote),
  voice: z.object({
    engine: z.string(),
    options: z.array(z.string()),
    calls_made: z.number(),
    note: z.string(),
  }),
  short: z.boolean(),
  file: z.string().optional(),
  duration_ms: z.number().optional(),
  made: Made.optional(),
})
export type Script = z.infer<typeof Script>

export const Quiz = z.object({
  title: z.string(),
  questions: z.array(
    z.object({
      i: z.number(),
      kind: z.string(),
      prompt: z.string(),
      options: z.array(z.string()),
      answer: z.string(),
      refs: z.array(z.number()),
    }),
  ),
  footnotes: z.array(Footnote),
  made: Made.optional(),
})
export type Quiz = z.infer<typeof Quiz>
export const QuizResult = z.object({
  attempt_id: z.string(),
  score: z.number(),
  total: z.number(),
  summary: z.string(),
  results: z.array(
    z.object({
      i: z.number(),
      given: z.string(),
      answered: z.boolean().optional(),
      correct: z.boolean(),
      expected: z.string(),
      graded_by: z.string(),
      source: Footnote.nullable(),
    }),
  ),
})
export type QuizResult = z.infer<typeof QuizResult>

export const Output = z.object({
  id: z.string(),
  notebook_id: z.string(),
  kind: z.string(),
  title: z.string().nullable(),
  options: z.unknown(),
  body: z.unknown(),
  model: z.string().nullable(),
  created_at: z.number(),
})
export type Output = z.infer<typeof Output>
export const OutputOne = z.object({ output: Output })

export const SourceGuides = z.object({
  guides: z.array(
    z.object({
      type: z.string(),
      id: z.string(),
      label: z.string(),
      enabled: z.boolean(),
      units: z.number(),
      summary: z.array(Item),
      topics: z.array(z.string()),
      questions: z.array(z.string()),
    }),
  ),
  footnotes: z.array(Footnote),
})
export type SourceGuides = z.infer<typeof SourceGuides>

export const Candidate = z.object({ type: z.string(), id: z.string(), label: z.string(), detail: z.string() })
export type Candidate = z.infer<typeof Candidate>
export const Candidates = z.object({ candidates: z.array(Candidate) })

export const CardSuggestion = z.object({
  note_type: z.string(),
  front: z.string(),
  back: z.string(),
  quote: z.string(),
  notebook_id: z.string(),
  source_type: z.string(),
  source_id: z.string(),
  unit_type: z.string(),
  unit_id: z.string(),
  start_char: z.number(),
  end_char: z.number(),
})
export type CardSuggestion = z.infer<typeof CardSuggestion>
export const Cards = z.object({ cards: z.array(CardSuggestion) })

export const Unit = z.object({
  unit: z.object({
    source_type: z.string(),
    source_id: z.string(),
    unit_type: z.string(),
    unit_id: z.string(),
    label: z.string(),
    text: z.string(),
    at: z.number(),
    claimed: z.boolean(),
    speaker: z.string().nullable(),
    page: z.number().nullable(),
    time_ms: z.number().nullable(),
  }),
})
export type Unit = z.infer<typeof Unit>['unit']

export const Exported = z.object({
  export: z.object({ folder: z.string(), path: z.string(), files: z.array(z.string()), bytes: z.number() }),
})

/** The studio tiles (08 §5.22, 15 B2), in order. `kind` is the API name of `/studio/{kind}`. */
export const TILES: readonly { kind: string; label: string; hint: string }[] = [
  { kind: 'guide', label: 'Source guide', hint: 'Summary, topics and questions per source' },
  { kind: 'study_guide', label: 'Study guide', hint: 'Main points, key terms, questions' },
  { kind: 'faq', label: 'FAQ', hint: 'Questions asked in your sources, with the answers' },
  { kind: 'timeline', label: 'Timeline', hint: 'Every entry by date' },
  { kind: 'briefing', label: 'Briefing', hint: 'Key points, decisions, open questions' },
  { kind: 'compare', label: 'Compare', hint: 'Two sources side by side' },
  { kind: 'gaps', label: 'What is missing?', hint: 'Open questions, gaps in time' },
  { kind: 'mindmap', label: 'Mind map', hint: 'The topics as a radial map' },
  { kind: 'slides', label: 'Slides', hint: 'An outline with charts from the data' },
  { kind: 'audio', label: 'Audio overview', hint: 'Read aloud by this Mac, with the transcript' },
  { kind: 'quiz', label: 'Quiz', hint: 'Multiple choice and short answers' },
  { kind: 'cards', label: 'Cards', hint: 'Suggestions for Learn' },
]

const STORED: Record<string, string> = { guide: 'study_guide' }

/** API kind of a stored output kind (`guide` → `study_guide`). */
export function apiKind(stored: string): string {
  return STORED[stored] ?? stored
}

/** Words for a stored output kind. */
export function kindLabel(stored: string): string {
  const k = apiKind(stored)
  return TILES.find((t) => t.kind === k)?.label ?? k
}

/** Words for a source type. */
export function typeLabel(t: string): string {
  const L: Record<string, string> = {
    record: 'Entry',
    conversation: 'Conversation',
    note: 'Note',
    lesson: 'Lesson',
    file: 'File',
    audio: 'Audio',
    folder: 'Folder',
  }
  return L[t] ?? t
}

/** A part of an answer: text, or a footnote marker. */
export type Part = { text: string } | { n: number }

/** Split `"… [1] … [2]"` into text and markers; markers that name no footnote stay text. */
export function splitMarkers(text: string, known: readonly number[]): Part[] {
  const out: Part[] = []
  const re = /\[(\d{1,3})\]/g
  let last = 0
  for (let m = re.exec(text); m !== null; m = re.exec(text)) {
    const n = Number(m[1])
    if (!known.includes(n)) continue
    if (m.index > last) out.push({ text: text.slice(last, m.index) })
    out.push({ n })
    last = m.index + m[0].length
  }
  if (last < text.length) out.push({ text: text.slice(last) })
  return out
}

/** A node placed on the radial map. */
export interface Placed {
  node: MindNode
  depth: number
  x: number
  y: number
  parent: Placed | null
}

/** Radial layout (02 §6.3): the root in the middle, topics on a ring, sub-topics on an outer ring
 *  within their topic's sector. Positions in a `size × size` box. */
export function radial(root: MindNode, size: number): Placed[] {
  const c = size / 2
  const r1 = size * 0.25
  const r2 = size * 0.43
  const top: Placed = { node: root, depth: 0, x: c, y: c, parent: null }
  const out: Placed[] = [top]
  const n = root.children.length
  root.children.forEach((b, i) => {
    const a = -Math.PI / 2 + (i / Math.max(1, n)) * Math.PI * 2
    const pb: Placed = { node: b, depth: 1, x: c + r1 * Math.cos(a), y: c + r1 * Math.sin(a), parent: top }
    out.push(pb)
    const k = b.children.length
    const span = (Math.PI * 2) / Math.max(1, n)
    b.children.forEach((ch, j) => {
      const aa = a + (k === 1 ? 0 : ((j - (k - 1) / 2) / k) * span * 0.8)
      out.push({ node: ch, depth: 2, x: c + r2 * Math.cos(aa), y: c + r2 * Math.sin(aa), parent: pb })
    })
  })
  return out
}

/** A card front as the person reads it: every cloze `{{c1::…}}` shows as "[…]" (critic round 2 G2:
 *  no raw cloze marks). */
export function clozeFront(front: string): string {
  return front.replace(
    /\{\{c\d+::((?:(?!\}\}).)*?)(?:::((?:(?!\}\}).)*?))?\}\}/g,
    (_m, _a: string, hint?: string) => (hint === undefined || hint === '' ? '[…]' : `[${hint}]`),
  )
}

/** Where a node's label sits. */
export interface LabelPos {
  x: number
  y: number
  anchor: 'start' | 'middle' | 'end'
  /** The node's dot radius. */
  r: number
}

interface Box {
  x0: number
  x1: number
  y0: number
  y1: number
}

const hit = (a: Box, b: Box): boolean => a.x0 < b.x1 && b.x0 < a.x1 && a.y0 < b.y1 && b.y0 < a.y1

/** The dot radius of a placed node. */
export function dotRadius(p: Placed): number {
  return p.depth === 0 ? 7 : p.depth === 1 ? 4 + Math.min(4, Math.sqrt(p.node.weight)) : 3
}

/** The label box of a node (SVG units; `charW` is the mean letter width, `lineH` the line). */
export function labelBox(l: LabelPos, text: string, charW: number, lineH: number): Box {
  const w = text.length * charW
  const x0 = l.anchor === 'end' ? l.x - w : l.anchor === 'middle' ? l.x - w / 2 : l.x
  return { x0, x1: x0 + w, y0: l.y - lineH + 3, y1: l.y + 3 }
}

/** Label places for a radial map with no two labels on top of each other (critic round 2 G6): a
 *  label that would cover an earlier one moves away from the centre, half a line at a time, and
 *  every label stays inside the drawing. */
export function placeLabels(placed: readonly Placed[], size: number, charW = 6.6, lineH = 14): LabelPos[] {
  const c = size / 2
  const boxes: Box[] = []
  return placed.map((p) => {
    const r = dotRadius(p)
    const anchor: LabelPos['anchor'] = p.x < c - 4 ? 'end' : p.x > c + 4 ? 'start' : 'middle'
    const dx = anchor === 'end' ? -r - 6 : anchor === 'start' ? r + 6 : 0
    const l: LabelPos = {
      x: p.x + dx,
      y: p.y + (anchor === 'middle' ? (p.y < c ? -r - 6 : r + 14) : 4),
      anchor,
      r,
    }
    // keep the label inside the drawing sideways; a label that does not fit beside its dot goes above or
    // below it (sliding it sideways laid it over its own dot: "Co●flict resolution", agent S round 3)
    const w = p.node.label.length * charW
    if ((anchor === 'end' && l.x - w < 2) || (anchor === 'start' && l.x + w > size - 2)) {
      l.anchor = 'middle'
      l.x = Math.min(size - 2 - w / 2, Math.max(2 + w / 2, p.x))
      l.y = p.y + (p.y < c ? -r - 6 : r + 14)
    }
    const away = p.y < c ? -1 : 1
    let b = labelBox(l, p.node.label, charW, lineH)
    for (let i = 0; i < 16 && boxes.some((o) => hit(o, b)); i++) {
      const next = l.y + away * (lineH / 2)
      // at the edge of the drawing turn round and look on the other side
      l.y = next < lineH || next > size - 4 ? p.y + 4 - away * lineH * (1 + i / 2) : next
      b = labelBox(l, p.node.label, charW, lineH)
    }
    boxes.push(b)
    return l
  })
}

/** `14 March 2026` from `2026-03-14`. */
export function longDay(d: string | null): string {
  if (d === null) return ''
  const m = /^(\d{4})-(\d{2})-(\d{2})$/.exec(d)
  if (m === null) return d
  const MONTHS = [
    'January',
    'February',
    'March',
    'April',
    'May',
    'June',
    'July',
    'August',
    'September',
    'October',
    'November',
    'December',
  ]
  return `${String(Number(m[3]))} ${MONTHS[Number(m[2]) - 1] ?? ''} ${m[1] ?? ''}`
}

/** `14 Mar 2026` from `2026-03-14` (fits a source's one meta line). */
export function shortDay(d: string): string {
  const m = /^(\d{4})-(\d{2})-(\d{2})$/.exec(d)
  if (m === null) return d
  const M = ['Jan', 'Feb', 'Mar', 'Apr', 'May', 'Jun', 'Jul', 'Aug', 'Sep', 'Oct', 'Nov', 'Dec']
  return `${String(Number(m[3]))} ${M[Number(m[2]) - 1] ?? ''} ${m[1] ?? ''}`
}

/** Where a footnote sits, in words: "Conversation · 1 December 2026 · page 3". */
export function footnotePlace(f: Footnote): string {
  const parts = [f.label, longDay(f.date) + (f.claimed ? ' (date not proven)' : '')]
  if (f.page !== null) parts.push(`page ${String(f.page)}`)
  if (f.time_ms !== null) {
    const s = Math.floor(f.time_ms / 1000)
    parts.push(`${String(Math.floor(s / 60))}:${String(s % 60).padStart(2, '0')}`)
  }
  return parts.filter((p) => p !== '').join(' · ')
}

/** The three parts of a unit's text around a footnote's span (characters, as the service counts). */
export function markSpan(text: string, start: number, end: number): [string, string, string] {
  const chars = Array.from(text)
  return [chars.slice(0, start).join(''), chars.slice(start, end).join(''), chars.slice(end).join('')]
}

/** The saved outputs once per kind, newest first in the service's order, with how many of that kind
 *  exist (a second mind map is not a second line under Saved, critic N12). */
export function savedOnce(outputs: readonly OutputInfo[]): { o: OutputInfo; count: number }[] {
  const out: { o: OutputInfo; count: number }[] = []
  for (const o of outputs) {
    const have = out.find((x) => x.o.kind === o.kind)
    if (have === undefined) out.push({ o, count: 1 })
    else {
      have.count += 1
      if (o.created_at > have.o.created_at) have.o = o
    }
  }
  return out
}

/** The line being read at `ms` (lines with their times), else null. */
export function lineAt(lines: readonly ScriptLine[], ms: number): number | null {
  // the last line that has started; past the end of the last line, none
  let at: ScriptLine | null = null
  for (const l of lines) if (l.start_ms !== undefined && l.start_ms <= ms) at = l
  if (at === null) return null
  const last = lines[lines.length - 1]
  if (at === last && at.end_ms !== undefined && ms > at.end_ms + 1000) return null
  return at.i
}

/** `1:05` from milliseconds. */
export function clock(ms: number): string {
  const s = Math.max(0, Math.floor(ms / 1000))
  return `${String(Math.floor(s / 60))}:${String(s % 60).padStart(2, '0')}`
}
