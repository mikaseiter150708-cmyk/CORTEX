// Review → Today, the morning brief (08 §5.2, 05 §15.4) as a page of zone C: four numbers, the
// sections with at most five rows, the sealed block of yesterday. Wording is template + numbers;
// what needs a model says so in No AI.
import { useEffect, useState, type ReactElement, type ReactNode } from 'react'
import { Seal } from '../design/icons'
import { SplitFlap } from '../design/SplitFlap'
import page from '../ledger/ledger.module.css'
import { useViz } from '../canvas/vizStore'
import { useNav } from '../lib/nav'
import { ErrorLine } from './MotionParts'
import { useStore } from '../lib/store'
import {
  firstFive,
  importedLine,
  kpis,
  longDay,
  newSince,
  quiet,
  severityLine,
  shortPrint,
  type Brief,
} from './model'
import { DayBody, RangeNumbers } from './LiveParts'
import { useDay } from './live'
import { useToday } from './store'
import { z } from 'zod'
import { getJson, sendJson } from '../lib/api'
import s from './alive.module.css'

/** Today | Inbox | Daily Review: the parts of Review (08 §4.3, §5.24). */
export function ReviewSwitch(): ReactElement {
  const tab = useNav((st) => st.reviewTab)
  return (
    <div className={page.seg} role="tablist" aria-label="Review">
      {(['today', 'day', 'inbox', 'daily'] as const).map((t) => (
        <button
          key={t}
          type="button"
          role="tab"
          aria-selected={tab === t}
          onClick={() => {
            useNav.getState().setReviewTab(t)
          }}
        >
          {t === 'today' ? 'Today' : t === 'day' ? 'Day' : t === 'inbox' ? 'Inbox' : 'Daily Review'}
        </button>
      ))}
    </div>
  )
}

function Section({
  title,
  count,
  children,
  action,
}: {
  title: string
  count?: number
  children: ReactNode
  action?: ReactElement
}): ReactElement {
  return (
    <section className={s.section} aria-label={title}>
      <header className={s.sectionHead}>
        <span className="label">
          {title}
          {count === undefined ? '' : ` · ${String(count)}`}
        </span>
        {action ?? null}
      </header>
      {children}
    </section>
  )
}

const StrengthAnswer = z.object({ now: z.number().nullable().optional() })

/** A rule's strength now (05 §16): it grows when a rule helps and fades when it is never used. */
function Strength({ id }: { id: string }): ReactElement | null {
  const [v, setV] = useState<number | null>(null)
  useEffect(() => {
    void getJson(StrengthAnswer, `/api/strength/lesson/${encodeURIComponent(id)}`).then(
      (a) => {
        setV(a.now ?? null)
      },
      () => undefined,
    )
  }, [id])
  if (v === null) return null
  return (
    <span className={s.strength} title="Strength: grows when the rule helps, fades when it is never used">
      <span className={s.strengthBar}>
        <span style={{ width: `${String(Math.round(v * 100))}%` }} />
      </span>
      <span className={s.rowMeta}>strength {v.toFixed(2)}</span>
    </span>
  )
}

function More({ n, onClick }: { n: number; onClick: () => void }): ReactElement | null {
  if (n === 0) return null
  return (
    <button type="button" className={page.ghost} onClick={onClick}>
      Show all ({String(n)} more)
    </button>
  )
}

function open(id: string): void {
  void useStore.getState().select(id)
}

