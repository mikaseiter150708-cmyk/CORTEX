// Quick capture `⌥⌘K` (08 §5.13): one field, 560 × 44, in the upper third. `note …` adds to today's
// daily note, `new note Title` starts a note, anything else is an entry. `↩` seals it and shows
// "Sealed · 19:02" for a second; `Esc` discards (with text: a second `Esc`). On failure the text
// stays. The system-wide hotkey and the borderless window belong to the Tauri shell; here the same
// field opens inside the window. Voice (whisper.cpp) is offered by the service (`/api/capture/voice`)
// once a local model is set up.
import { useEffect, useRef, useState, type ReactElement } from 'react'
import { recordOpen, useStartFlow } from '../boot/flow'
import { hint } from './model'
import { useCapture } from './store'
import s from './alive.module.css'

export function QuickCapture(): ReactElement | null {
  const open = useCapture((st) => st.open)
  const text = useCapture((st) => st.text)
  const done = useCapture((st) => st.done)
  const error = useCapture((st) => st.error)
  const app = useStartFlow((st) => st.stage === 'app')
  const [armed, setArmed] = useState(false)
  const field = useRef<HTMLInputElement>(null)

  useEffect(() => {
    const onKey = (e: KeyboardEvent): void => {
      if (e.code === 'KeyK' && e.metaKey && e.altKey && recordOpen()) {
        e.preventDefault()
        useCapture.getState().setOpen(true)
      }
    }
    // "Quick Capture ⌥⌘K" of the menu-bar menu (08 §5.35): the shell sends this event
    const fromMenu = (): void => {
      if (recordOpen()) useCapture.getState().setOpen(true)
    }
    window.addEventListener('keydown', onKey)
    window.addEventListener('cortex:quick-capture', fromMenu)
    return () => {
      window.removeEventListener('keydown', onKey)
      window.removeEventListener('cortex:quick-capture', fromMenu)
    }
  }, [])
  useEffect(() => {
    if (open) field.current?.focus()
  }, [open])
  useEffect(() => {
    if (done === null) return undefined
    const t = window.setTimeout(() => {
      useCapture.getState().setOpen(false)
    }, 1000)
    return () => {
      window.clearTimeout(t)
    }
  }, [done])

  if (!app || !open) return null
  return (
    <div className={s.captureScrim}>
      <div className={s.capture} role="dialog" aria-label="Quick capture">
        <input
          ref={field}
          className={s.captureField}
          aria-label="Capture a thought"
          placeholder="Capture a thought · note … · new note Title"
          value={done ?? text}
          readOnly={done !== null}
          onChange={(e) => {
            setArmed(false)
            useCapture.getState().setText(e.target.value)
          }}
          onKeyDown={(e) => {
            if (e.key === 'Enter') {
              e.preventDefault()
              void useCapture.getState().save()
            } else if (e.key === 'Escape') {
              e.preventDefault()
              if (text === '' || armed) {
                useCapture.getState().setText('')
                useCapture.getState().setOpen(false)
                setArmed(false)
              } else {
                setArmed(true)
              }
            }
          }}
        />
        <span className={s.captureKey} aria-hidden="true">
          ↩
        </span>
        <div className={s.captureLine} />
        <div className={s.captureHint} role="status">
          {error ?? (armed ? 'Press Esc again to discard.' : text === '' ? '' : hint(text))}
        </div>
      </div>
    </div>
  )
}
