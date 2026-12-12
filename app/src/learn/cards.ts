// Learn → Cards (spec/15 A5–A6): what the review screen and the statistics compute without the
// service — the keyboard of the review screen, the progress line, the source chip, the forgetting
// colour of a point, the calendar grid and the shortcut table. Pure functions, tested in cards.test.ts.
import type { Source, Stats } from './api'

/** What a key does on the review screen (15 A5 "Tastatur komplett"). */
export type ReviewKey =
  | { kind: 'flip' }
  | { kind: 'rate'; rating: 1 | 2 | 3 | 4 }
  | { kind: 'undo' }
  | { kind: 'edit' }
  | { kind: 'suspend' }
  | { kind: 'bury' }
  | { kind: 'flag' }
  | { kind: 'replay' }
  | { kind: 'exit' }

/** The action of a key; `flipped` says whether the answer shows (Space = Good then). */
export function reviewKey(key: string, flipped: boolean): ReviewKey | null {
  switch (key) {
    case ' ':
    case 'Enter':
      return flipped ? { kind: 'rate', rating: 3 } : { kind: 'flip' }
    case '1':
    case '2':
    case '3':
    case '4':
      return flipped ? { kind: 'rate', rating: Number(key) as 1 | 2 | 3 | 4 } : null
    case 'u':
    case 'U':
      return { kind: 'undo' }
    case 'e':
    case 'E':
      return { kind: 'edit' }
    case '@':
      return { kind: 'suspend' }
    case '-':
      return { kind: 'bury' }
    case '*':
      return { kind: 'flag' }
    case 'r':
    case 'R':
      return { kind: 'replay' }
    case 'Escape':
      return { kind: 'exit' }
    default:
      return null
  }
}

/** The shortcut table of the Shortcuts tab (08 §7 for Learn). */
export const SHORTCUTS: readonly [string, string][] = [
  ['Space', 'Show the answer; once shown, Good'],
  ['1 · 2 · 3 · 4', 'Again · Hard · Good · Easy'],
  ['U', 'Undo the last rating'],
  ['E', 'Edit the card'],
  ['@', 'Suspend the card'],
  ['-', 'Bury the card until tomorrow'],
  ['*', 'Flag the card'],
  ['R', 'Play the audio again'],
  ['Esc', 'End the session'],
  ['A · X · E', 'Accept, discard, edit a proposal (Review)'],
]

/** Share done of today's session for the thin progress line: answered / (answered + left). */
export function progress(done: number, left: number): number {
  const all = done + left
  return all <= 0 ? 0 : Math.min(1, done / all)
}

/** "from: Note · Cell biology · 12 Mar 2026" (15 A5). */
export function chipText(src: Source): string {
  const d = new Date(src.at)
  const date = `${String(d.getDate())} ${MONTHS[d.getMonth()] ?? ''} ${String(d.getFullYear())}`
  const title = src.title.trim()
  return `from: ${src.label}${title === '' ? '' : ` · ${title}`} · ${date}`
}

/** Palette index of a point by the recall probability of its cards (15 A6): what is remembered
 *  stays bright (`--text`), what fades takes a tint, what is being forgotten goes dark (`--text-3`);
 *  points without cards keep the unsorted grey. Indices as in canvas/engine/palette.ts. */
export function knowledgeColor(r: number): number {
  if (Number.isNaN(r)) return 47
  if (r >= 0.9) return 12
  if (r >= 0.7) return 18
  return 46
}

/** Words for the levels (legend of the colouring, WHAT SHOWS → Colour → Knowledge): the palette
 *  index, the name, the recall range. */
export const KNOWLEDGE_LEVELS: readonly [number, string, string][] = [
  [12, 'Remembered', '90 % or more'],
  [18, 'Fading', '70–90 %'],
  [46, 'Being forgotten', 'below 70 %'],
  [47, 'No cards', 'nothing to recall'],
]

/** The region the person is forgetting most: among groups with at least `min` points that cards
 *  rest on, the lowest mean recall below 90 % (null when every region is remembered). */
export function weakestGroup(
  group: ArrayLike<number>,
  recall: ArrayLike<number>,
  min = 5,
): { g: number; recall: number; cards: number } | null {
  const sum = new Map<number, [number, number]>()
  for (let i = 0; i < recall.length; i++) {
    const r = recall[i] ?? Number.NaN
    if (Number.isNaN(r)) continue
    const g = group[i] ?? 0
    const s = sum.get(g) ?? [0, 0]
    s[0] += r
    s[1] += 1
    sum.set(g, s)
  }
  let best: { g: number; recall: number; cards: number } | null = null
  for (const [g, [t, n]] of sum) {
    if (n < min) continue
    const m = t / n
    if (m < 0.9 && (best === null || m < best.recall)) best = { g, recall: m, cards: n }
  }
  return best
}