function Body({ b }: { b: Brief }): ReactElement {
  const [all, setAll] = useState({ lessons: false, forgotten: false })
  const noAi = b.mode === 'no_ai'
  const needsAi = <p className={s.note}>Needs an AI. Choose one in Settings → Models.</p>
  const lessons = firstFive(b.new_lessons, all.lessons)
  const forgotten = firstFive(b.forgotten_ideas, all.forgotten)
  const [busy, setBusy] = useState<string | null>(null)
  const [restored, setRestored] = useState<string[]>([])
  if (quiet(b))
    return (
      <div className={s.body}>
        <p className={s.note}>Nothing new since yesterday. Your record is quiet.</p>
      </div>
    )
  return (
    <div className={s.body}>
      <div className={s.kpis} role="list" aria-label="Today in numbers">
        {kpis(b).map((k) => (
          <div key={k.label} className={s.kpi} role="listitem" title={k.title}>
            <span className={s.kpiValue}>
              <SplitFlap value={k.value} />
            </span>
            <span className={s.kpiLabel}>{k.label}</span>
          </div>
        ))}
      </div>
      <RangeNumbers />
      <Section
        title="New lessons"
        count={b.new_lessons.length}
        action={
          <More
            n={lessons.more}
            onClick={() => {
              setAll({ ...all, lessons: true })
            }}
          />
        }
      >
        {noAi && b.new_lessons.length === 0 ? (
          needsAi
        ) : (
          <ul className={s.rows}>
            {lessons.shown.map((l) => (
              <li key={l.id} className={s.row}>
                <span className={s.flash} aria-hidden="true">
                  ⚡
                </span>
                <span className={s.rowText}>{l.rule}</span>
                <Strength id={l.id} />
                <span className={s.rowMeta}>{severityLine(l)}</span>
              </li>
            ))}
          </ul>
        )}
      </Section>
      {b.violated_lessons.length > 0 ? (
        <Section title="Rules broken yesterday" count={b.violated_lessons.length}>
          <ul className={s.rows}>
            {b.violated_lessons.slice(0, 5).map((v) => (
              <li key={`${v.id}${String(v.at)}`} className={s.row}>
                <span className={s.rowText}>{v.rule}</span>
                <span className={s.rowMeta}>{v.client}</span>
              </li>
            ))}
          </ul>
        </Section>
      ) : null}
      <Section
        title="Contradictions to decide"
        count={b.open_conflicts}
        action={
          <button
            type="button"
            className={page.ghost}
            onClick={() => {
              useNav.getState().setReviewTab('inbox')
            }}
          >
            Open Inbox
          </button>
        }
      >
        {null}
      </Section>
      <Section title="Unconnected thoughts" count={b.unconnected_thoughts.length}>
        {noAi && b.unconnected_thoughts.length > 0 ? (
          <p className={s.note}>Found without an AI: far apart in time or space, sharing rare words.</p>
        ) : null}
        {b.unconnected_thoughts.length === 0 ? (
          <p className={s.note}>
            {noAi
              ? 'None tonight. Without an AI, CORTEX pairs thoughts far apart in time or space that share rare words; it found no new pair.'
              : 'None tonight.'}
          </p>
        ) : (
          <ul className={s.rows}>
            {b.unconnected_thoughts.map((t) => (
              <li key={t.bridge_id} className={s.bridge}>
                <span className={s.rowText}>{t.idea}</span>
                <span className={s.acts}>
                  {t.a_type === 'record' ? (
                    <button
                      type="button"
                      className={page.ghost}
                      onClick={() => {
                        open(t.a)
                      }}
                    >
                      Look
                    </button>
                  ) : null}
                  {(['Useful', 'Not useful'] as const).map((w) => (
                    <button
                      key={w}
                      type="button"
                      className={page.ghost}
                      disabled={busy === t.bridge_id}
                      onClick={() => {
                        setBusy(t.bridge_id)
                        void useToday
                          .getState()
                          .bridge(t.bridge_id, w === 'Useful')
                          .finally(() => {
                            setBusy(null)
                          })
                      }}
                    >
                      {w}
                    </button>
                  ))}
                </span>
              </li>
            ))}
          </ul>
        )}
      </Section>
      {b.on_this_day.length > 0 ? (
        <Section title="A year ago today">
          {b.on_this_day.slice(0, 1).map((q) => (
            <figure key={q.record_id} className={s.quote}>
              <blockquote>{q.excerpt}</blockquote>
              <figcaption>
                You · {longDay(q.day)} ·{' '}
                <button
                  type="button"
                  className={page.linkButton}
                  onClick={() => {
                    open(q.record_id)
                  }}
                >
                  Open
                </button>
              </figcaption>
            </figure>
          ))}
        </Section>
      ) : null}
      <Section
        title="Forgotten ideas"
        count={b.forgotten_ideas.length}
        action={
          <More
            n={forgotten.more}
            onClick={() => {
              setAll({ ...all, forgotten: true })
            }}
          />
        }
      >
        <ul className={s.rows}>
          {forgotten.shown.map((f) => (
            <li key={f.direction_id} className={s.row}>
              <span className={s.rowText}>{f.statement}</span>
              <span className={s.rowMeta}>
                {longDay(f.first_raised)} · quiet {String(f.days_quiet)} days
              </span>
            </li>
          ))}
        </ul>
      </Section>
      {b.archived_lessons.length > 0 ? (
        <Section
          title={`Archived ${String(b.archived_lessons.length)} ${b.archived_lessons.length === 1 ? 'rule' : 'rules'} that never applied`}
        >
          <ul className={s.rows}>
            {b.archived_lessons.map((l) => (
              <li key={l.id} className={s.row}>
                <span className={s.rowText}>{l.rule}</span>
                {restored.includes(l.id) ? (
                  <span className={s.rowMeta}>brought back</span>
                ) : (
                  <button
                    type="button"
                    className={page.ghost}
                    title="Undo: the rule is active again, with its strength from before"
                    onClick={() => {
                      void sendJson(z.unknown(), `/api/lessons/${encodeURIComponent(l.id)}/restore`, {}).then(
                        () => {
                          setRestored([...restored, l.id])
                        },
                        () => undefined,
                      )
                    }}
                  >
                    Undo
                  </button>
                )}
              </li>
            ))}
          </ul>
        </Section>
      ) : null}
      <Section title="New since yesterday">
        <p className={s.mono}>{newSince(b)}</p>
        {importedLine(b) === null ? null : <p className={s.note}>{importedLine(b)}</p>}
      </Section>
      {b.sealed === null ? null : (
        <Section title="Sealed">
          <p className={s.mono}>
            <Seal state="verified" title="Sealed" /> {b.sealed.day === b.day ? 'Today' : "Yesterday's block"}{' '}
            · {b.sealed.status.toUpperCase()} ·{' '}
            <button
              type="button"
              className={page.linkButton}
              title="Copy the whole fingerprint"
              onClick={() => {
                void navigator.clipboard.writeText(b.sealed?.fingerprint ?? '')
              }}
            >
              fingerprint {shortPrint(b.sealed.fingerprint)}
            </button>
          </p>
        </Section>
      )}
    </div>
  )
}

