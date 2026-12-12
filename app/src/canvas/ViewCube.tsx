// Orientation cube (16 §1.2): small, bottom right of the canvas, hairlines and axis letters, turning with
// the camera; a click on a face turns the view to it (≤ 700 ms spring). On the anatomy the faces carry the
// anatomical terms A/P/L/R/S/I. The last jump is announced to VoiceOver.
import { useEffect, useRef, type ReactElement } from 'react'
import { FIXED_VIEWS, type FixedView } from './engine/camera/Camera'
import { useViz } from './vizStore'
import { vizIndex } from './vizIndex'
import s from './canvas.module.css'

interface Face {
  view: FixedView
  /** CSS transform placing the face on a cube of edge 34 px (CSS y points down = world −y) */
  place: string
  anatomy: string
  plain: string
}

// world axes: anterior −x, left +z, up +y (spec 16, atlas frame)
const FACES: Face[] = [
  { view: 'front', place: 'rotateY(-90deg) translateZ(17px)', anatomy: 'A', plain: 'L' },
  { view: 'back', place: 'rotateY(90deg) translateZ(17px)', anatomy: 'P', plain: 'R' },
  { view: 'left', place: 'translateZ(17px)', anatomy: 'L', plain: 'F' },
  { view: 'right', place: 'rotateY(180deg) translateZ(17px)', anatomy: 'R', plain: 'B' },
  { view: 'top', place: 'rotateX(90deg) translateZ(17px)', anatomy: 'S', plain: 'T' },
  { view: 'bottom', place: 'rotateX(-90deg) translateZ(17px)', anatomy: 'I', plain: 'U' },
]

const PLAIN_VIEW: Record<string, FixedView> = {
  L: 'left',
  R: 'right',
  F: 'front',
  B: 'back',
  T: 'top',
  U: 'bottom',
}

export function ViewCube(): ReactElement | null {
  const cube = useRef<HTMLDivElement>(null)
  const ready = useViz((st) => st.meta !== null)
  const anatomy = useViz((st) => st.form === 'anatomy')
  const note = useViz((st) => st.cameraNote)

  useEffect(() => {
    const e = vizIndex.engine
    const el = cube.current
    if (e === null || el === null) return undefined
    const update = (): void => {
      const v = e.camera.view
      // CSS = S·R·S with S = diag(1, −1, 1): flip every element that couples y with x or z
      const m = Array.from({ length: 16 }, (_, k) => {
        const c = Math.floor(k / 4)
        const r = k % 4
        if (c === 3 || r === 3) return k === 15 ? 1 : 0
        const sign = (r === 1 ? -1 : 1) * (c === 1 ? -1 : 1)
        return (v[k] ?? 0) * sign
      })
      el.style.transform = `matrix3d(${m.map((x) => x.toFixed(5)).join(',')})`
    }
    e.frameListeners.add(update)
    return () => {
      e.frameListeners.delete(update)
    }
  }, [ready])

  if (!ready) return null
  const say =
    note === null
      ? ''
      : note === 'home'
        ? 'Start view'
        : anatomy
          ? `${FIXED_VIEWS[note as FixedView].anatomy} view`
          : `${note[0]?.toUpperCase() ?? ''}${note.slice(1)} view`
  return (
    <div className={s.viewCube} role="group" aria-label="Orientation" data-boot-scramble="520">
      <div ref={cube} className={s.cube}>
        {FACES.map((f) => {
          const letter = anatomy ? f.anatomy : f.plain
          const target = anatomy ? f.view : (PLAIN_VIEW[letter] ?? f.view)
          return (
            <button
              key={f.view}
              className={s.cubeFace}
              style={{ transform: f.place }}
              aria-label={anatomy ? `${FIXED_VIEWS[f.view].anatomy} view` : `${target} view`}
              onClick={() => {
                vizIndex.engine?.camera.fixedView(target, anatomy)
                useViz.getState().setCameraNote(target)
              }}
            >
              {letter}
            </button>
          )
        })}
      </div>
      <span className="sr-only" aria-live="polite">
        {say}
      </span>
    </div>
  )
}
