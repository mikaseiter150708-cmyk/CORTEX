// Export (08 §5.1 item 10): "Export counts" (CSV of the numbers shown) and "Export picture" (PNG 2×,
// SVG, Transparent PNG). Every file goes through the service into the record's `exports/` folder; the
// page never picks a path. Success → toast "Saved {file}" with a link that offers the file.
import { useEffect, useState, type ReactElement } from 'react'
import type { Written } from './model'
import type { PictureKind } from './picture'
import { exportUrl, useTables } from './store'
import shell from '../shell/shell.module.css'
import s from './tables.module.css'

const KIND_LABEL: Record<PictureKind, string> = {
  png: 'PNG 2×',
  svg: 'SVG',
  'png-transparent': 'Transparent PNG',
}

const reason = (e: unknown): string => (e instanceof Error ? e.message : 'The file could not be saved.')

export function Exports({
  where,
  counts,
  picture,
  kinds,
  menuSignal = 0,
}: {
  /** Which panel this is (each shows its own toast). */
  where: 'lens' | 'builder'
  counts: () => Promise<Written>
  picture: (kind: PictureKind) => Promise<Written>
  kinds: readonly PictureKind[]
  /** Bumped by the "export" link of an empty SAVED TABLES: opens the picture choices. */
  menuSignal?: number | undefined
}): ReactElement {
  const toast = useTables((st) => st.toast)
  const showToast = useTables((st) => st.showToast)
  const [open, setOpen] = useState(false)
  // the "export" link of an empty SAVED TABLES opens the choices until they are closed again
  const [dismissed, setDismissed] = useState(0)
  const menu = open || menuSignal > dismissed
  const setMenu = (v: boolean): void => {
    setOpen(v)
    if (!v) setDismissed(menuSignal)
  }
  const [busy, setBusy] = useState(false)
  const run = (f: () => Promise<Written>): void => {
    setBusy(true)
    f()
      .then((w) => {
        showToast({ text: `Saved ${w.file}`, file: w.file, error: false, where })
      })
      .catch((e: unknown) => {
        showToast({ text: reason(e), file: null, error: true, where })
      })
      .finally(() => {
        setBusy(false)
        setMenu(false)
      })
  }
  useEffect(() => {
    if (toast === null || toast.where !== where) return undefined
    const t = window.setTimeout(() => {
      showToast(null)
    }, 5000)
    return () => {
      window.clearTimeout(t)
    }
  }, [toast, where, showToast])
  return (
    <div className={shell.exports}>
      <button
        className={shell.ghost}
        disabled={busy}
        onClick={() => {
          run(counts)
        }}
      >
        Export counts
      </button>
      <button
        className={shell.ghost}
        disabled={busy}
        aria-expanded={menu}
        onClick={() => {
          if (kinds.length === 1) {
            const k = kinds[0]
            if (k !== undefined) run(() => picture(k))
          } else setMenu(!menu)
        }}
      >
        Export picture
      </button>
      {menu ? (
        <div className={s.exportMenu} role="menu" aria-label="Picture format">
          {kinds.map((k) => (
            <button
              key={k}
              role="menuitem"
              onClick={() => {
                run(() => picture(k))
              }}
            >
              {KIND_LABEL[k]}
            </button>
          ))}
        </div>
      ) : null}
      {toast !== null && toast.where === where ? (
        <div className={`${s.toast} ${toast.error ? s.toastError : ''}`} role="status">
          <span>{toast.text}</span>
          {toast.file !== null ? (
            <a href={exportUrl(toast.file)} download={toast.file}>
              Show file
            </a>
          ) : null}
          <button
            aria-label="Close"
            onClick={() => {
              showToast(null)
            }}
          >
            ×
          </button>
        </div>
      ) : null}
    </div>
  )
}
