// Learn → Cards → Statistics (spec/15 A6) in the CORTEX look: today in three numbers, the plain-text
// answer as the ANSWERS give it, due cards of the next 30 days, the review calendar, intervals, retention
// per deck, study time per day and the streak — without pressure (no red, no warnings). Calm and Off show
// the very same numbers; only Full lets the bars grow in.
import { type ReactElement } from 'react'
import { useViz } from '../canvas/vizStore'
import { bars, calendarGrid, calendarMonths, heat, intervalsCaption, pct, studyTime } from './cards'
import { useCards } from './cardsStore'
import s from './cards.module.css'

const PERIODS: [number, string][] = [
  [7, 'Week'],
  [30, 'Month'],
  [365, 'Year'],
]

function Bars({
  values,
  label,
  unit,
  from,
  to,
}: {
  values: number[]
  label: string
  unit: string
  /** the words under the first and the last bar (the time axis) */
  from: string
  to: string
}): ReactElement {
  const h = bars(values, 64)
  const max = Math.max(0, ...values)
  return (
    <figure className={s.chart} aria-label={label}>
      <figcaption className="label">{label}</figcaption>
      <div className={s.barPlot}>
        <span className={s.barScale} aria-label="Highest bar">
          {max} {unit}
        </span>
        <svg viewBox={`0 0 ${String(values.length * 8)} 64`} preserveAspectRatio="none" className={s.barSvg}>
          {h.map((v, i) => (
            <rect key={i} x={i * 8 + 1} y={64 - v} width={6} height={v} className={s.bar}>
              <title>{`${String(values[i] ?? 0)} ${unit}`}</title>
            </rect>
          ))}
        </svg>
      </div>
      <div className={s.barAxis}>
        <span>{from}</span>
        <span>{to}</span>
      </div>
    </figure>
  )
}

export function StatsView(): ReactElement {
  const st = useCards((x) => x.stats)
  const period = useCards((x) => x.period)
  const motion = useViz((x) => x.motion)
  const decks = useCards((x) => x.decks)
  if (st === null) return <p className={s.muted}>Counting…</p>
  const today = new Date()
  const end = `${String(today.getFullYear())}-${String(today.getMonth() + 1).padStart(2, '0')}-${String(today.getDate()).padStart(2, '0')}`
  const grid = calendarGrid(st.calendar, end)
  const months = calendarMonths(end)
  // top-level decks with no review in the period: named, so the list above is not read as all decks
  const seen = new Set(st.decks.map((d) => d.deck))
  const resting = [...new Set((decks?.decks ?? []).map((d) => d.name.split('::')[0] ?? d.name))].filter(
    (n) => !seen.has(n) && !n.startsWith('Filtered'),
  )
  const max = Math.max(0, ...Object.values(st.calendar))
  const L = [s.h0, s.h1, s.h2, s.h3, s.h4]
  return (
    <div className={s.stats} data-motion={motion}>
      <div className={s.seg} role="tablist" aria-label="Period">
        {PERIODS.map(([d, l]) => (
          <button
            key={d}
            type="button"
            role="tab"
            aria-selected={period === d}
            onClick={() => {
              void useCards.getState().loadStats(d)
            }}
          >
            {l}
          </button>
        ))}
      </div>
      <p className={s.answer} data-answer>
        {st.text}
      </p>
      <dl className={s.today}>
        <div>
          <dt className="label">Studied today</dt>
          <dd data-num="studied">{st.today.studied}</dd>
        </div>
        <div>
          <dt className="label">Time</dt>
          <dd data-num="time">{studyTime(st.today.seconds)}</dd>
        </div>
        <div>
          <dt className="label">Recall today</dt>
          <dd data-num="recall-today">{pct(st.today.retention)}</dd>
        </div>
        <div>
          <dt className="label">Recall · {st.period_days} days</dt>
          <dd data-num="recall">{pct(st.retention)}</dd>
        </div>
        <div>
          <dt className="label">Streak</dt>
          <dd data-num="streak">
            {st.streak} {st.streak === 1 ? 'day' : 'days'}
          </dd>
        </div>
      </dl>
      <div className={s.charts}>
        <Bars
          values={st.forecast}
          label="Due · next 30 days"
          unit="cards"
          from={`today (${String(st.forecast[0] ?? 0)}, overdue included)`}
          to="in 30 days"
        />
        <Bars
          values={st.minutes}
          label="Minutes per day · last 30 days"
          unit="min"
          from="30 days ago"
          to="today"
        />
        <figure className={s.chart} aria-label="Intervals">
          <figcaption className="label">{intervalsCaption(st.states)}</figcaption>
          <ul className={s.hbars}>
            {st.intervals.map(([l, n]) => {
              const all = Math.max(1, ...st.intervals.map((x) => x[1]))
              return (
                <li key={l}>
                  <span className={s.hLabel}>{l}</span>
                  <i style={{ width: `${String((n / all) * 100)}%` }} />
                  <span className={s.hVal}>{n}</span>
                </li>
              )
            })}
          </ul>
        </figure>
        <figure className={s.chart} aria-label="Recall per deck">
          <figcaption className="label">
            Recall per deck · reviewed in these {st.period_days} days · weakest first
          </figcaption>
          {st.decks.length === 0 ? <p className={s.muted}>No reviews in this period.</p> : null}
          <ul className={s.hbars}>
            {st.decks.map((d) => (
              <li key={d.deck}>
                <span className={s.hLabel} title={d.deck}>
                  {d.deck}
                </span>
                <i style={{ width: `${String(d.retention * 100)}%` }} />
                <span className={s.hVal}>{pct(d.retention)}</span>
              </li>
            ))}
          </ul>
          {resting.length > 0 ? (
            <p className={s.muted}>
              Not reviewed in these {st.period_days} days: {resting.join(', ')}.
            </p>
          ) : null}
        </figure>
      </div>
      <figure className={s.calendar} aria-label="Review calendar">
        <figcaption className="label">Review calendar · one year</figcaption>
        <div className={s.calGrid}>
          <div className={s.calDays} aria-hidden="true">
            <span />
            {['Mon', '', 'Wed', '', 'Fri', '', ''].map((d, i) => (
              <span key={i}>{d}</span>
            ))}
          </div>
          {grid.map((w, wi) => (
            <div key={wi} className={s.calWeek}>
              <span className={s.calMonth}>{months[wi]}</span>
              {w.map((n, di) => (
                <i key={di} className={L[heat(n, max)]} title={`${String(n)} answers`} />
              ))}
            </div>
          ))}
        </div>
        <div className={s.calScale}>
          <span>0</span>
          {L.map((c, i) => (
            <i key={i} className={c} />
          ))}
          <span>{max} answers a day</span>
        </div>
      </figure>
    </div>
  )
}
