// Learn → Tutorial "Talk to it" (08 §5.17): the six sentences, what each does, and when a step counts
// as done (the command ran without an error).
import { parseCommand, type Command } from '../ai/talk'

export interface Step {
  sentence: string
  explains: string
  kind: Command['kind']
}

export const STEPS: readonly Step[] = [
  {
    sentence: 'Show me everything about my thesis from last spring',
    explains: 'The entries light up, and the period applies to every view.',
    kind: 'show',
  },
  {
    sentence: 'Make a table of projects by month',
    explains: 'The table builder opens with both axes set.',
    kind: 'table',
  },
  {
    sentence: 'When did I first raise this idea?',
    explains: 'The answer names the entries it used and shows them.',
    kind: 'ask',
  },
  {
    sentence: 'This is wrong, it should say 400, not 4,000',
    explains: 'The entry is corrected. The first wording stays in the history.',
    kind: 'correct',
  },
  {
    sentence: 'These two folders are the same project',
    explains: 'They merge. One word undoes it.',
    kind: 'merge_folders',
  },
  {
    sentence: 'Bring my notes up to date',
    explains: 'Notes with newer entries are refreshed, each naming its sources.',
    kind: 'refresh_notes',
  },
]

export const DONE_TEXT = 'You’ve tried everything. Undo works on all of it.'

/** Which step a sentence the person sent belongs to (its command kind), or -1. */
export function stepOf(sentence: string, now: Date = new Date()): number {
  const k = parseCommand(sentence, now).kind
  const exact = STEPS.findIndex((st) => st.sentence.toLowerCase() === sentence.trim().toLowerCase())
  if (exact >= 0) return exact
  return STEPS.findIndex((st) => st.kind === k && k !== 'ask')
}
