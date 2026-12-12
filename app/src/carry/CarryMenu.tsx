// The context menu of a conversation (08 §3.20, spec 25 §5 "Carry over…"): opens at the cursor,
// ↑/↓ move, Enter chooses, Esc closes. Used on the conversation of an entry (inspector) and on the
// rows of the list of suggestions.
import { useEffect, useRef, type ReactElement } from 'react'
import { createPortal } from 'react-dom'
import s from './carry.module.css'

export interface MenuItem {
  label: string
  onSelect: () => void
}

/** Where the menu goes: at `x`, under the row it belongs to (so the row stays readable), above the
 *  row when there is no room below; inside the window. Without a row, at the cursor. */
export function menuPlace(
  x: number,
  y: number,
  n: number,
  win: { w: number; h: number },
  row?: { top: number; bottom: number },
): { left: number; top: number } {
  const h = 8 + n * 22
  const left = Math.max(4, Math.min(x, win.w - 220))
  if (row === undefined) return { left, top: Math.max(4, Math.min(y, win.h - h)) }
  const below = row.bottom + 2
  if (below + h <= win.h) return { left, top: below }
  return { left, top: Math.max(4, row.top - 2 - h) }
}

export function ContextMenu({
  x,
  y,
  row,
  items,
  onClose,
}: {
  x: number
  y: number
  /** the row the menu belongs to (its top and bottom in the window), kept uncovered */
  row?: { top: number; bottom: number }
  items: MenuItem[]
  onClose: () => void
}): ReactElement {
  const box = useRef<HTMLDivElement>(null)
  const close = useRef(onClose)
  useEffect(() => {
    close.current = onClose
  })
  useEffect(() => {
    const buttons = (): HTMLButtonElement[] =>
      Array.from(box.current?.querySelectorAll<HTMLButtonElement>('[role="menuitem"]') ?? [])
    buttons()[0]?.focus()
    const onKey = (e: KeyboardEvent): void => {
      const list = buttons()
      const at = list.findIndex((b) => b === document.activeElement)
      if (e.key === 'Escape') {
        e.stopImmediatePropagation()
        e.preventDefault()
        close.current()
      } else if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
        e.preventDefault()
        const n = list.length
        if (n === 0) return
        const next = e.key === 'ArrowDown' ? (at + 1) % n : (at - 1 + n) % n
        list[next]?.focus()
      }
    }
    const onDown = (e: MouseEvent): void => {
      if (!(e.target instanceof Node) || box.current?.contains(e.target) !== true) close.current()
    }
    window.addEventListener('keydown', onKey, true)
    window.addEventListener('mousedown', onDown, true)
    return () => {
      window.removeEventListener('keydown', onKey, true)
      window.removeEventListener('mousedown', onDown, true)
    }
  }, [])
  // under its row, flipped above it at the window's bottom edge
  const { left, top } = menuPlace(x, y, items.length, { w: window.innerWidth, h: window.innerHeight }, row)
  // in the body: a sheet that slides in (a transform) would make the window's coordinates relative
  // to itself and move the menu away from its row
  return createPortal(
    <div className={s.menu} role="menu" ref={box} style={{ left, top }}>
      {items.map((it) => (
        <button
          key={it.label}
          type="button"
          role="menuitem"
          className={s.menuItem}
          onClick={() => {
            close.current()
            it.onSelect()
          }}
        >
          {it.label}
        </button>
      ))}
    </div>,
    document.body,
  )
}
