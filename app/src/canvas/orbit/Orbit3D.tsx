// A flat view as a plane in space (16 §1.1–1.2, phase 6): drag (or arrow keys) turns it, `0` or a double
// click on empty space springs back to the readable front view. Used around Constellation, Code Swarm
// and Mind Map; the view inside stays as it is.
import { useEffect, useRef, useState, type ReactElement, type ReactNode } from 'react'
import { useViz } from '../vizStore'
import { ORBIT_FRONT, angleText, atRest, dragBy, keyTurn, release, stepOrbit, type OrbitState } from './orbit'
import s from './orbit.module.css'

export function Orbit3D({ label, children }: { label: string; children: ReactNode }): ReactElement {
  const motion = useViz((st) => st.motion)
  const plane = useRef<HTMLDivElement>(null)
  const state = useRef<OrbitState>(ORBIT_FRONT)
  const raf = useRef(0)
  const [note, setNote] = useState('Front view')

  const paint = (): void => {
    const el = plane.current
    if (el === null) return
    const o = state.current
    el.style.transform =
      o.yaw === 0 && o.pitch === 0 ? '' : `rotateX(${o.pitch.toFixed(2)}deg) rotateY(${o.yaw.toFixed(2)}deg)`
  }
  const run = (): void => {
    cancelAnimationFrame(raf.current)
    let last = performance.now()
    const tick = (): void => {
      const now = performance.now()
      state.current = stepOrbit(state.current, (now - last) / 1000, motion)
      last = now
      paint()
      if (!atRest(state.current)) raf.current = requestAnimationFrame(tick)
      else setNote(angleText(state.current))
    }
    raf.current = requestAnimationFrame(tick)
  }
  useEffect(
    () => () => {
      cancelAnimationFrame(raf.current)
    },
    [],
  )

  const drag = useRef<{ x: number; y: number; t: number; vx: number; vy: number } | null>(null)
  return (
    // the plane owns pointer and arrow keys like the board (02 §3.2); buttons inside stay buttons
    // eslint-disable-next-line jsx-a11y/no-noninteractive-element-interactions
    <div
      className={s.orbit}
      // eslint-disable-next-line jsx-a11y/no-noninteractive-tabindex
      tabIndex={0}
      role="application"
      aria-label={`${label} · drag or arrow keys to turn, 0 for the front view`}
      onPointerDown={(e) => {
        if (e.button !== 0 || (e.target as HTMLElement).closest('button, a, input') !== null) return
        drag.current = { x: e.clientX, y: e.clientY, t: performance.now(), vx: 0, vy: 0 }
        e.currentTarget.setPointerCapture(e.pointerId)
        cancelAnimationFrame(raf.current)
      }}
      onPointerMove={(e) => {
        const d = drag.current
        if (d === null) return
        const now = performance.now()
        const dx = e.clientX - d.x
        const dy = e.clientY - d.y
        const dt = Math.max(1, now - d.t) / 1000
        d.vx = (dx * 0.35) / dt
        d.vy = (-dy * 0.35) / dt
        d.x = e.clientX
        d.y = e.clientY
        d.t = now
        state.current = dragBy(state.current, dx, dy)
        paint()
      }}
      onPointerUp={() => {
        const d = drag.current
        drag.current = null
        if (d === null) return
        state.current = release(state.current, d.vx, d.vy, motion)
        run()
      }}
      onDoubleClick={(e) => {
        if ((e.target as HTMLElement).closest('button, a, [data-node]') !== null) return
        state.current = keyTurn(state.current, '0', false) ?? state.current
        run()
      }}
      onKeyDown={(e) => {
        if (e.target !== e.currentTarget) return
        const next = keyTurn(state.current, e.key, e.shiftKey)
        if (next === null) return
        e.preventDefault()
        state.current = next
        run()
      }}
    >
      <div ref={plane} className={s.plane}>
        {children}
      </div>
      <span className={s.note} aria-live="polite">
        {note}
      </span>
    </div>
  )
}
