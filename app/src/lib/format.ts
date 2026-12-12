// Number and date formats of spec/08 §3.13 and §5 ("4 Jun 2026", 24 h times).

/** Counters in tables and navigation: no grouping up to 99999, then 104.2k, 1.04M. */
export function compactCount(n: number): string {
  if (!Number.isFinite(n)) return '–'
  if (n < 100_000) return String(Math.round(n))
  if (n < 1_000_000) return `${(n / 1000).toFixed(1)}k`
  return `${(n / 1_000_000).toFixed(2)}M`
}

/** Counts in sentences and status lines: locale grouping (en: 47,834). */
export function sentenceCount(n: number): string {
  return new Intl.NumberFormat('en').format(n)
}

const MONTHS = ['Jan', 'Feb', 'Mar', 'Apr', 'May', 'Jun', 'Jul', 'Aug', 'Sep', 'Oct', 'Nov', 'Dec']

/** `4 Jun 2026` in local time. */
export function day(ms: number): string {
  const d = new Date(ms)
  return `${String(d.getDate())} ${MONTHS[d.getMonth()] ?? ''} ${String(d.getFullYear())}`
}

/** `19:04` in local time. */
export function time(ms: number): string {
  const d = new Date(ms)
  return `${String(d.getHours()).padStart(2, '0')}:${String(d.getMinutes()).padStart(2, '0')}`
}

/** Hash in groups of four for reading aloud. */
export function groups(hex: string): string {
  return hex.replace(/(.{4})/g, '$1 ').trim()
}

/** Plain text for one-line cells: drop Markdown marks, keep the words (08 §2.4). */
export function plain(md: string): string {
  return md
    .replace(/\[([^\]\n]*)\]\([^)\n]*\)/g, '$1')
    .replace(/([^\s(]+)\(([^)\s]+\.md)\)/g, '$1')
    .replace(/(\*{1,3}|`)([^*`\n]+)\1/g, '$2')
    .replace(/^\s*(?:[-*+]|#{1,6}|>)\s+/gm, '')
    .replace(/\s+/g, ' ')
    .trim()
}

const AGENTS: Record<string, string> = {
  'claude-code': 'Claude Code',
  codex: 'Codex',
  'gemini-cli': 'Gemini CLI',
  cursor: 'Cursor',
  cli: 'Command line',
}

/** `cli:claude-code` → `Claude Code` (08 §4.7 meta line). */
export function clientName(c: string | null): string {
  if (c === null) return 'AI'
  const k = c.replace(/^cli:/, '')
  return AGENTS[k] ?? k
}
