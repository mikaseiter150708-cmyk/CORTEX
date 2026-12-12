// Talk to it (08 §5.17, 05 §19.6, 07 §2.8.6): what a sentence to Your AI asks of the window or the
// record. Rules only, no language model (No AI works the same): "show me …", "make a table of … by …",
// "this is wrong, it should say …", "these two folders are the same project", "bring my notes up to
// date", "undo", "carry this over to Claude" (spec 25 §5). Everything else is a question for Ask (05 §19).

export interface Period {
  from: number // ms, local midnight
  to: number // ms, last moment of the last day
  label: string // "1 Mar – 31 May 2026"
}

export type Command =
  | { kind: 'show'; topic: string; period: Period | null }
  | { kind: 'table'; across: string; down: string }
  | { kind: 'correct'; to: string; from: string | null }
  | { kind: 'merge_folders' }
  | { kind: 'refresh_notes' }
  | { kind: 'carry'; target: string | null }
  | { kind: 'undo' }
  | { kind: 'ask'; question: string }

const MONTHS = [
  'january',
  'february',
  'march',
  'april',
  'may',
  'june',
  'july',
  'august',
  'september',
  'october',
  'november',
  'december',
]
const SHORT = ['Jan', 'Feb', 'Mar', 'Apr', 'May', 'Jun', 'Jul', 'Aug', 'Sep', 'Oct', 'Nov', 'Dec']

function day(d: Date): string {
  return `${String(d.getDate())} ${SHORT[d.getMonth()] ?? ''} ${String(d.getFullYear())}`
}

/** A period from the first day of month `m0` to the last day of month `m1` (months may pass a year). */
function months(y: number, m0: number, m1: number): Period {
  const from = new Date(y, m0, 1)
  const end = new Date(y, m1 + 1, 0, 23, 59, 59, 999)
  return { from: from.getTime(), to: end.getTime(), label: `${day(from)} – ${day(end)}` }
}

const SEASONS: Record<string, [number, number]> = {
  spring: [2, 4],
  summer: [5, 7],
  autumn: [8, 10],
  fall: [8, 10],
  winter: [11, 13],
}

/** A time phrase in a sentence, relative to `now` ("last spring", "in March 2026", "last month", "2025"). */
export function periodOf(text: string, now: Date): Period | null {
  const t = text.toLowerCase()
  const y = now.getFullYear()
  const m = now.getMonth()
  const season = /\b(last|this)\s+(spring|summer|autumn|fall|winter)\b/.exec(t)
  if (season !== null) {
    const [a, b] = SEASONS[season[2] ?? 'spring'] ?? [2, 4]
    // "last spring": the latest spring that has ended; "this spring": the one of this year
    let year = y
    if (season[1] === 'last') {
      const endsAt = new Date(year, b + 1, 0).getTime()
      if (endsAt >= now.getTime()) year -= 1
      if (season[2] === 'winter' && m < 2) year -= 1
    }
    // winter runs from December into the next year: in January and February "this winter" began last year
    else if (season[2] === 'winter' && m < 2) year -= 1
    return months(year, a, b)
  }
  if (/\blast month\b/.test(t)) return months(m === 0 ? y - 1 : y, (m + 11) % 12, (m + 11) % 12)
  if (/\bthis month\b/.test(t)) return months(y, m, m)
  if (/\blast year\b/.test(t)) return months(y - 1, 0, 11)
  if (/\bthis year\b/.test(t)) return months(y, 0, 11)
  if (/\blast week\b/.test(t)) {
    const end = new Date(y, m, now.getDate() - ((now.getDay() + 6) % 7) - 1, 23, 59, 59, 999)
    const from = new Date(end.getFullYear(), end.getMonth(), end.getDate() - 6)
    return { from: from.getTime(), to: end.getTime(), label: `${day(from)} – ${day(end)}` }
  }
  const named = new RegExp(`\\b(${MONTHS.join('|')})(?:\\s+(\\d{4}))?\\b`).exec(t)
  if (
    named !== null &&
    /\b(in|from|during|since)\s+(january|february|march|april|may|june|july|august|september|october|november|december)/.test(
      t,
    )
  ) {
    const mi = MONTHS.indexOf(named[1] ?? '')
    const yy = named[2] !== undefined ? Number(named[2]) : mi > m ? y - 1 : y
    return months(yy, mi, mi)
  }
  const year = /\b(?:in|from|during)\s+((?:19|20)\d{2})\b/.exec(t)
  if (year !== null) return months(Number(year[1]), 0, 11)
  return null
}

