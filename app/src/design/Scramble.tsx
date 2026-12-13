// Text scramble (09 §9.15): on change, character i settles at i·18 ms + rand(0..60) ms and flickers
// every 30 ms before. The final text stays invisible in the flow (no layout jump); the scramble is an
// overlay. Calm, Off and reduced motion: the text simply appears (no flicker in a calm picture). With `trigger` the
// text scrambles only when the trigger changes (a new question); other changes of the text (a 2D/3D
// toggle, a camera turn, numbers following a filter) simply swap it (D-061).
// D-119: a long text decodes in at most ~0.3 s (the steps shrink with its length; the lens answer took
// ~2 s and was caught mid-scramble in films), and a scramble cut short by anything other than a new text
// (the motion setting changing under it) ends on the words, never on the noise.
import { scrambleRunning } from '../lib/settle'
import { uiClock } from '../lib/uiClock'
import { useEffect, useRef, useState, type ReactElement } from 'react'

const CHARS = 'ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789#%&*+-/<>='

/** A fixed pseudo-random number in [0, 1) for character `i` of `text` at flip `k`: the same change
 *  scrambles the same way on every run, so a recorded film is picture-identical (spec 18 test 4);
 *  Math.random's order depended on how often the browser's frames ran on wall time. */
function noise01(text: string, i: number, k: number): number {
  let h = (2166136261 ^ Math.imul(i + 1, 374761393) ^ Math.imul(k + 1, 668265263)) >>> 0
  for (let j = 0; j < text.length; j++) h = Math.imul(h ^ text.charCodeAt(j), 16777619)
  h ^= h >>> 13
  h = Math.imul(h, 1274126177)
  h ^= h >>> 16
  return (h >>> 0) / 4294967296
}

/** Longest decode of a text, ms (D-119): short texts keep the 18 ms steps of 09 §9.15, long ones
 *  get shorter steps so the whole text stands within this time. */
export const DECODE_MS = 300

/** When each character of `text` settles, ms after the change (09 §9.15, capped by D-119). */
export function settleTimes(text: string): number[] {
  const n = Math.max(1, Array.from(text).length)
  // the last character's step and jitter together stay within DECODE_MS
  const k = Math.min(1, DECODE_MS / (n * 18 + 60))
  return Array.from(text).map((_, i) => (i * 18 + noise01(text, i, 0) * 60) * k)
}

export function Scramble({
  text,
  motion = 'full',
  trigger,
}: {
  text: string
  motion?: 'full' | 'calm' | 'off'
  trigger?: string
}): ReactElement {
  const [shown, setShown] = useState(text)
  const prev = useRef(text)
  const prevTrigger = useRef(trigger)
  useEffect(() => {
    if (text === prev.current) {
      // the effect ran again for the same words (the motion setting changed): whatever was cut short
      // stands as written at once, never as noise (D-119)
      const t = window.setTimeout(() => {
        setShown(text)
      }, 0)
      return () => {
        window.clearTimeout(t)
      }
    }
    prev.current = text
    const same = trigger !== undefined && trigger === prevTrigger.current
    prevTrigger.current = trigger
    // Calm: the text is swapped, never scrambled — a calm picture has no flickering letters (critic
    // round 2: "Calm frames still show scrambling lens text"; the boot's texts fade in by CSS, 09 §9.1)
    const reduce = same || motion !== 'full' || window.matchMedia('(prefers-reduced-motion: reduce)').matches
    if (reduce) {
      const t = window.setTimeout(() => {
        setShown(text)
      }, 0)
      return () => {
        window.clearTimeout(t)
      }
    }
    const settle = settleTimes(text)
    const t0 = uiClock.now()
    let raf = 0
    let lastFlip = -1
    let noise = ''
    // counted while it runs, so a screenshot waits for it (lib/settle.ts)
    let running = true
    scrambleRunning(1)
    const stop = (): void => {
      if (!running) return
      running = false
      scrambleRunning(-1)
    }
    const tick = (): void => {
      const now = uiClock.now()
      const dt = now - t0
      // a new set of glyphs every 30 ms of the UI clock (flip k), the same glyphs on every run
      const flip = Math.floor(dt / 30)
      if (flip !== lastFlip) {
        lastFlip = flip
        noise = Array.from(text)
          .map((ch, i) => {
            const r = CHARS[Math.floor(noise01(text, i, flip + 1) * CHARS.length)] ?? 'X'
            return ch === ' ' ? ' ' : ch === ch.toLowerCase() && ch !== ch.toUpperCase() ? r.toLowerCase() : r
          })
          .join('')
      }
      setShown(
        Array.from(text)
          .map((ch, i) => ((settle[i] ?? 0) <= dt ? ch : (noise[i] ?? ch)))
          .join(''),
      )
      if (dt < Math.max(...settle) + 30) raf = window.requestAnimationFrame(tick)
      else {
        setShown(text)
        stop()
      }
    }
    raf = window.requestAnimationFrame(tick)
    return () => {
      window.cancelAnimationFrame(raf)
      stop()
    }
  }, [text, motion, trigger])
  return (
    <span style={{ position: 'relative', display: 'block' }}>
      <span style={{ visibility: 'hidden' }}>{text}</span>
      {/* the overlay keeps the final text's box: wider scramble glyphs never wrap below it */}
      <span
        aria-hidden="true"
        style={{ position: 'absolute', left: 0, top: 0, right: 0, bottom: 0, overflow: 'hidden' }}
      >
        {shown}
      </span>
    </span>
  )
}
