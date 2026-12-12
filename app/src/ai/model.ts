// "Your AI" (08 §5.9, §3.11, §3.15, §3.16; 05 §19; 07 §2.8.6): the shapes the column and the banner
// read, and pure functions over them. The Ask answer is the JSON of `POST /api/ask` (05 §19.3, the
// recall branch's `AskAnswer`); window actions are the tools of 07 §2.8.6 run by the app itself.
import { z } from 'zod'

export const Citation = z.object({
  n: z.number(),
  type: z.string(),
  id: z.string(),
  quote: z.string(),
  record_ids: z.array(z.string()),
  date: z.string().nullable(),
  claimed: z.boolean().optional(),
  speaker: z.string().nullable().optional(),
})
export type Citation = z.infer<typeof Citation>

export const AskAnswer = z.object({
  answer: z.string(),
  mode: z.string(),
  found: z.boolean(),
  citations: z.array(Citation),
  world_sentences: z.number().optional(),
  uncited: z.array(z.string()).optional(),
  model: z.string().nullable().optional(),
  recall_id: z.string(),
  latency_ms: z.number(),
  degraded: z.array(z.string()).optional(),
  refused: z.string().nullable().optional(),
  /** spaces left out because they are local only and the model is not (08 §5.9) */
  left_out: z.array(z.string()).optional(),
})
export type AskAnswer = z.infer<typeof AskAnswer>

/** The answer of a write tool through `POST /api/tools/{name}` (07 §7 "Tools"): an undo id and a sentence. */
export const ToolAnswer = z
  .object({ undo: z.string().nullable().optional(), banner: z.string().optional() })
  .loose()
export type ToolAnswer = z.infer<typeof ToolAnswer>

/** `build_table` (07 §2.8.6): cells as data, also without a window. */
// `build_table` answers `columns` (across) and `rows` (down) (07 §2.8.6); older answers named them
// `across` / `down` (the tutorial's step 2 failed on the service's real answer, critic round 1)
export const TableAnswer = z.preprocess(
  (v) => {
    if (typeof v !== 'object' || v === null) return v
    const o = v as Record<string, unknown>
    return { ...o, across: o['across'] ?? o['columns'], down: o['down'] ?? o['rows'] }
  },
  z.object({
    shown: z.string().nullable().optional(),
    across: z.array(z.string()),
    down: z.array(z.string()),
    cells: z.array(z.array(z.number())),
    undo: z.string().nullable().optional(),
  }),
)
export type TableAnswer = z.infer<typeof TableAnswer>

/** Columns of a table the Your AI column shows (300 px wide); the rest stays in the table builder. */
export const TABLE_COLS = 4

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

/** "2026-03" → "March 2026"; any other label stays as it is. */
export function columnName(label: string): string {
  const m = /^(\d{4})-(\d{2})$/.exec(label)
  const name = m === null ? undefined : MONTHS[Number(m[2]) - 1]
  return m === null || name === undefined ? label : `${name} ${m[1] ?? ''}`
}

/** The sentence beside a table (08 §5.17 step 2): what it counts, its size and span, and where the
 *  whole of it is — never the bare fragment "projects by month" (critic round 3). */
export function tableSentence(down: string, across: string, t: TableAnswer): string {
  const n = (k: number): string => k.toLocaleString('en')
  const total = t.cells.reduce((a, row) => a + row.reduce((b, v) => b + v, 0), 0)
  const rows = t.down.length
  const cols = t.across.length
  const head = `${down.charAt(0).toUpperCase()}${down.slice(1)} by ${across}`
  if (rows === 0 || cols === 0) return `${head}: nothing to count yet. The table builder is open in Numbers.`
  const across1 = cols === 1 ? across : across.endsWith('s') ? across : `${across}s`
  const first = columnName(t.across[0] ?? '')
  const last = columnName(t.across[cols - 1] ?? '')
  const span = cols === 1 ? ` (${first})` : `, from ${first} to ${last}`
  const shown =
    cols > TABLE_COLS
      ? ` Below are the first ${String(TABLE_COLS)}; all ${n(cols)} are in the table builder, open in Numbers.`
      : ' The table builder is open in Numbers with both axes set.'
  return `${head}: ${n(total)} entries in ${n(rows)} ${rows === 1 ? 'row' : 'rows'} over ${n(cols)} ${across1}${span}.${shown}`
}

/** One piece of an answer: text, a citation chip, or the grey `world` tag (05 §19.3). */
export type Piece = { kind: 'text'; text: string } | { kind: 'cite'; n: number } | { kind: 'world' }

/** Copies text; a page without clipboard access copies nothing and says nothing. */
export function copyText(text: string): void {
  void Promise.resolve()
    .then(() => navigator.clipboard.writeText(text))
    .catch(() => undefined)
}

/** Splits an answer at its `[n]` and `[world]` markers. Markers stay in the order they stand. */
export function pieces(answer: string): Piece[] {
  const out: Piece[] = []
  const re = /\[(\d{1,3}|world)\]/g
  let at = 0
  for (let m = re.exec(answer); m !== null; m = re.exec(answer)) {
    if (m.index > at) out.push({ kind: 'text', text: answer.slice(at, m.index) })
    const v = m[1] ?? ''
    out.push(v === 'world' ? { kind: 'world' } : { kind: 'cite', n: Number(v) })
    at = m.index + m[0].length
  }
  if (at < answer.length) out.push({ kind: 'text', text: answer.slice(at) })
  return out
}

