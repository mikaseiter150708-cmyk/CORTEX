// Dropdown of 08 §3.4 for pages: a trigger (H 24) and a listbox popover under it.
import { useEffect, useId, useRef, useState, type KeyboardEvent, type ReactElement } from 'react'
import s from './ledger.module.css'

export interface Option {
  value: string
  label: string
  /** Right-aligned detail in mono (a count, a state). */
  note?: string
}

export function Dropdown({
  text,
  label,
  value,
  options,
  onChange,
  disabled,
}: {
  /** What the trigger shows, e.g. `Author: All`. */
  text: string
  /** Accessible name of the control. */
  label: string
  value: string | null
  options: Option[]
  onChange: (value: string) => void
  disabled?: boolean
}): ReactElement {
  const [open, setOpen] = useState(false)
  const [at, setAt] = useState(0)
  const root = useRef<HTMLDivElement>(null)
  const list = useRef<HTMLDivElement>(null)
  const typed = useRef({ text: '', time: 0 })
  const id = useId()

  useEffect(() => {
    if (!open) return undefined
    const away = (e: MouseEvent): void => {
      if (e.target instanceof Node && root.current?.contains(e.target) !== true) setOpen(false)
    }
    window.addEventListener('mousedown', away)
    return () => {
      window.removeEventListener('mousedown', away)
    }
  }, [open])

  useEffect(() => {
    if (open) list.current?.querySelector(`[data-i="${String(at)}"]`)?.scrollIntoView({ block: 'nearest' })
  }, [open, at])

  const show = (): void => {
    setAt(
      Math.max(
        0,
        options.findIndex((o) => o.value === value),
      ),
    )
    setOpen(true)
  }
  const choose = (i: number): void => {
    const o = options[i]
    setOpen(false)
    if (o !== undefined && o.value !== value) onChange(o.value)
  }
  const onKey = (e: KeyboardEvent<HTMLButtonElement>): void => {
    if (e.metaKey || e.ctrlKey) return
    if (!open) {
      if (e.key === 'ArrowDown' || e.key === 'ArrowUp' || e.key === 'Enter' || e.key === ' ') {
        e.preventDefault()
        show()
      }
      return
    }
    const last = options.length - 1
    if (e.key === 'Escape') {
      // closes the list only; the selection behind it stays (the event must not reach the inspector)
      e.stopPropagation()
      e.nativeEvent.stopImmediatePropagation()
      setOpen(false)
    } else if (e.key === 'Tab') setOpen(false)
    else if (e.key === 'ArrowDown') setAt(Math.min(last, at + 1))
    else if (e.key === 'ArrowUp') setAt(Math.max(0, at - 1))
    else if (e.key === 'Home') setAt(0)
    else if (e.key === 'End') setAt(last)
    else if (e.key === 'Enter' || e.key === ' ') choose(at)
    else if (e.key.length === 1) {
      // typeahead with a 500 ms buffer
      const now = e.timeStamp
      const t = typed.current
      t.text = now - t.time < 500 ? t.text + e.key.toLowerCase() : e.key.toLowerCase()
      t.time = now
      const hit = options.findIndex((o) => o.label.toLowerCase().startsWith(t.text))
      if (hit >= 0) setAt(hit)
    } else return
    if (e.key !== 'Tab') e.preventDefault()
  }

  return (
    <div className={s.dd} ref={root}>
      <button
        type="button"
        className={s.ddTrigger}
        role="combobox"
        aria-haspopup="listbox"
        aria-expanded={open}
        aria-controls={`${id}-list`}
        aria-activedescendant={open ? `${id}-${String(at)}` : undefined}
        aria-label={`${label}: ${options.find((o) => o.value === value)?.label ?? text}`}
        title={text}
        disabled={disabled}
        onClick={() => {
          if (open) setOpen(false)
          else show()
        }}
        onKeyDown={onKey}
        onBlur={(e) => {
          if (root.current?.contains(e.relatedTarget) !== true) setOpen(false)
        }}
      >
        <span>{text}</span>
        <svg width={6} height={4} viewBox="0 0 6 4" aria-hidden="true">
          <path d="M0.5 0.5L3 3.5L5.5 0.5" fill="none" stroke="currentColor" strokeWidth={1} />
        </svg>
      </button>
      {open ? (
        <div
          className={s.ddList}
          role="listbox"
          id={`${id}-list`}
          aria-label={label}
          ref={list}
          tabIndex={-1}
        >
          {options.length === 0 ? <div className={s.ddEmpty}>Nothing to choose yet</div> : null}
          {options.map((o, i) => (
            // the trigger keeps the focus and owns the keyboard (aria-activedescendant); a click chooses
            // eslint-disable-next-line jsx-a11y/click-events-have-key-events
            <div
              key={o.value}
              tabIndex={-1}
              id={`${id}-${String(i)}`}
              data-i={i}
              role="option"
              aria-selected={o.value === value}
              className={`${s.ddOption} ${i === at ? s.ddAt : ''}`}
              onMouseEnter={() => {
                setAt(i)
              }}
              onMouseDown={(e) => {
                // keep the focus on the trigger
                e.preventDefault()
              }}
              onClick={() => {
                choose(i)
              }}
            >
              <i className={o.value === value ? s.ddMark : undefined} />
              <span>{o.label}</span>
              {o.note !== undefined ? <em>{o.note}</em> : null}
            </div>
          ))}
        </div>
      ) : null}
    </div>
  )
}
