// Plain-text answers of the views 6.10–6.17 (09 §6, §7): the worker computes the inputs from the
// full store, the templates here put them into words. At most two sentences; en-US numbers with
// thousands separators, whole percentages ("<1%" under 0.5), dates "4 Jun 2026".
import { sentenceCount } from '../../lib/format'
import type { AnswerBName } from './names'

const num = (v: number | string | undefined): number => (typeof v === 'number' ? v : Number(v ?? 0))
const str = (v: number | string | undefined): string => (v === undefined ? '' : String(v))

/** Whole percent of a share; "<1%" for a share under 0.5 % that is not zero (09 §6.0). */
export function pct(part: number, whole: number): string {
  if (whole <= 0) return '0%'
  const p = (100 * part) / whole
  if (p > 0 && p < 0.5) return '<1%'
  return `${String(Math.round(p))}%`
}

const plural = (n: number, one: string, many: string): string => `${sentenceCount(n)} ${n === 1 ? one : many}`

export function answerB(form: AnswerBName, s: Record<string, number | string>): string {
  switch (form) {
    case 'columns': {
      const total = num(s['total'])
      if (total === 0) return 'No entries yet.'
      const months = num(s['months'])
      if (months === 1) return `${sentenceCount(total)} in all, in one month.`
      return `${sentenceCount(total)} in all over ${sentenceCount(months)} months, the most in one: ${sentenceCount(num(s['max']))}.`
    }
    case 'bars': {
      const total = num(s['total'])
      if (total === 0) return 'No entries yet.'
      const none = num(s['none'])
      const foot = none > 0 ? ` ${plural(none, 'entry is', 'entries are')} not in a space yet.` : ''
      if (str(s['group']) === '') return `Nothing is sorted into a space yet.${foot}`
      return `${str(s['group'])} is the largest: ${plural(num(s['n']), 'entry', 'entries')}, ${pct(num(s['n']), total)} of all.${foot}`
    }
    case 'ranks': {
      const p = num(s['periods'])
      if (p === 0) return 'No entries yet.'
      if (p < 2) return 'Ranks need at least two months.'
      const rise =
        s['g'] === undefined
          ? 'Nothing is rising.'
          : `Rising: ${str(s['g'])} (from #${str(s['a'])} to #${str(s['b'])}).`
      const fall =
        s['g2'] === undefined
          ? 'Nothing is falling.'
          : `Falling: ${str(s['g2'])} (#${str(s['c'])} → #${str(s['d'])}).`
      return `${rise} ${fall}`
    }
    case 'quiet': {
      const X = num(s['X'])
      const n = num(s['n'])
      if (n === 0) return `Nothing has gone quiet for ${sentenceCount(X)} days.`
      return `${plural(n, 'area has', 'areas have')} been quiet for over ${sentenceCount(X)} days. The biggest is ${str(s['g'])}, silent since ${str(s['date'])}.`
    }
    case 'strata': {
      const total = num(s['total'])
      if (total === 0) return 'No entries yet.'
      const d = num(s['d'])
      const e = num(s['e'])
      const dAll = Math.max(d, num(s['dAll']))
      const eAll = Math.max(e, num(s['eAll']))
      // Directions counts every idea; a layer can only hold those with an entry of their own, so a
      // difference is said, never left for the reader to find (critic 5A item 7)
      const inside =
        num(s['routes']) === 0
          ? ''
          : d === dAll && e === eAll
            ? ` ${plural(d, 'direction', 'directions')} and ${plural(e, 'dead end', 'dead ends')} ${d + e === 1 ? 'is' : 'are'} embedded.`
            : ` ${sentenceCount(d)} of ${plural(dAll, 'direction', 'directions')} and ${sentenceCount(e)} of ${plural(eAll, 'dead end', 'dead ends')} have an entry here; the rest have none yet.`
      if (num(s['periods']) === 1)
        return `Your record holds ${plural(num(s['b']), 'entry', 'entries')} from ${str(s['last'])}.${inside}`
      return `Your record grew from ${plural(num(s['a']), 'entry', 'entries')} in ${str(s['first'])} to ${sentenceCount(num(s['b']))} in ${str(s['last'])}.${inside}`
    }
    case 'seals': {
      if (num(s['missing']) === 1) return 'The ledger could not be read just now.'
      const d = num(s['d'])
      if (d === 0) return 'Your first block will be sealed at midnight.'
      const head = `${sentenceCount(num(s['s']))} of ${plural(d, 'day is', 'days are')} sealed, ${sentenceCount(num(s['t']))} publicly stamped.`
      if (num(s['checked']) === 0) return `${head} The chain has not been checked yet.`
      return num(s['broken']) === 1
        ? `${head} The chain is broken on ${str(s['date'])}.`
        : `${head} The chain is intact.`
    }
    case 'origins': {
      const all = num(s['all'])
      if (all === 0) return 'No entries yet.'
      if (num(s['machine']) === 0) return 'Everything here is in your own words.'
      const own = `${pct(num(s['human']), all)} of your record is your own words.`
      const known = num(s['known'])
      if (known === 0) return `${own} How you took up what the AI said is not known yet.`
      return `${own} You kept ${pct(num(s['kept']), known)} of what the AI said and rejected ${pct(num(s['rejected']), known)}.`
    }
    default: {
      if (num(s['missing']) === 1) return 'The ideas could not be read just now.'
      if (num(s['all']) === 0) return 'No ideas recorded yet. Say ‘what if…’ and CORTEX will keep it.'
      const open = `${plural(num(s['o']), 'idea is', 'ideas are')} open.`
      const h = num(s['h'])
      // spec 24 §6: with hypotheses that have a check date, how many are due this month
      const due = num(s['p']) > 0 ? ` ${plural(num(s['d']), 'is', 'are')} due this month.` : ''
      if (h === 0) return `${open} None has come true yet.${due}`
      return `${open} ${sentenceCount(h)} came true; the oldest is from ${str(s['date'])}.${due}`
    }
  }
}