/** Browse's count line: the search's cards out of every card, the number the statistics use too
 *  (critic round 2 G10: "8 cards" in Browse beside 59 in the interval chart). */
export function browseCount(total: number, all: number): string {
  const n = (x: number): string => x.toLocaleString('en-US')
  if (total >= all) return `${n(all)} card${all === 1 ? '' : 's'} in all decks`
  return `${n(total)} of ${n(all)} cards match this search`
}

/** The interval chart's caption: cards in review (the chart) beside new and learning cards, adding
 *  up to the same total Browse shows. */
export function intervalsCaption(states: Readonly<Record<string, number>>): string {
  const review = states['review'] ?? 0
  const all = Object.values(states).reduce((a, b) => a + b, 0)
  const rest = all - review
  const n = (x: number): string => x.toLocaleString('en-US')
  return `Intervals · ${n(review)} cards in review${rest > 0 ? ` · ${n(rest)} new or learning` : ''} · ${n(all)} in all decks`
}

/** "4m 12s", "38s", "1h 05m". */
export function studyTime(seconds: number): string {
  const s = Math.max(0, Math.round(seconds))
  if (s < 60) return `${String(s)}s`
  const m = Math.floor(s / 60)
  if (m < 60) return `${String(m)}m ${String(s % 60).padStart(2, '0')}s`
  return `${String(Math.floor(m / 60))}h ${String(m % 60).padStart(2, '0')}m`
}

/** "91 %" or "–". */
export function pct(x: number | null): string {
  return x === null ? '–' : `${String(Math.round(x * 100))} %`
}

/** The review calendar as weeks × 7 cells (oldest week first), each the count of its day; `end` is
 *  today's local date (YYYY-MM-DD). Days without answers are 0. */
export function calendarGrid(cal: Stats['calendar'], end: string, weeks = 53): number[][] {
  const last = new Date(`${end}T12:00:00Z`)
  const back = (weeks - 1) * 7 + ((last.getUTCDay() + 6) % 7)
  const out: number[][] = []
  for (let i = 0; i <= back; i++) {
    const d = new Date(last.getTime() - (back - i) * 86_400_000)
    const key = d.toISOString().slice(0, 10)
    if (i % 7 === 0) out.push([])
    out[out.length - 1]?.push(cal[key] ?? 0)
  }
  return out
}

/** Level 0–4 of a calendar cell relative to the busiest day. */
export function heat(n: number, max: number): number {
  if (n <= 0 || max <= 0) return 0
  return Math.min(4, 1 + Math.floor((n / max) * 3.999))
}

/** Bars of a series scaled to `h` (at least 1 px for non-zero values). */
export function bars(values: readonly number[], h: number): number[] {
  const max = Math.max(1, ...values)
  return values.map((v) => (v <= 0 ? 0 : Math.max(1, Math.round((v / max) * h))))
}

/** Is the typed answer right (case and spacing ignored)? */
export function typedRight(typed: string, expected: string): boolean {
  const n = (s: string): string => s.trim().toLowerCase().replace(/\s+/g, ' ')
  return n(typed) === n(expected)
}

/** A card's front as one line for the browser list: cloze marks `{{c1::answer::hint}}` show as their
 *  answer, template fields and HTML tags drop out, white space folds (critic 8A L15: no raw cloze). */
export function plainFront(front: string): string {
  return front
    .replace(/\{\{c\d+::((?:(?!\}\}).)*?)(?:::(?:(?!\}\}).)*)?\}\}/g, '$1')
    .replace(/<[^>]+>/g, ' ')
    .replace(/\s+/g, ' ')
    .trim()
}

/** Month names over the calendar's week columns: the short name where a month starts, else ''. */
export function calendarMonths(end: string, weeks = 53): string[] {
  const last = new Date(`${end}T12:00:00Z`)
  const back = (weeks - 1) * 7 + ((last.getUTCDay() + 6) % 7)
  const first = last.getTime() - back * 86_400_000
  const out: string[] = []
  let prev = -1
  for (let w = 0; w * 7 <= back; w++) {
    // the week belongs to the month of its Thursday (most of its days)
    const d = new Date(first + (w * 7 + 3) * 86_400_000)
    const m = d.getUTCMonth()
    out.push(m !== prev && w > 0 ? (MONTHS[m] ?? '') : '')
    prev = m
  }
  return out
}
const MONTHS = ['Jan', 'Feb', 'Mar', 'Apr', 'May', 'Jun', 'Jul', 'Aug', 'Sep', 'Oct', 'Nov', 'Dec']
