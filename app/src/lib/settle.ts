// What the shot tooling waits for before a picture (critic 8A X1: a shot once caught the sidebar's
// text mid-scramble). `window.__cortexSettle()` says how many texts still scramble — the boot's and
// the lens's; a script takes its picture only when that is 0 (scripts/lib/settle.mjs).
import { scramblesRunning } from './bootScramble'

let lens = 0

/** A `<Scramble>` started (+1) or settled (-1). */
export function scrambleRunning(delta: 1 | -1): void {
  lens = Math.max(0, lens + delta)
}

/** Texts that are scrambling right now, everywhere on the page. */
export function scrambling(): number {
  return scramblesRunning() + lens
}

declare global {
  interface Window {
    /** The shot tooling's `settle()` reads this before every picture. */
    __cortexSettle?: () => { scrambling: number }
  }
}
if (typeof window !== 'undefined') window.__cortexSettle = () => ({ scrambling: scrambling() })
