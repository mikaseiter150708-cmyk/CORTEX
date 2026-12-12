// The progress line of a running model call (critic 8A G15): stage, elapsed time, Cancel. It stands
// at the bottom of the window while a call runs and goes when it ends.
import { useEffect, useState, type ReactElement } from 'react'
import { z } from 'zod'
import { getJson, sendJson, subscribe } from '../lib/api'
import { apply, elapsed, Runs, type Run } from './model'
import s from './modelruns.module.css'

export function ModelRuns(): ReactElement | null {
  const [runs, setRuns] = useState<Run[]>([])
  const [now, setNow] = useState(() => Date.now())
  useEffect(() => {
    let live = true
    void getJson(Runs, '/api/builtin/runs')
      .then((r) => {
        if (live) setRuns(r.runs)
      })
      .catch(() => undefined)
    const stop = subscribe(
      (_kind, data) => {
        setRuns((prev) => apply(prev, data))
      },
      ['model.run'],
    )
    return () => {
      live = false
      stop()
    }
  }, [])
  useEffect(() => {
    if (runs.length === 0) return undefined
    const t = window.setInterval(() => {
      setNow(Date.now())
    }, 1000)
    return () => {
      window.clearInterval(t)
    }
  }, [runs.length])
  if (runs.length === 0) return null
  return (
    <div className={s.bar} role="status" aria-label="Model calls running">
      {runs.map((r) => (
        <div key={r.id} className={s.run}>
          <span className={s.what}>Built-in model</span>
          <span className={s.stage}>{r.stage}</span>
          <span className={s.time}>{elapsed(r.started_at, now)}</span>
          <button
            type="button"
            className={s.cancel}
            disabled={r.cancelled}
            onClick={() => {
              void sendJson(z.unknown(), `/api/builtin/runs/${String(r.id)}/cancel`, {}).catch(
                () => undefined,
              )
            }}
          >
            {r.cancelled ? 'Cancelling…' : 'Cancel'}
          </button>
        </div>
      ))}
    </div>
  )
}
