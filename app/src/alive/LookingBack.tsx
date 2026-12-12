// You → Looking back (08 §5.18): drifts, breaks and comebacks in the person's own writing, each
// with two of their own sentences. A look at one's own thinking, not a diagnosis.
import { useEffect, type ReactElement } from 'react'
import page from '../ledger/ledger.module.css'
import { useStore } from '../lib/store'
import { emptyLookback, period, type LookRow } from './model'
import { useLookback } from './store'
import s from './alive.module.css'

function Rows({ title, rows }: { title: string; rows: LookRow[] }): ReactElement {
  return (
    <section className={s.section} aria-label={title}>
      <header className={s.sectionHead}>
        <span className="label">
          {title} · {String(rows.length)}
        </span>
      </header>
      {rows.length === 0 ? (
        <p className={s.note}>None.</p>
      ) : (
        <ul className={s.rows}>
          {rows.map((r) => (
            <li key={`${r.topic}${r.from}${r.to}`} className={s.look}>
              <div className={s.lookHead}>
                <span className={s.lookTopic}>{r.topic}</span>
                <span className={s.rowMeta}>{period(r)}</span>
              </div>
              <p className={s.lookSentence}>{r.sentence}</p>
              {r.quotes.map((q) => (
                <p key={q.record_id} className={s.lookQuote}>
                  <em>You: “{q.text}”</em> · {q.day}{' '}
                  <button
                    type="button"
                    className={page.ghost}
                    onClick={() => {
                      void useStore.getState().select(q.record_id)
                    }}
                  >
                    Look
                  </button>
                </p>
              ))}
            </li>
          ))}
        </ul>
      )}
    </section>
  )
}

export function LookingBack(): ReactElement {
  const data = useLookback((st) => st.data)
  const error = useLookback((st) => st.error)
  useEffect(() => {
    void useLookback.getState().load()
  }, [])
  return (
    <div className={s.body}>
      <p className={s.subtitle}>
        What have I thought over time, and what keeps coming back? A look at your own thinking, not a medical
        or psychological service.
      </p>
      {error !== null ? (
        <p className={s.note} role="alert">
          Could not load. {error}
        </p>
      ) : data === null ? (
        <div className={s.loadingLine} role="progressbar" aria-label="Loading" />
      ) : data.too_early && emptyLookback(data) ? (
        <p className={s.note}>Not enough time has passed to see patterns. Come back after a few months.</p>
      ) : (
        <>
          <Rows title="Drifts" rows={data.drifts} />
          <Rows title="Breaks" rows={data.breaks} />
          <Rows title="Comebacks" rows={data.comebacks} />
        </>
      )}
    </div>
  )
}
