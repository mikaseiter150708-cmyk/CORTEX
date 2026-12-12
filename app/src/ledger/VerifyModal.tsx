// Verify ledger (08 §5.12, 06 §3): runs the check over the whole chain and shows one 8 × 8 square per
// day — green = ok, red = broken, hollow = still open — with the sentence of the spec underneath.
import { useCallback, useEffect, useRef, useState, type ReactElement } from 'react'
import { ApiError, verifyLedger, type VerifyOutcome } from '../lib/api'
import { sentenceCount } from '../lib/format'
import { useStore } from '../lib/store'
import { dayLabel, locateSeq } from './model'
import { useLedger } from './store'
import s from './ledger.module.css'

type Run = { state: 'running' } | { state: 'done'; out: VerifyOutcome } | { state: 'failed'; why: string }

export function VerifyModal(): ReactElement {
  const days = useLedger((st) => st.data?.days)
  const [run, setRun] = useState<Run>({ state: 'running' })
  const [details, setDetails] = useState(false)
  const box = useRef<HTMLDivElement>(null)
  const started = useRef(false)

  const start = useCallback((): void => {
    setRun({ state: 'running' })
    verifyLedger()
      .then((out) => {
        setRun({ state: 'done', out })
        // the table shows the result too: broken days and rows, the last run in the page head
        void useLedger.getState().reload()
        void useStore.getState().refreshStatus()
      })
      .catch((e: unknown) => {
        setRun({ state: 'failed', why: e instanceof ApiError ? e.message : 'The answer could not be read.' })
      })
  }, [])

  useEffect(() => {
    // once per opening (StrictMode mounts twice in development)
    if (started.current) return
    started.current = true
    start()
  }, [start])

  const close = (): void => {
    useLedger.getState().setVerifyOpen(false)
  }

  useEffect(() => {
    const before = document.activeElement
    box.current?.querySelector<HTMLButtonElement>('button[data-default]')?.focus()
    const onKey = (e: KeyboardEvent): void => {
      if (e.key === 'Escape') {
        // Esc closes the dialog only, not the inspector behind it
        e.stopImmediatePropagation()
        e.preventDefault()
        close()
      } else if (e.key === 'Tab') {
        // focus stays inside the dialog
        const f = Array.from(box.current?.querySelectorAll<HTMLElement>('button:not(:disabled)') ?? [])
        const first = f[0]
        const last = f[f.length - 1]
        if (first === undefined || last === undefined) return
        if (e.shiftKey && document.activeElement === first) {
          e.preventDefault()
          last.focus()
        } else if (!e.shiftKey && document.activeElement === last) {
          e.preventDefault()
          first.focus()
        } else if (box.current?.contains(document.activeElement) !== true) {
          e.preventDefault()
          first.focus()
        }
      }
    }
    window.addEventListener('keydown', onKey, true)
    return () => {
      window.removeEventListener('keydown', onKey, true)
      if (before instanceof HTMLElement) before.focus()
    }
  }, [])

  const report = run.state === 'done' ? run.out.report : null
  // oldest day first, like reading a calendar; while it runs the squares are the days we know of
  const squares =
    report !== null
      ? report.days.map((d) => ({ day: d.day, status: d.status }))
      : [...(days ?? [])].reverse().map((d) => ({ day: d.day, status: 'waiting' }))
  const red = report?.findings.find((f) => f.severity === 'red')
  const badSeq = report?.first_bad_seq ?? red?.seq ?? null
  const badDay =
    badSeq !== null && days !== undefined
      ? (days[locateSeq(days, badSeq)?.day ?? -1]?.day ?? red?.day)
      : red?.day
  const hints = report?.findings.filter((f) => f.severity !== 'red').length ?? 0
  const broken = run.state === 'done' && run.out.result === 'broken'

  return (
    <div className={s.scrim}>
      <div
        className={s.modal}
        role="dialog"
        aria-modal="true"
        aria-labelledby="verify-title"
        aria-busy={run.state === 'running'}
        ref={box}
      >
        <h2 id="verify-title" className={s.modalTitle}>
          Verify ledger
        </h2>
        <p className={s.modalText}>
          {run.state === 'running'
            ? 'Checking every entry, every link of the chain and every day block…'
            : run.state === 'failed'
              ? `Verify failed. ${run.why}`
              : 'Every entry, every link of the chain and every day block was checked on this Mac.'}
        </p>
        <i className={`${s.modalLine} ${run.state === 'running' ? s.loadingLine : ''}`} />
        <div className={s.squares} role="img" aria-label={`${String(squares.length)} days`}>
          {squares.map((d, i) => (
            <i
              key={d.day}
              data-status={d.status}
              title={`${dayLabel(d.day)} · ${d.status === 'unsealed' ? 'open' : d.status === 'waiting' ? 'not checked yet' : d.status}`}
              style={
                report !== null
                  ? { animationDelay: `calc(${String(Math.min(i, 20))} * var(--stagger))` }
                  : undefined
              }
            />
          ))}
        </div>
        <p className={`${s.modalResult} ${broken ? s.danger : ''}`} role="status">
          {report === null
            ? run.state === 'running'
              ? `${sentenceCount(squares.length)} ${squares.length === 1 ? 'day' : 'days'} to check`
              : ''
            : broken
              ? `Chain broken${badDay === undefined ? '' : ` on ${dayLabel(badDay)}`}${badSeq === null ? '' : ` at #${String(badSeq)}`}. Entries after it cannot be trusted until you restore a backup.`
              : `${sentenceCount(report.days.length)} ${report.days.length === 1 ? 'day' : 'days'} checked · all green${hints > 0 ? ` · ${String(hints)} ${hints === 1 ? 'note' : 'notes'}` : ''}`}
        </p>
        {report !== null && report.findings.length > 0 ? (
          <>
            <button
              type="button"
              className={s.ghost}
              aria-expanded={details}
              onClick={() => {
                setDetails(!details)
              }}
            >
              Details
            </button>
            {details ? (
              <ul className={`${s.findings} selectable`}>
                {report.findings.slice(0, 50).map((f, i) => (
                  <li key={String(i)} data-severity={f.severity}>
                    {f.check}
                    {f.seq !== undefined ? ` · #${String(f.seq)}` : ''}
                    {f.day !== undefined ? ` · ${f.day}` : ''} · {f.message}
                  </li>
                ))}
                {report.findings.length > 50 ? <li>… {String(report.findings.length - 50)} more</li> : null}
              </ul>
            ) : null}
          </>
        ) : null}
        <div className={s.modalActions}>
          {broken ? (
            <button
              type="button"
              className={s.button}
              disabled
              title="Export report arrives with the report file of the service (no endpoint yet)"
            >
              Export report <span className={s.later}>later</span>
            </button>
          ) : null}
          {broken && badSeq !== null ? (
            <button
              type="button"
              className={s.button}
              onClick={() => {
                close()
                void useLedger.getState().jumpTo(badSeq)
              }}
            >
              Show
            </button>
          ) : null}
          {run.state === 'failed' ? (
            <button type="button" className={s.button} onClick={start}>
              Retry
            </button>
          ) : null}
          <button type="button" className={s.button} data-default="" onClick={close}>
            Close
          </button>
        </div>
      </div>
    </div>
  )
}
