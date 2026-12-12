// The clock of the Council and Code views: the UI clock (wall time, or the recorder's virtual clock in
// film mode, so every film is frame-exact), read once per frame while something moves. The text
// scramble of a new Pipeline cell (13 §2.2) is a pure function of its age, so a film frame shows the
// same letters every time it is drawn.
import { useEffect, useState } from 'react'
import { uiClock } from '../lib/uiClock'

/** The UI clock in ms, re-read every frame while `active`. */
export function useFrames(active: boolean): number {
  const [t, setT] = useState(() => uiClock.now())
  useEffect(() => {
    if (!active) return undefined
    let raf = 0
    const tick = (): void => {
      setT(uiClock.now())
      raf = window.requestAnimationFrame(tick)
    }
    raf = window.requestAnimationFrame(tick)
    return () => {
      window.cancelAnimationFrame(raf)
    }
  }, [active])
  return active ? t : uiClock.now()
}

const CHARS = 'ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789#%&*+-/<>='

function hash(n: number): number {
  let x = Math.imul(n ^ 0x9e3779b9, 0x85ebca6b)
  x ^= x >>> 13
  x = Math.imul(x, 0xc2b2ae35)
  return ((x ^ (x >>> 16)) >>> 0) / 4294967296
}

/** How long the scramble of a text of `n` characters runs (ms). */
export function scrambleMs(n: number): number {
  return Math.min(n, 60) * 9 + 120
}

/**
 * `text` as it stands `age` ms after it arrived: character i settles at i·9 ms + a little, before that
 * a glyph that changes every 30 ms. Spaces and line breaks stay. Over 60 characters the rest settles
 * with the 60th.
 */
export function scrambled(text: string, age: number, seed = 0): string {
  if (age >= scrambleMs(text.length)) return text
  const flip = Math.floor(age / 30)
  let out = ''
  for (let i = 0; i < text.length; i++) {
    const ch = text[i] ?? ''
    const at = Math.min(i, 60) * 9 + hash(seed * 7919 + i) * 120
    if (at <= age || ch === ' ' || ch === '\n') {
      out += ch
      continue
    }
    const r = CHARS[Math.floor(hash(seed * 31 + i * 131 + flip) * CHARS.length)] ?? 'X'
    out += ch === ch.toLowerCase() && ch !== ch.toUpperCase() ? r.toLowerCase() : r
  }
  return out
}
