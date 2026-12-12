// The CRT retro start (14 §4.2): when the CRT theme is on, a letter writes itself line by line like on
// an old terminal — "Dear Archive, …" with the day's real numbers (new entries, new lessons, where the
// seal stands), underlined in blue — then the app comes through. A click or a key ends it at once
// (14 test 16). Its clock is the engine's, so film mode records it frame-exactly; Motion Calm shows
// whole lines without typing or flicker, Off the whole letter at once.
import { useEffect, useRef, useState, type ReactElement } from 'react'
import { z } from 'zod'
import { getJson } from '../lib/api'
import { vizIndex } from '../canvas/vizIndex'
import { useViz } from '../canvas/vizStore'
import { letterLines, letterSeconds, localDay, typed, type DayNumbers } from './letter'
import { useCrt } from './store'
import s from './crt.module.css'

const Day = z.object({
  from: z.number(),
  to: z.number(),
  new_entries: z.number(),
  new_lessons: z.number(),
  total_entries: z.number(),
  total_lessons: z.number(),
  open_block: z.tuple([z.string(), z.number()]).nullable(),
  last_block: z.object({ day: z.string(), status: z.string(), entries: z.number().nullable() }).nullable(),
  last_verify: z.tuple([z.string(), z.number()]).nullable(),
  head_seq: z.number().nullable(),
})

/** How long the letter stays once written, and its fade into the app (s). */
const HOLD = 1.8
const FADE = 0.45

/** Read the day's numbers (null when the service cannot answer: then there is no letter). */
export async function readDay(now: Date): Promise<DayNumbers | null> {
  const { from, to } = localDay(now)
  try {
    return await getJson(Day, `/api/crt/day?from=${String(from)}&to=${String(to)}`)
  } catch {
    return null
  }
}

export function CrtBoot(): ReactElement | null {
  const open = useCrt((st) => st.open)
  const motion = useViz((st) => st.motion)
  const [lines, setLines] = useState<string[] | null>(null)
  const [shown, setShown] = useState<number[]>([])
  const [fade, setFade] = useState(1)
  const t0 = useRef<number | null>(null)

  useEffect(() => {
    t0.current = null
    if (!open) return
    const now = new Date()
    void readDay(now).then((d) => {
      if (d === null) useCrt.getState().close()
      else setLines(letterLines(d, now))
    })
  }, [open])

  useEffect(() => {
    if (!open || lines === null) return undefined
    const close = (): void => {
      useCrt.getState().close()
    }
    const total = letterSeconds(lines, motion)
    // the engine's clock when there is one (film mode steps it), else the page's
    const e = vizIndex.engine
    const clock = (): number => (e === null ? performance.now() / 1000 : e.simTime)
    const tick = (): void => {
      if (t0.current === null) t0.current = clock()
      const t = clock() - t0.current
      setShown(typed(lines, t, motion))
      const out = t - total - HOLD
      setFade(out <= 0 ? 1 : Math.max(0, 1 - out / FADE))
      if (out >= FADE) close()
    }
    tick()
    let raf = 0
    if (e !== null) e.frameListeners.add(tick)
    else {
      const loop = (): void => {
        tick()
        raf = requestAnimationFrame(loop)
      }
      raf = requestAnimationFrame(loop)
    }
    // a click or any key ends the letter at once
    window.addEventListener('pointerdown', close, { capture: true })
    window.addEventListener('keydown', close, { capture: true })
    return () => {
      if (e !== null) e.frameListeners.delete(tick)
      cancelAnimationFrame(raf)
      window.removeEventListener('pointerdown', close, { capture: true })
      window.removeEventListener('keydown', close, { capture: true })
    }
  }, [open, lines, motion])

  if (!open || lines === null) return null
  return (
    <div
      className={s.screen}
      role="dialog"
      aria-label="Letter of the day"
      data-motion={motion}
      style={{ opacity: fade }}
    >
      {/* the letter's block is as wide as its longest line, so it stands centred while it is typed
          (critic 8A V7); only the line being written is underlined, as a cursor line */}
      <div className={s.paper} style={{ width: `${String(Math.max(...lines.map((l) => l.length)) + 2)}ch` }}>
        {lines.map((l, k) => {
          const n = shown[k] ?? 0
          const typing = n > 0 && n < l.length
          return (
            <p key={k} className={s.line} data-empty={l === ''}>
              <span className={typing ? s.under : undefined}>{l.slice(0, n)}</span>
              {typing ? <span className={s.cursor} aria-hidden="true" /> : null}
            </p>
          )
        })}
      </div>
      <p className={s.hint}>Click or press any key to go on</p>
    </div>
  )
}
