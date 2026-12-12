// The banner with Undo over the canvas (08 §3.11): prefix ("YOUR AI", a client's name, "NEW LESSON"),
// one line of text, Undo ⌘Z and close; a 1-px line runs down in 12 s (hover pauses it), then the banner
// slides out and the action stays undoable in the Actions tab. Several actions: the newest shows, "+2"
// before the prefix opens the last three. Undoing: "Undoing…", then "Undone." for 2 s.
import { useEffect, useLayoutEffect, useRef, useState, type ReactElement } from 'react'
import { Icon } from '../design/icons'
import { useNav } from '../lib/nav'
import { useAi, type Banner } from './store'
import { useViz } from '../canvas/vizStore'
import { vizIndex } from '../canvas/vizIndex'
import { director } from '../canvas/director/Director'
import { scrambledIn } from './scramble'
import { addKeepOut } from '../canvas/keepOut'
import s from './ai.module.css'

function text(b: Banner): string {
  if (b.state === 'undoing') return 'Undoing…'
  if (b.state === 'undone') return 'Undone.'
  if (b.state === 'failed') return `Could not undo. ${b.reason ?? ''}`.trim()
  return b.text
}

/** The new rule comes in with a text scramble (09 §9.10: 300 ms; Calm and Off none). */
function Scrambled({ text: t }: { text: string }): ReactElement {
  const motion = useViz((st) => st.motion)
  // Calm and Off: the rule simply appears (no flickering letters in a calm picture, critic round 2)
  const span = motion === 'full' ? 0.3 : 0
  const [age, setAge] = useState(0)
  useEffect(() => {
    if (span <= 0) return undefined
    // on the engine clock, so a film (virtual clock) records the scramble frame by frame (critic
    // round 2: "banner appears within two frames"); without an engine, on the page's frames
    const e = vizIndex.engine
    if (e !== null) {
      const t0 = e.simTime
      const step = (): void => {
        const a = e.simTime - t0
        setAge(a)
        if (a >= span) e.frameListeners.delete(step)
      }
      e.frameListeners.add(step)
      return () => {
        e.frameListeners.delete(step)
      }
    }
    const t0 = performance.now()
    let raf = 0
    const step = (): void => {
      const a = (performance.now() - t0) / 1000
      setAge(a)
      if (a < span) raf = requestAnimationFrame(step)
    }
    raf = requestAnimationFrame(step)
    return () => {
      cancelAnimationFrame(raf)
    }
  }, [t, span])
  return <>{span > 0 && age < span ? scrambledIn(t, age, span) : t}</>
}

/** How long "Undone." stays (08 §3.11). */
const UNDONE_S = 2

/** How long a banner stands before it slides out (08 §3.11: 12 s; a new lesson 6 s, 09 §9.10). */
const ACTION_LIFE_S = 12
const LESSON_LIFE_S = 6
const LEAVE_S = 0.24

/** The 1-px line that runs down while the banner stands; hover pauses it; at its end the banner goes.
 *  It runs on the engine clock, so a film (virtual clock) shows the banner's whole life and its
 *  leaving (critic round 3: the lesson film ended with the banner still up); without an engine on
 *  the page's frames. */
function Life({ id, seconds }: { id: string; seconds: number }): ReactElement {
  const ref = useRef<HTMLElement>(null)
  useEffect(() => {
    const el = ref.current
    if (el === null) return undefined
    const e = vizIndex.engine
    const clock = (): number => (e !== null ? e.simTime : performance.now() / 1000)
    let last = clock()
    let age = 0
    let over = false
    const step = (): boolean => {
      const t = clock()
      // hover on the banner pauses the line (08 §3.11)
      if (el.parentElement?.matches(':hover') !== true) age += Math.max(0, t - last)
      last = t
      const u = Math.min(1, age / seconds)
      el.style.transform = `scaleX(${String(1 - u)})`
      // then the banner slides up and out in 240 ms (the reverse of its entry)
      const k = Math.min(1, Math.max(0, (age - seconds) / LEAVE_S))
      const box = el.parentElement
      if (box !== null && age > seconds) {
        box.style.opacity = String(1 - k)
        box.style.transform = `translateY(${String(-8 * k)}px)`
      }
      if (k >= 1 && !over) {
        over = true
        useAi.getState().dismiss(id)
      }
      return k < 1
    }
    if (e !== null) {
      const f = (): void => {
        if (!step()) e.frameListeners.delete(f)
      }
      e.frameListeners.add(f)
      return () => {
        e.frameListeners.delete(f)
      }
    }
    let raf = 0
    const tick = (): void => {
      if (step()) raf = requestAnimationFrame(tick)
    }
    raf = requestAnimationFrame(tick)
    return () => {
      cancelAnimationFrame(raf)
    }
  }, [id, seconds])
  return <i ref={ref} className={s.life} />
}

