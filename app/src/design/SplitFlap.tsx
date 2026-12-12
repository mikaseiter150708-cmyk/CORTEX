// Split-flap counter (09 §9.15, 08 §3): one fixed cell per digit. On a change every digit that differs
// flips ONCE to its new value, staggered right to left by 25 ms, each flip a 140 ms drop from the top edge:
// the whole change is over within 300 ms and no cell is ever empty (a digit-by-digit count through all
// values took 0.7 s and showed mostly blank cells when values arrived every 0.5 s). During the boot the
// number rolls up from 0 between 800 and 1,500 ms after the boot's start (09 §9.1). Calm: digits change
// directly; Off and reduced motion: the value simply appears.
import { bootStart, onBootStart, uiClock } from '../lib/uiClock'
import { useEffect, useRef, useState, type ReactElement } from 'react'
import s from './splitflap.module.css'

const STAGGER_MS = 25

/** The value with only the digits flipped whose turn has come (cells counted from the right). */
function flippedAt(from: string, to: string, ms: number): string {
  const n = Math.max(from.length, to.length)
  const a = from.padStart(n, ' ')
  const b = to.padStart(n, ' ')
  let out = ''
  for (let i = 0; i < n; i++) {
    const r = n - 1 - i
    const cb = b[i] ?? ' '
    const ca = a[i] ?? ' '
    const isDigit = cb >= '0' && cb <= '9'
    // separators and digits whose turn has come show the new character; a cell that had nothing
    // before shows the new one at once (never an empty cell)
    out += !isDigit || ca === ' ' || ms >= r * STAGGER_MS ? cb : ca
  }
  return out.slice(n - to.length)
}

/** `to` with its digits replaced by those of `v` (same cells and separators, leading zeros). */
function rolled(to: string, u: number): string {
  const digits = to.replace(/\D/g, '')
  const target = Number(digits)
  const v = Math.round(target * (1 - Math.pow(1 - u, 3)))
  const d = String(v).padStart(digits.length, '0')
  let k = 0
  return Array.from(to)
    .map((ch) => (ch >= '0' && ch <= '9' ? (d[k++] ?? ch) : ch))
    .join('')
}

export function SplitFlap({
  value,
  motion = 'full',
  className,
  initial,
}: {
  value: string
  motion?: 'full' | 'calm' | 'off'
  className?: string
  /** What the cells show at first (default: zeros in Full, the value otherwise); a counter that has
   *  already counted up elsewhere starts at its value and only flaps on later changes. */
  initial?: string
}): ReactElement {
  // text plus how it changes — 'roll': the boot's count-up and rapid updates (digits change without a
  // drop); 'flap': one drop per changed digit
  const [state, setState] = useState<{ text: string; mode: 'roll' | 'flap' }>(() => ({
    text: initial ?? (motion === 'full' ? value.replace(/\d/g, '0') : value),
    mode: 'roll',
  }))
  const shown = state.text
  const live = useRef(shown)
  const lastChange = useRef(-1e9)
  useEffect(() => {
    const start = live.current
    if (start === value) return undefined
    const reduce = motion !== 'full' || window.matchMedia('(prefers-reduced-motion: reduce)').matches
    const show = (v: string, mode: 'roll' | 'flap' = 'roll'): void => {
      if (v === live.current) return
      live.current = v
      setState({ text: v, mode })
    }
    if (reduce) {
      const t = window.setTimeout(() => {
        show(value)
      }, 0)
      return () => {
        window.clearTimeout(t)
      }
    }
    let raf = 0
    let off: () => void = () => undefined
    const boot = document.documentElement.dataset['boot']
    if (boot === 'pulse' || boot === 'burst') {
      // the boot roll: zeros until 800 ms after the boot's start, then up to the value by 1,500 ms
      const run = (): void => {
        const t0 = (bootStart() ?? uiClock.now()) + 800
        const tick = (): void => {
          const u = Math.min(1, Math.max(0, (uiClock.now() - t0) / 700))
          show(u >= 1 ? value : rolled(value, u))
          if (u < 1) raf = window.requestAnimationFrame(tick)
        }
        raf = window.requestAnimationFrame(tick)
      }
      off = onBootStart(run)
    } else {
      // values arriving faster than every 200 ms (dragging a range) change directly
      const nowMs = uiClock.now()
      const rapid = nowMs - lastChange.current < 200
      lastChange.current = nowMs
      const total = rapid ? 0 : (value.length - 1) * STAGGER_MS
      const tick = (): void => {
        const ms = uiClock.now() - nowMs
        show(ms >= total ? value : flippedAt(start, value, ms), rapid ? 'roll' : 'flap')
        if (ms < total) raf = window.requestAnimationFrame(tick)
      }
      raf = window.requestAnimationFrame(tick)
    }
    return () => {
      window.cancelAnimationFrame(raf)
      off()
    }
  }, [value, motion])

  const flap = motion === 'full' && state.mode === 'flap'
  // leading zeros (and their separators) are dimmed, as on a split-flap board; a sign before the
  // first digit ("$" of a spend) is not a leading zero and stays lit (critic p5 finding 2: the "$" of
  // "$1.51" stood grey, as if caught mid-flap)
  const firstDigit = Array.from(shown).findIndex((ch) => ch >= '0' && ch <= '9')
  const firstSig = Array.from(shown).findIndex((ch) => ch >= '1' && ch <= '9')
  const lead = firstSig < 0 ? shown.length - 1 : firstSig
  const dim = (i: number): boolean => i >= firstDigit && i < lead
  return (
    <span className={`${s.flap} ${className ?? ''}`} aria-label={value}>
      {/* the final value stays readable for assistive tech; the cells are decoration */}
      <span aria-hidden="true">
        {Array.from(shown).map((ch, i) =>
          ch >= '0' && ch <= '9' ? (
            <span
              key={`${String(i)}-${ch}`}
              className={`${s.cell} ${flap ? s.drop : ''} ${dim(i) ? s.lead : ''}`}
            >
              {ch}
            </span>
          ) : (
            <span key={`${String(i)}-${ch}`} className={`${s.sep} ${dim(i) ? s.lead : ''}`}>
              {ch === ' ' ? '' : ch}
            </span>
          ),
        )}
      </span>
    </span>
  )
}
