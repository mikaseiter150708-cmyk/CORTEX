// Pulse's numbers (12 §5, 09 §9.15): on first sight a number counts up from zero (Full, staggered by
// tile), later changes flap on the split-flap board; Calm cross-fades every value, Off only cross-fades
// in 120 ms (12 test 4). The count runs on the UI clock, so film mode records it frame by frame.
import { useEffect, useState, type ReactElement } from 'react'
import { SplitFlap } from '../design/SplitFlap'
import { uiClock } from '../lib/uiClock'
import { countable, countTo, splitUnit } from './model'
import s from './pulse.module.css'

type Motion = 'full' | 'calm' | 'off'

const COUNT_MS = 1100

export function Counter({
  value,
  motion,
  className,
  delay = 0,
}: {
  value: string
  motion: Motion
  className?: string
  /** Stagger of the first count (ms after mount). */
  delay?: number
}): ReactElement {
  const reduce =
    typeof window !== 'undefined' &&
    typeof window.matchMedia === 'function' &&
    window.matchMedia('(prefers-reduced-motion: reduce)').matches
  const [counted, setCounted] = useState(motion !== 'full' || reduce)
  // the frames of the first count, from zero (expo out: fast at first, the last digits settle one by one)
  const [frame, setFrame] = useState<string | null>(null)
  useEffect(() => {
    if (counted) return undefined
    const k = countable(value)
    const t0 = uiClock.now() + delay
    let raf = 0
    const tick = (): void => {
      const u = Math.min(1, Math.max(0, (uiClock.now() - t0) / COUNT_MS))
      if (k === null || u >= 1) {
        setCounted(true)
        return
      }
      setFrame(countTo(k, k.value * (1 - Math.pow(2, -10 * u))))
      raf = window.requestAnimationFrame(tick)
    }
    raf = window.requestAnimationFrame(tick)
    return () => {
      window.cancelAnimationFrame(raf)
    }
  }, [counted, value, delay])
  const start = countable(value)
  const text = frame ?? (start === null ? value : countTo(start, 0))
  if (motion !== 'full' || reduce)
    return (
      <span
        key={value}
        className={`${motion === 'off' ? s.fade : s.fadeCalm} ${className ?? ''}`}
        aria-label={value}
      >
        {value}
      </span>
    )
  if (!counted)
    return (
      <span className={`${s.counting} ${className ?? ''}`} aria-label={value}>
        <span aria-hidden="true">{text}</span>
      </span>
    )
  const [num, unit] = splitUnit(value)
  if (num === '') return <span className={className}>{value}</span>
  return (
    <span className={className} aria-label={value}>
      <SplitFlap value={num} motion={motion} initial={num} />
      {unit !== '' ? <span aria-hidden="true">{unit}</span> : null}
    </span>
  )
}
