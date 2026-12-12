// The letter of the CRT retro start (14 §4.2): written from the day's real numbers and nothing else
// (14 test 16). Pure, so the words can be checked against the numbers.

/** `GET /api/crt/day` (crates/cortex-core/src/labviews/day.rs). */
export interface DayNumbers {
  from: number
  to: number
  new_entries: number
  new_lessons: number
  total_entries: number
  total_lessons: number
  open_block: [string, number] | null
  last_block: { day: string; status: string; entries: number | null } | null
  last_verify: [string, number] | null
  head_seq: number | null
}

const WEEKDAYS = ['Sunday', 'Monday', 'Tuesday', 'Wednesday', 'Thursday', 'Friday', 'Saturday']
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

const n = (x: number): string => new Intl.NumberFormat('en').format(x)
const many = (x: number, one: string, more: string): string => `${n(x)} ${x === 1 ? one : more}`

/** `2026-12-03` → `3 December`. */
function dayName(iso: string): string {
  const m = /^(\d{4})-(\d{2})-(\d{2})$/.exec(iso)
  if (m === null) return iso
  return `${String(Number(m[3]))} ${MONTHS[Number(m[2]) - 1] ?? ''}`
}

/** The letter, one string per line ('' = an empty line). `now` is the person's local time. */
export function letterLines(d: DayNumbers, now: Date): string[] {
  const date = `${WEEKDAYS[now.getDay()] ?? ''}, ${String(now.getDate())} ${MONTHS[now.getMonth()] ?? ''} ${String(now.getFullYear())}`
  const lines = ['Dear Archive,', '', `today is ${date}.`]
  // every count names what it counts, so the lines agree with each other (critic 8A V8)
  lines.push(
    d.new_entries === 0
      ? `No new entry came in today; you hold ${many(d.total_entries, 'entry', 'entries')}.`
      : d.new_entries === d.total_entries
        ? `All ${many(d.total_entries, 'entry', 'entries')} you hold came in today.`
        : `${many(d.new_entries, 'new entry', 'new entries')} came in today; you hold ${n(d.total_entries)} in all.`,
  )
  lines.push(
    d.new_lessons === 0
      ? `No new lesson today (${many(d.total_lessons, 'active lesson', 'active lessons')}).`
      : d.new_lessons === d.total_lessons
        ? `All ${many(d.total_lessons, 'active lesson', 'active lessons')} were drawn today.`
        : `${many(d.new_lessons, 'new lesson', 'new lessons')} today (${many(d.total_lessons, 'active lesson', 'active lessons')}).`,
  )
  if (d.open_block !== null)
    lines.push(
      d.open_block[1] === d.new_entries
        ? `Today's block is open: those ${many(d.new_entries, 'entry', 'entries')} wait for the seal.`
        : `Today's block is open: ${many(d.open_block[1], 'ledger row', 'ledger rows')} wait for the seal.`,
    )
  if (d.last_block !== null)
    lines.push(
      `The last block, ${dayName(d.last_block.day)}, is ${d.last_block.status}${d.last_block.entries === null ? '' : ` with ${many(d.last_block.entries, 'entry', 'entries')}`}.`,
    )
  if (d.open_block === null && d.last_block === null) lines.push('No block is sealed yet.')
  if (d.last_verify !== null) {
    const at = new Date(d.last_verify[1])
    lines.push(
      `The chain was last checked on ${String(at.getDate())} ${MONTHS[at.getMonth()] ?? ''}: ${d.last_verify[0]}.`,
    )
  } else lines.push('The chain has not been checked yet.')
  lines.push('', 'Yours,', 'CORTEX')
  return lines
}

/** Start and end of the person's local day around `now`, in UTC ms. */
export function localDay(now: Date): { from: number; to: number } {
  const a = new Date(now.getFullYear(), now.getMonth(), now.getDate()).getTime()
  const b = new Date(now.getFullYear(), now.getMonth(), now.getDate() + 1).getTime()
  return { from: a, to: b }
}

/** How many characters of each line show at time `t` (s): typed line by line, 52 characters a second
 *  with a short pause between lines; Off shows all at once, Calm whole lines one after another. */
export function typed(lines: string[], t: number, motion: 'full' | 'calm' | 'off'): number[] {
  if (motion === 'off') return lines.map((l) => l.length)
  let clock = t
  return lines.map((l) => {
    const need = motion === 'calm' ? 0.18 : l.length / 52 + 0.22
    const shown =
      clock <= 0
        ? 0
        : clock >= need
          ? l.length
          : motion === 'calm'
            ? 0
            : Math.floor((clock / need) * l.length)
    clock -= need
    return shown
  })
}

/** Seconds until the whole letter stands. */
export function letterSeconds(lines: string[], motion: 'full' | 'calm' | 'off'): number {
  if (motion === 'off') return 0
  return lines.reduce((a, l) => a + (motion === 'calm' ? 0.18 : l.length / 52 + 0.22), 0)
}
