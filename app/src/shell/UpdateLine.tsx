// The update line of the status zone (07 §8.7): "Update 1.2.0 ready · Restart". The app says so with
// the window event `cortex:update-ready` once a newer version is downloaded and its signature
// matches the key built into CORTEX (app/src-tauri/src/updates.rs); "Restart" asks the app to
// install it (the signature is checked once more) and start again. Without that event nothing shows.
import { useEffect, useState, type ReactElement } from 'react'
import s from './shell.module.css'

const VERSION = /^[0-9A-Za-z.-]{1,32}$/

export function UpdateLine(): ReactElement | null {
  const [version, setVersion] = useState<string | null>(null)
  const [busy, setBusy] = useState(false)
  useEffect(() => {
    const on = (e: Event): void => {
      const v = (e as CustomEvent<{ version?: unknown } | null>).detail?.version
      if (typeof v === 'string' && VERSION.test(v)) setVersion(v)
    }
    window.addEventListener('cortex:update-ready', on)
    return () => {
      window.removeEventListener('cortex:update-ready', on)
    }
  }, [])
  if (version === null) return null
  return (
    <div className={s.statusLine} aria-live="polite">
      <strong>Update {version} ready</strong>
      <button
        type="button"
        className={s.updateRestart}
        disabled={busy}
        onClick={() => {
          setBusy(true)
          const t = window.__TAURI_INTERNALS__
          void (t?.invoke('update_restart') ?? Promise.resolve()).catch(() => {
            setBusy(false)
          })
        }}
      >
        {busy ? 'Restarting…' : 'Restart'}
      </button>
    </div>
  )
}
