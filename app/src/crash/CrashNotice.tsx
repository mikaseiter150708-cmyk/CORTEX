// After a crash of the service or the app (07 §8.10): a quiet line with "Open log folder". The report
// stays on this Mac; nothing is sent.
import { useEffect, type ReactElement } from 'react'
import { recordOpen } from '../boot/flow'
import { day } from '../lib/format'
import { openLogFolder } from '../lib/shellBridge'
import page from '../ledger/ledger.module.css'
import s from './crash.module.css'
import { useCrashes } from './store'

export function CrashNotice(): ReactElement | null {
  const newest = useCrashes((st) => st.newest)
  const count = useCrashes((st) => st.count)
  useEffect(() => {
    void useCrashes.getState().load()
  }, [])
  if (newest === null || !recordOpen()) return null
  return (
    <div className={s.notice} role="status">
      <p className={s.text}>
        CORTEX stopped unexpectedly{count > 1 ? ` ${String(count)} times` : ''} and started again. Nothing was
        lost or sent. <span className={s.when}>{day(newest.at)}</span>
      </p>
      <button
        type="button"
        className={page.button}
        onClick={() => {
          openLogFolder()
        }}
      >
        Open log folder
      </button>
      <button
        type="button"
        className={page.button}
        onClick={() => {
          void useCrashes.getState().dismiss()
        }}
      >
        Dismiss
      </button>
    </div>
  )
}