export function TodayPage(): ReactElement {
  const brief = useToday((st) => st.brief)
  const loading = useToday((st) => st.loading)
  const writing = useToday((st) => st.writing)
  const error = useToday((st) => st.error)
  const motion = useViz((st) => st.motion)
  useEffect(() => {
    void useToday.getState().load()
  }, [])
  return (
    <section className={page.page} aria-label="Review, Today" data-page="today">
      <header className={page.head}>
        <div className={page.headText}>
          <div className="label">Review / Today</div>
          <h1 className={page.title}>{brief === null ? 'Today' : longDay(brief.day)}</h1>
        </div>
        <div className={page.actions}>
          <ReviewSwitch />
          <button
            type="button"
            className={page.button}
            disabled={brief === null || brief.seen_at !== undefined}
            onClick={() => {
              void useToday.getState().seen()
            }}
          >
            Mark all seen
          </button>
        </div>
      </header>
      {brief !== null ? (
        <Body b={brief} />
      ) : (
        <div className={s.body}>
          {error !== null ? <ErrorLine source="brief" reason="Brief failed" mode={motion} /> : null}
          {error !== null ? (
            <p className={s.note} role="alert">
              The brief could not be written. {error}{' '}
              <button
                type="button"
                className={page.ghost}
                onClick={() => {
                  void useToday.getState().write()
                }}
              >
                Retry
              </button>
            </p>
          ) : loading || writing ? (
            <>
              <p className={s.note}>Writing your morning brief…</p>
              <div className={s.loadingLine} role="progressbar" aria-label="Writing your morning brief" />
            </>
          ) : (
            <p className={s.note}>
              No brief yet. It is written at night.{' '}
              <button
                type="button"
                className={page.ghost}
                onClick={() => {
                  void useToday.getState().write()
                }}
              >
                Write it now
              </button>
            </p>
          )}
        </div>
      )}
    </section>
  )
}

/** Review → Day (17 A): the time line of one day, every trace on its own track. */
export function DayPage(): ReactElement {
  const day = useDay((st) => st.day)
  return (
    <section className={page.page} aria-label="Review, Day" data-page="day">
      <header className={page.head}>
        <div className={page.headText}>
          <div className="label">Review / Day</div>
          <h1 className={page.title}>{longDay(day)}</h1>
        </div>
        <div className={page.actions}>
          <ReviewSwitch />
        </div>
      </header>
      <DayBody />
    </section>
  )
}
