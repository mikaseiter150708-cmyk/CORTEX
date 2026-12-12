// Lens options of the views 6.10–6.17 (08 §5.1, 09 §6.13): Quiet's threshold X ("quiet for at least
// X days", standard 30). A change lays the view out again.
import { useEffect, type ReactElement } from 'react'
import { useViz } from '../vizStore'
import { useAnswerB } from './store'
import s from './answers.module.css'

const STEPS = [7, 14, 30, 60, 90, 180, 365] as const

export function AnswerOptions(): ReactElement | null {
  const form = useViz((st) => st.form)
  const days = useAnswerB((st) => st.quietDays)
  const setDays = useAnswerB((st) => st.setQuietDays)
  useEffect(() => {
    if (useViz.getState().form === 'quiet' && useViz.getState().meta !== null)
      useViz.getState().request?.('quiet')
  }, [days])
  if (form !== 'quiet') return null
  const k = Math.max(
    0,
    STEPS.findIndex((d) => d >= days),
  )
  return (
    <label className={s.option}>
      <span>Quiet after</span>
      <input
        type="range"
        min={0}
        max={STEPS.length - 1}
        step={1}
        value={k}
        aria-label="Quiet after days"
        onChange={(e) => {
          setDays(STEPS[Number(e.target.value)] ?? 30)
        }}
      />
      <em>{days} days</em>
    </label>
  )
}