function One({ b, more, onMore }: { b: Banner; more: number; onMore?: () => void }): ReactElement {
  const lesson = b.prefix === 'NEW LESSON'
  useEffect(() => {
    // "Undone." stays 2 s of engine time (a film's virtual clock too), then the banner goes
    if (b.state !== 'undone') return undefined
    const t = director.after(UNDONE_S, () => {
      useAi.getState().dismiss(b.id)
    })
    return () => {
      director.cancelTimer(t)
    }
  }, [b.state, b.id])
  return (
    <div className={`${s.banner} ${b.state === 'failed' ? s.bannerFailed : ''}`} data-state={b.state}>
      {more > 0 ? (
        <button
          type="button"
          className={s.bannerMore}
          onClick={onMore}
          aria-label={`${String(more)} more actions`}
        >
          +{more}
        </button>
      ) : null}
      <span className={`${s.bannerPrefix} ${lesson ? s.lessonInk : ''}`}>{b.prefix}</span>
      <span className={s.bannerText} title={b.text}>
        {lesson && b.state === 'shown' ? <Scrambled text={b.text} /> : text(b)}
      </span>
      {lesson && b.lesson !== undefined && b.state === 'shown' ? (
        <button
          type="button"
          className={s.bannerButton}
          onClick={() => {
            useNav.getState().setPage('you')
          }}
        >
          Open
        </button>
      ) : null}
      {b.action !== null && (b.state === 'shown' || b.state === 'undoing') ? (
        <button
          type="button"
          className={s.bannerButton}
          disabled={b.state === 'undoing'}
          onClick={() => {
            if (b.action !== null) void useAi.getState().undo(b.action)
          }}
        >
          Undo <span className={s.kbd}>⌘Z</span>
        </button>
      ) : null}
      <button
        type="button"
        className={s.bannerClose}
        aria-label="Close"
        title="Close"
        onClick={() => {
          useAi.getState().dismiss(b.id)
        }}
      >
        <Icon name="close" />
      </button>
      {b.state === 'shown' ? <Life id={b.id} seconds={lesson ? LESSON_LIFE_S : ACTION_LIFE_S} /> : null}
    </div>
  )
}

export function Banners(): ReactElement | null {
  const banners = useAi((st) => st.banners)
  const [open, setOpen] = useState(false)
  // ⌘Z undoes the last action everywhere, unless a text field has the focus (08 §3.11)
  useEffect(() => {
    const onKey = (e: KeyboardEvent): void => {
      if (!(e.metaKey && !e.shiftKey && e.key.toLowerCase() === 'z')) return
      const t = e.target
      if (t instanceof HTMLInputElement || t instanceof HTMLTextAreaElement) return
      if (useAi.getState().actions.every((a) => a.undone || a.undo === null)) return
      e.preventDefault()
      void useAi.getState().undoLast()
    }
    window.addEventListener('keydown', onKey)
    return () => {
      window.removeEventListener('keydown', onKey)
    }
  }, [])
  // a panel over the canvas's left side (the tutorial's step list, `data-canvas-inset="left"`): the
  // banner is centred in the part of Zone C it leaves free, never under it
  const box = useRef<HTMLDivElement>(null)
  const [inset, setInset] = useState(0)
  // labels that stand where the banner comes in step back (keep-out, as for the big quote); new
  // ones are placed beside it (`data-label-block`). Critic round 3: "✕ CODE CHATS 2" under "Undone."
  useEffect(
    () =>
      addKeepOut(() => {
        const el = box.current
        const c = vizIndex.engine?.canvas
        if (el === null || c === undefined) return []
        const r = el.getBoundingClientRect()
        if (r.width <= 0) return []
        const cr = c.getBoundingClientRect()
        return [{ x: r.left - cr.left - 6, y: r.top - cr.top - 6, w: r.width + 12, h: r.height + 12 }]
      }),
    [],
  )
  const top = banners[0]
  useLayoutEffect(() => {
    const el = box.current
    const parent = el?.offsetParent
    const panel = document.querySelector('[data-canvas-inset="left"]')
    if (el === null || !(parent instanceof HTMLElement) || panel === null) {
      setInset(0)
      return
    }
    const right = panel.getBoundingClientRect().right - parent.getBoundingClientRect().left
    setInset(Math.max(0, Math.round(right)))
  }, [top?.id])
  if (top === undefined) return null
  const rest = banners.slice(1, 3)
  return (
    <div
      ref={box}
      className={s.banners}
      // canvas labels never lie under the banner (critic round 3: "✕ CODE CHATS 2" at "Undone.")
      data-label-block=""
      role="status"
      aria-live="polite"
      style={
        inset > 0
          ? {
              left: `calc(${String(inset)}px + (100% - ${String(inset)}px) / 2)`,
              maxWidth: `min(640px, calc(100% - ${String(inset)}px - 48px))`,
            }
          : undefined
      }
    >
      <One
        b={top}
        more={banners.length - 1}
        onMore={() => {
          setOpen(!open)
        }}
      />
      {open ? rest.map((b) => <One key={b.id} b={b} more={0} />) : null}
    </div>
  )
}
