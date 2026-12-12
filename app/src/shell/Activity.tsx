// Activity, the job monitor (08 §5.37): a popover 360 × at most 480 from the Activity icon (top
// right of zone C) and from the status line. Jobs as rows: what it is, what it works on, a progress
// bar (08 §3.26), size / speed / time left in mono-s, Pause / Resume / Cancel. A failed job shows its
// text and "Retry". The model download of the built-in AI is one of these jobs (spec 22 §1): its row
// reads the same job and the same sentence as Settings → Models.
import { useEffect, useState, type ReactElement } from 'react'
import { z } from 'zod'
import { create } from 'zustand'
import { Icon } from '../design/icons'
import { ApiError, getJson, sendConfirmed, sendJson } from '../lib/api'
import { progressText } from '../settings/builtin'
import page from '../ledger/ledger.module.css'
import s from './activity.module.css'

export const useActivity = create<{ open: boolean; setOpen: (o: boolean) => void }>((set) => ({
  open: false,
  setOpen: (open) => {
    set({ open })
  },
}))

const Job = z
  .object({
    id: z.string(),
    type: z.string(),
    payload: z.unknown(),
    status: z.string(),
    progress: z.number(),
    progress_detail: z.unknown(),
    error: z.string().nullable().optional(),
    created_at: z.number(),
  })
  .loose()
export type ActivityJob = z.infer<typeof Job>
const Jobs = z.object({ jobs: z.array(Job) }).loose()
const Ok = z.unknown()

/** What a job is, in the person's words (never the internal kind). */
const KIND: Record<string, string> = {
  model_download: 'Model download',
  builtin_bench: 'Speed test of the built-in AI',
  classify: 'Sorting entries',
  classify_fields: 'Sorting entries',
  facts: 'Finding facts',
  lessons: 'Updating lessons',
  prefs: 'Noting preferences and decisions',
  notes: 'Writing notes',
  embed: 'Reading for search',
  run_schema: 'Table run',
  import_source: 'Bringing in a source',
  import_path: 'Bringing in files',
  chunk: 'Cutting long entries into passages',
  extract_conv: 'Reading conversations for facts',
  extract_prefs_decisions: 'Noting preferences and decisions',
  extract_directions: 'Noting open questions and plans',
  reconcile_facts: 'Checking facts against each other',
  resolve_entities: 'Finding the same names',
  detect_outcomes: 'Finding how things turned out',
  detect_lessons: 'Finding lessons',
  merge_lessons: 'Updating lessons',
  write_notes: 'Writing notes',
  assign_folders: 'Sorting into folders',
}

/** Model names of the built-in AI's catalogue as the download job names them. */
const MODEL: Record<string, string> = { 'qwen3.5-4b': 'Qwen3.5 4B' }

export function kindLabel(kind: string): string {
  return KIND[kind] ?? 'Background work'
}

const ACTIVE = ['queued', 'running', 'retry_wait', 'paused', 'blocked', 'failed']

/** How many finished jobs the list keeps under the running ones. */
const DONE_SHOWN = 4

/** How long a finished job stays in the list. */
const DONE_SHOWN_MS = 24 * 3600 * 1000

/** The rows Activity shows: every job that is not finished, then the ones finished in the last day
 *  (newest first). Internal ticks (the Pulse's minute job) are not the person's work. */
export function activityRows(jobs: ActivityJob[], now: number): ActivityJob[] {
  const mine = jobs.filter((j) => j.type !== 'pulse_minutely')
  const active = mine.filter((j) => ACTIVE.includes(j.status))
  const done = mine.filter((j) => j.status === 'done' && now - j.created_at < DONE_SHOWN_MS)
  return [...active.slice(0, 12), ...done.slice(0, DONE_SHOWN)]
}

/** The line under a row: the download's size, speed and time left (the same text as Settings →
 *  Models), a percentage for other work, the error of a failed job. */
export function jobLine(j: ActivityJob): string {
  if (j.status === 'failed') return j.error ?? 'Stopped with an error.'
  if (j.status === 'done') {
    const d = (j.progress_detail ?? {}) as { total?: number }
    return typeof d.total === 'number' ? `${(d.total / 1e9).toFixed(1)} GB · checked` : 'finished'
  }
  if (j.type === 'model_download') return progressText(j.progress_detail, j.status)
  const pct = `${String(Math.round(j.progress * 100))} %`
  if (j.status === 'paused') return `${pct} · paused`
  return j.status === 'blocked' ? `${pct} · waits until it can run` : pct
}

/** The status word of a row (mono, upper case). */
export function statusWord(status: string): string {
  switch (status) {
    case 'running':
      return 'running'
    case 'queued':
    case 'retry_wait':
      return 'waiting'
    case 'paused':
      return 'paused'
    case 'blocked':
      return 'waiting'
    case 'failed':
      return 'failed'
    case 'done':
      return 'done'
    default:
      return status
  }
}

function subject(j: ActivityJob): string | null {
  const p = (j.payload ?? {}) as { model?: string }
  if (j.type === 'model_download' && typeof p.model === 'string') return MODEL[p.model] ?? p.model
  return null
}