/** Short mark of a cited object (05 §19.3): `rec·8812`, `note·CORTEX app`, `dec·2B7X`. */
export function chipCode(c: Pick<Citation, 'type' | 'id' | 'quote'>): string {
  const tail = (id: string, n = 4): string => id.slice(-n).toUpperCase()
  switch (c.type) {
    case 'record':
      return `rec·${tail(c.id)}`
    case 'note':
    case 'note_statement':
      return `note·${c.quote.length > 14 ? `${c.quote.slice(0, 13)}…` : c.quote}`
    case 'decision':
      return `dec·${tail(c.id)}`
    case 'lesson':
      return `les·${tail(c.id)}`
    case 'fact':
      return `fact·${tail(c.id)}`
    case 'dead_end':
      return `dead·${tail(c.id)}`
    case 'preference':
      return `pref·${tail(c.id)}`
    default:
      return `${c.type.slice(0, 4)}·${tail(c.id)}`
  }
}

/** The citations a text actually uses, in their first order of appearance. */
export function usedCitations(answer: string, all: Citation[]): Citation[] {
  const seen: number[] = []
  for (const p of pieces(answer)) if (p.kind === 'cite' && !seen.includes(p.n)) seen.push(p.n)
  const byN = new Map(all.map((c) => [c.n, c]))
  const used = seen.map((n) => byN.get(n)).filter((c): c is Citation => c !== undefined)
  // an extractive (No-AI) answer lists its passages without markers: they are all sources
  return used.length > 0 ? used : all
}

/** "4 Jun 2026" from `YYYY-MM-DD` (08 §5: `D MMM YYYY`). */
export function isoDay(iso: string | null): string {
  if (iso === null) return ''
  const m = /^(\d{4})-(\d{2})-(\d{2})/.exec(iso)
  if (m === null) return iso
  const months = ['Jan', 'Feb', 'Mar', 'Apr', 'May', 'Jun', 'Jul', 'Aug', 'Sep', 'Oct', 'Nov', 'Dec']
  return `${String(Number(m[3]))} ${months[Number(m[2]) - 1] ?? ''} ${m[1] ?? ''}`
}

/** Why Your AI could not answer, word for word (08 §3.15), from an error code of the service. */
export function failReason(code: string, message: string): string {
  switch (code) {
    case 'NO_PROVIDER':
    case 'AI_NOT_SET_UP':
      return 'No AI is set up. Choose one in Settings → Models.'
    case 'BUDGET_EXCEEDED':
      return 'The budget for this month is used up.'
    case 'SPACE_LOCAL_ONLY':
      return 'This space is local only. Switch to a local model to ask about it.'
    case 'NO_MATCH':
      return 'No entries match. Try a wider time range.'
    case 'CORTEX_UNAVAILABLE':
      return 'The CORTEX service is not running.'
    default:
      return message
  }
}

/** HH:mm of a time (24 h, 08 §5). */
export function clock(ms: number): string {
  const d = new Date(ms)
  return `${String(d.getHours()).padStart(2, '0')}:${String(d.getMinutes()).padStart(2, '0')}`
}

/** The banner's prefix (08 §3.11): "YOUR AI", the client's name in capitals for agents, "NEW LESSON". */
export function bannerPrefix(source: string): string {
  if (source === 'app' || source === 'ui' || source === '') return 'YOUR AI'
  if (source === 'lesson') return 'NEW LESSON'
  return clientName(source).toUpperCase()
}

const CLIENTS: Record<string, string> = {
  app: 'Your AI',
  ui: 'Your AI',
  'cortex-ui': 'Your AI',
  'claude-code': 'Claude Code',
  'claude-desktop': 'Claude Desktop',
  cursor: 'Cursor',
  codex: 'Codex CLI',
  'gemini-cli': 'Gemini CLI',
  antigravity: 'Antigravity',
  windsurf: 'Windsurf',
  vscode: 'VS Code',
  cli: 'cortex CLI',
}

/** A client slug as a name ("claude-code" → "Claude Code"; `proxy:x` → "x (proxy)"). */
export function clientName(slug: string): string {
  if (slug.startsWith('proxy:')) return `${clientName(slug.slice(6))} (proxy)`
  const base = slug.split('#')[0] ?? slug
  const known = CLIENTS[base]
  if (known !== undefined) return known
  return base
    .split(/[-_]/)
    .filter((w) => w !== '')
    .map((w) => (w[0] ?? '').toUpperCase() + w.slice(1))
    .join(' ')
}

/** What keeps Your AI from answering with a model, shown in the column (08 §5.9): no AI set up, or
 *  the month's budget used up (the field is then disabled until `resets`). */
export type Notice = { kind: 'none' } | { kind: 'budget'; resets: string }

/** The notice an error code of the service asks for, if any. */
export function noticeOf(code: string, now: Date = new Date()): Notice | null {
  if (code === 'NO_PROVIDER' || code === 'AI_NOT_SET_UP') return { kind: 'none' }
  if (code === 'BUDGET_EXCEEDED') {
    const next = new Date(now.getFullYear(), now.getMonth() + 1, 1)
    const ymd = `${String(next.getFullYear())}-${String(next.getMonth() + 1).padStart(2, '0')}-01`
    return { kind: 'budget', resets: isoDay(ymd) }
  }
  return null
}

/** "Medical was left out: it is local only." (08 §5.9) for the spaces an answer could not use. */
export function leftOutLine(spaces: readonly string[]): string | null {
  if (spaces.length === 0) return null
  const names =
    spaces.length === 1
      ? (spaces[0] ?? '')
      : `${spaces.slice(0, -1).join(', ')} and ${spaces[spaces.length - 1] ?? ''}`
  return `${names} ${spaces.length === 1 ? 'was' : 'were'} left out: ${spaces.length === 1 ? 'it is' : 'they are'} local only.`
}
