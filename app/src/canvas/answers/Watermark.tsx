// The watermark behind the circle views (09 §9.18): the wordmark "cortex" very large (0.9 × the
// canvas height) in --watermark (white at 6 %), cut off by moving it 18 % of the width to the left and
// down. The canvas is opaque (alpha: false), so the mark lies over it with `mix-blend-mode: lighten`:
// every pixel brighter than the mark (a particle) stays as it is, the dark ground shows the mark —
// the picture of a mark drawn behind the particles. In over 600 ms when the view has arrived, out in
// 300 ms; hidden (no layer) when not shown.
import type { ReactElement } from 'react'
import { useViz } from '../vizStore'
import s from './answers.module.css'

/** Views drawn on a circle (Chord and Clock of 6.3/6.4, and the Wheel form). */
export const CIRCLE_VIEWS: readonly string[] = ['wheel', 'chord', 'clock']

export function Watermark(): ReactElement {
  const form = useViz((st) => st.form)
  const morphing = useViz((st) => st.morphing)
  const motion = useViz((st) => st.motion)
  const on = CIRCLE_VIEWS.includes(form) && !(morphing && motion !== 'off')
  return (
    <div className={s.watermark} data-on={on ? '1' : '0'} aria-hidden="true">
      <span>
        <b>cor</b>tex
      </span>
    </div>
  )
}
