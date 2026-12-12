// Text scramble (09 §9.15): on change, character i settles at i·18 ms + rand(0..60) ms and flickers
// every 30 ms before. The final text stays invisible in the flow (no layout jump); the scramble is an
// overlay. Calm, Off and reduced motion: the text simply appears (no flicker in a calm picture). With `trigger` the
// text scrambles only when the trigger changes (a new question); other changes of the text (a 2D/3D
// toggle, a camera turn, numbers following a filter) simply swap it (D-061).
import { scrambleRunning } from '../lib/settle'
import { uiClock } from '../lib/uiClock'
import { useEffect, useRef, useState, type ReactElement } from 'react'

const CHARS = 'ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789#%&*+-/<>='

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
    if (text === prev.current) return undefined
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
    const settle = Array.from(text).map((_, i) => i * 18 + Math.random() * 60)
    const t0 = uiClock.now()
    let raf = 0
    let lastFlip = 0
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
      if (now - lastFlip > 30) {
        lastFlip = now
        noise = Array.from(text)
          .map((ch) => {
            const r = CHARS[Math.floor(Math.random() * CHARS.length)] ?? 'X'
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
