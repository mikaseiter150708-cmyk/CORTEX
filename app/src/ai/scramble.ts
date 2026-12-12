// Text scramble of 09 §9.15: character i resolves at i · 18 ms + rand(0..60) ms, before that it
// changes every 30 ms; lower case stays lower case. Used by the big quote and the lesson banner.
import { rng } from './fx'

export const SCRAMBLE = 'ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789#%&*+-/<>='

/** The quote's text at `age` seconds (09 §9.15 scramble: char i resolves at i · 18 ms + rand(0..60)). */
export function scrambled(text: string, age: number, seed = 7): string {
  const r = rng(seed)
  let out = ''
  for (let i = 0; i < text.length; i++) {
    const c = text[i] ?? ''
    const at = (i * 18 + r() * 60) / 1000
    if (age >= at || c === ' ') out += c
    else {
      const k = Math.floor((age * 1000) / 30 + i * 7) % SCRAMBLE.length
      const g = SCRAMBLE[k] ?? '#'
      out += c === c.toLowerCase() ? g.toLowerCase() : g
    }
  }
  return out
}

/** The scramble squeezed into `span` seconds (the lesson banner's 300 ms, 09 §9.10), whatever the
 *  text's length. */
export function scrambledIn(text: string, age: number, span: number, seed = 7): string {
  const natural = text.length * 0.018 + 0.06
  return scrambled(text, span > 0 ? (age * natural) / span : natural, seed)
}