const TIME_WORDS =
  /\s+\b(?:(?:from|in|during|since)\s+)?(?:(?:last|this)\s+)?(spring|summer|autumn|fall|winter|month|year|week|january|february|march|april|may|june|july|august|september|october|november|december|(?:19|20)\d{2})\b.*$/i

/** What a "show me …" sentence is about: "everything about my thesis from last spring" → "thesis". */
export function topicOf(rest: string): string {
  let t = rest.trim().replace(/[.?!]+$/, '')
  t = t.replace(TIME_WORDS, '')
  t = t.replace(/^(everything|all|what i (?:wrote|said))\s+(about|on|of|for)\s+/i, '')
  t = t.replace(/^(about|on)\s+/i, '')
  t = t.replace(/^(my|the|our)\s+/i, '')
  return t.trim()
}

const FORM_WORDS =
  /\b(?:(?:as|in|on)\s+)?(?:the\s+)?(?:brain|anatomy|grid|ribbon|wheel|spheres|shells|clusters|folders)(?:\s+(?:view|form))?\b/gi

/** A topic without the form it should be shown in: "my projects as clusters" → "projects", "the
 *  clusters" → "" (a form is not a topic, 08 §5.17). */
export function withoutForm(topic: string): string {
  return topic.replace(FORM_WORDS, ' ').replace(/\s+/g, ' ').trim()
}

/** The number in "400" or "4,000" as written. */
function figure(s: string): string {
  return s.trim().replace(/[.?!"“”]+$/, '')
}

/** What a sentence to Your AI asks for. */
export function parseCommand(input: string, now: Date = new Date()): Command {
  const text = input.trim()
  const t = text.toLowerCase()
  if (/^(undo|undo that|take that back)[.!]?$/.test(t)) return { kind: 'undo' }
  const show = /^(?:show me|show|zeig mir|open)\s+(.+)$/i.exec(text)
  if (show !== null)
    return { kind: 'show', topic: withoutForm(topicOf(show[1] ?? '')), period: periodOf(text, now) }
  const table = /\b(?:make|build|create)\s+(?:a|me a)?\s*table\s+(?:of\s+)?(.+?)\s+by\s+(.+?)[.?!]*$/i.exec(
    text,
  )
  if (table !== null) return { kind: 'table', down: (table[1] ?? '').trim(), across: (table[2] ?? '').trim() }
  const wrong =
    /\b(?:wrong|incorrect|mistake)\b.*?\bshould (?:say|be|read)\s+(.+?)(?:,\s*not\s+(.+))?$/i.exec(text)
  if (wrong !== null)
    return {
      kind: 'correct',
      to: figure(wrong[1] ?? ''),
      from: wrong[2] === undefined ? null : figure(wrong[2]),
    }
  if (/\b(?:two|these|both)\s+folders\b.*\b(?:same|one)\b/.test(t)) return { kind: 'merge_folders' }
  if (/\bnotes?\b.*\bup to date\b|\b(?:refresh|update)\b.*\bnotes\b/.test(t)) return { kind: 'refresh_notes' }
  // "carry this over to Claude", "carry over to ChatGPT", "take this conversation to Gemini"
  const carry =
    /^(?:please\s+)?(?:carry|take|bring)\b(?:\s+(?:this|that|the|my)(?:\s+(?:conversation|chat|talk))?)?\s*(?:over)?(?:\s+to\s+(.+?))?[.!?]*$/i.exec(
      text,
    )
  if (carry !== null && (/\bover\b/i.test(text) || carry[1] !== undefined))
    return { kind: 'carry', target: carry[1] === undefined ? null : carry[1].trim() }
  return { kind: 'ask', question: text }
}