function Row({ j, reload }: { j: ActivityJob; reload: () => void }): ReactElement {
  const [problem, setProblem] = useState<string | null>(null)
  const act = (p: Promise<unknown>): void => {
    p.then(() => {
      setProblem(null)
      reload()
    }).catch((e: unknown) => {
      setProblem(e instanceof ApiError ? e.message : 'Something went wrong.')
    })
  }
  const download = j.type === 'model_download'
  const model = ((j.payload ?? {}) as { model?: string }).model
  const running = ['queued', 'running', 'retry_wait'].includes(j.status)
  const paused = j.status === 'paused'
  const what = subject(j)
  return (
    <li className={s.row} data-state={j.status}>
      <div className={s.head}>
        <span className={s.kind}>{kindLabel(j.type)}</span>
        {what !== null ? <span className={s.subject}>{what}</span> : null}
        <span className={s.status}>{statusWord(j.status)}</span>
      </div>
      <span
        className={s.track}
        role="progressbar"
        aria-valuemin={0}
        aria-valuemax={100}
        aria-valuenow={Math.round((j.status === 'done' ? 1 : j.progress) * 100)}
        aria-label={kindLabel(j.type)}
      >
        <i
          className={s.fill}
          style={{ width: `${String(Math.round((j.status === 'done' ? 1 : j.progress) * 1000) / 10)}%` }}
        />
      </span>
      <div className={s.foot}>
        <span className={s.line}>{jobLine(j)}</span>
        {running ? (
          <button
            type="button"
            className={page.button}
            onClick={() => {
              act(
                download
                  ? sendJson(Ok, '/api/builtin/download/pause', {})
                  : sendJson(Ok, `/api/jobs/${j.id}/pause`, {}),
              )
            }}
          >
            Pause
          </button>
        ) : null}
        {paused ? (
          <button
            type="button"
            className={page.button}
            onClick={() => {
              act(
                download && model !== undefined
                  ? sendConfirmed(Ok, '/api/builtin/download', { model })
                  : sendJson(Ok, `/api/jobs/${j.id}/resume`, {}),
              )
            }}
          >
            Resume
          </button>
        ) : null}
        {j.status === 'failed' && download && model !== undefined ? (
          <button
            type="button"
            className={page.button}
            onClick={() => {
              act(sendConfirmed(Ok, '/api/builtin/download', { model }))
            }}
          >
            Retry
          </button>
        ) : null}
        {running || paused ? (
          <button
            type="button"
            className={s.cancel}
            aria-label={`Cancel ${kindLabel(j.type)}`}
            title="Cancel"
            onClick={() => {
              act(sendJson(Ok, `/api/jobs/${j.id}/cancel`, {}))
            }}
          >
            <Icon name="close" />
          </button>
        ) : null}
      </div>
      {problem !== null ? (
        <p className={s.problem} role="alert">
          {problem}
        </p>
      ) : null}
    </li>
  )
}

/** The popover itself; reads `GET /api/jobs` when it opens and every 2 s while it is open. */
export function Activity(): ReactElement | null {
  const open = useActivity((st) => st.open)
  const [jobs, setJobs] = useState<ActivityJob[] | null>(null)
  // when the list was read: finished jobs older than a day are left out against this moment
  const [readAt, setReadAt] = useState(0)
  const [error, setError] = useState<string | null>(null)
  const [tick, setTick] = useState(0)
  useEffect(() => {
    if (!open) return undefined
    let live = true
    const read = (): void => {
      getJson(Jobs, '/api/jobs')
        .then((v) => {
          if (live) {
            setJobs(v.jobs)
            setReadAt(Date.now())
            setError(null)
          }
        })
        .catch((e: unknown) => {
          if (live) setError(e instanceof ApiError ? e.message : 'Activity could not be read.')
        })
    }
    read()
    const t = window.setInterval(read, 2000)
    return () => {
      live = false
      window.clearInterval(t)
    }
  }, [open, tick])
  useEffect(() => {
    // ⌥⌘A (Window → Activity, 08 §6)
    const onKey = (e: KeyboardEvent): void => {
      if (e.metaKey && e.altKey && !e.shiftKey && e.code === 'KeyA') {
        e.preventDefault()
        useActivity.getState().setOpen(!useActivity.getState().open)
      }
    }
    window.addEventListener('keydown', onKey)
    return () => {
      window.removeEventListener('keydown', onKey)
    }
  }, [])
  useEffect(() => {
    if (!open) return undefined
    const onKey = (e: KeyboardEvent): void => {
      if (e.key === 'Escape') useActivity.getState().setOpen(false)
    }
    window.addEventListener('keydown', onKey)
    return () => {
      window.removeEventListener('keydown', onKey)
    }
  }, [open])
  if (!open) return null
  const rows = jobs === null ? [] : activityRows(jobs, readAt)
  const reload = (): void => {
    setTick((t) => t + 1)
  }
  const running = rows.filter((j) => ['queued', 'running', 'retry_wait'].includes(j.status))
  return (
    <section className={s.pop} role="dialog" aria-label="Activity" data-activity="">
      <header className={s.top}>
        <h2 className="label">Activity</h2>
        <button
          type="button"
          className={s.cancel}
          aria-label="Close Activity"
          title="Close"
          onClick={() => {
            useActivity.getState().setOpen(false)
          }}
        >
          <Icon name="close" />
        </button>
      </header>
      {error !== null ? <p className={s.empty}>{error}</p> : null}
      {jobs !== null && rows.length === 0 && error === null ? (
        <p className={s.empty}>Nothing is running.</p>
      ) : null}
      {jobs === null && error === null ? <p className={s.empty}>reading…</p> : null}
      {rows.length > 0 ? (
        <ul className={s.list}>
          {rows.map((j) => (
            <Row key={j.id} j={j} reload={reload} />
          ))}
        </ul>
      ) : null}
      <footer className={s.bottom}>
        <button
          type="button"
          className={page.button}
          disabled={running.length === 0}
          onClick={() => {
            void Promise.all(
              running.map((j) =>
                j.type === 'model_download'
                  ? sendJson(Ok, '/api/builtin/download/pause', {})
                  : sendJson(Ok, `/api/jobs/${j.id}/pause`, {}),
              ),
            )
              .catch(() => undefined)
              .finally(reload)
          }}
        >
          Pause all
        </button>
      </footer>
    </section>
  )
}
