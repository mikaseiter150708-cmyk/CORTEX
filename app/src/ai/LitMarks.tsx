// A ring around each entry a "show me …" lit (08 §5.17 step 1 "the entries light up"), when they are
// few: eight lit points among thousands of dimmed ones are easy to miss (critic round 3). Each ring
// follows its point every engine frame; it goes when the highlight goes (Undo, Esc, a new action).
// Full: the rings pop in one after the other; Calm: they fade in; Off: they stand at once.
import { useEffect, useRef, type ReactElement } from 'react'
import { useViz } from '../canvas/vizStore'
import { vizIndex } from '../canvas/vizIndex'
import { screenOf, useAiFx } from './fx'
import s from './ai.module.css'

export function LitMarks(): ReactElement | null {
  const marks = useAiFx((st) => st.marks)
  const lit = useViz((st) => st.aiLit)
  const ref = useRef<HTMLDivElement>(null)
  const show = lit !== null && marks.length > 0
  useEffect(() => {
    const e = vizIndex.engine
    const box = ref.current
    if (!show || e === null || box === null) return undefined
    const rings = Array.from(box.querySelectorAll('i'))
    const tag = box.querySelector('span')
    const place = (): void => {
      const w = e.canvas.clientWidth
      const h = e.canvas.clientHeight
      // the tag stands beside the rightmost lit entry in view: several entries on one spot read as
      // one ring, the tag says how many there are
      let right: [number, number] | null = null
      for (let i = 0; i < marks.length; i++) {
        const el = rings[i]
        const p = screenOf(marks[i] ?? -1)
        if (el === undefined) continue
        const inside = p !== null && p[0] >= 0 && p[0] <= w && p[1] >= 0 && p[1] <= h
        el.style.visibility = inside ? 'visible' : 'hidden'
        if (!inside) continue
        el.style.transform = `translate3d(${p[0].toFixed(1)}px, ${p[1].toFixed(1)}px, 0)`
        if (right === null || p[0] > right[0]) right = p
      }
      if (tag !== null) {
        const at: [number, number] | null = right
        tag.style.visibility = at === null ? 'hidden' : 'visible'
        if (at !== null)
          tag.style.transform = `translate3d(${(at[0] + 14).toFixed(1)}px, ${(at[1] - 9).toFixed(1)}px, 0)`
      }
    }
    place()
    e.frameListeners.add(place)
    return () => {
      e.frameListeners.delete(place)
    }
  }, [show, marks])
  if (!show) return null
  return (
    <div ref={ref} className={s.marks} aria-hidden="true" data-lit-marks={marks.length}>
      {marks.map((oid, i) => (
        <i key={oid} className={s.mark} style={{ animationDelay: `${String(i * 60)}ms` }} />
      ))}
      <span className={s.markTag}>{`${String(marks.length)} lit`}</span>
    </div>
  )
}
