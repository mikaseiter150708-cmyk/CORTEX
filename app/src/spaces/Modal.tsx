// Confirmation dialog of 08 §3.23 for pages: scrim, a 440 px box, focus stays inside, Esc closes.
// The primary button is the default (Enter); a Danger button is never the default.
import { useEffect, useRef, type ReactElement, type ReactNode } from 'react'
import page from '../ledger/ledger.module.css'

export function Modal({
  title,
  onClose,
  children,
  actions,
}: {
  title: string
  onClose: () => void
  children?: ReactNode
  /** The buttons, right-aligned; mark the default one with `data-default`. */
  actions: ReactNode
}): ReactElement {
  const box = useRef<HTMLDivElement>(null)
  const close = useRef(onClose)
  useEffect(() => {
    close.current = onClose
  })

  useEffect(() => {
    const before = document.activeElement
    const first =
      box.current?.querySelector<HTMLElement>('[data-autofocus]') ??
      box.current?.querySelector<HTMLElement>('[data-default]')
    first?.focus()
    const onKey = (e: KeyboardEvent): void => {
      if (e.key === 'Escape') {
        // Esc closes the dialog only, not what is open behind it
        e.stopImmediatePropagation()
        e.preventDefault()
        close.current()
      } else if (e.key === 'Tab') {
        const f = Array.from(
          box.current?.querySelectorAll<HTMLElement>(
            'button:not(:disabled), input:not(:disabled), textarea:not(:disabled)',
          ) ?? [],
        )
        const head = f[0]
        const tail = f[f.length - 1]
        if (head === undefined || tail === undefined) return
        if (e.shiftKey && document.activeElement === head) {
          e.preventDefault()
          tail.focus()
        } else if (!e.shiftKey && document.activeElement === tail) {
          e.preventDefault()
          head.focus()
        } else if (box.current?.contains(document.activeElement) !== true) {
          e.preventDefault()
          head.focus()
        }
      }
    }
    window.addEventListener('keydown', onKey, true)
    return () => {
      window.removeEventListener('keydown', onKey, true)
      if (before instanceof HTMLElement) before.focus()
    }
  }, [])

  return (
    <div className={page.scrim}>
      <div className={page.modal} role="dialog" aria-modal="true" aria-label={title} ref={box}>
        <h2 className={page.modalTitle}>{title}</h2>
        {children}
        <div className={page.modalActions}>{actions}</div>
      </div>
    </div>
  )
}
