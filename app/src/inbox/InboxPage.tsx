// Review → Inbox (08 §5.5) as a page of zone C (§4.6): what waits for the person's word, one card
// each, with the answers the card offers. `J`/`K` move, `1`–`4` answer, `Z` puts a card away, `⌘Z`
// takes the last answer back; a toast offers Undo for 5 s.
import { Proposals } from '../learn/Proposals'
import { useCards } from '../learn/cardsStore'
import { useEffect, useId, useRef, useState, type ReactElement } from 'react'
import { useStartFlow } from '../boot/flow'
import { Dropdown } from '../ledger/Dropdown'
import page from '../ledger/ledger.module.css'
import { subscribe } from '../lib/api'
import { day } from '../lib/format'
import { useStore } from '../lib/store'
import {
  ArchivedBody,
  CheckFields,
  ConflictBody,
  DueBody,
  SuggestBody,
  GROUPS,
  PlaceBody,
  PlainBody,
  WordingBody,
  answeredLine,
  dueLine,
  groupCount,
  keyAnswer,
  openLine,
  placeAbout,
  step,
  suggestedWord,
  suggestionLine,
  visible,
  ymdLabel,
  wordingRows,
  type Brief,
  type Excerpt,
  type Item,
  type Named,
} from './model'
import { ReviewSwitch } from '../alive/TodayPage'
import { useInbox } from './store'
import { DayField } from '../directions/DayField'
import s from './inbox.module.css'

// keys the particle canvas behind a page listens for on the window (as on the Files page)
const CANVAS_KEYS = new Set(['ArrowLeft', 'ArrowRight', 'ArrowUp', 'ArrowDown', '0', 'f', 'F', 't', 'T'])

function Entry({ r }: { r: Excerpt | null }): ReactElement | null {
  if (r === null) return null
  return (
    <>
      <blockquote className={s.quote}>{r.excerpt ?? 'This entry is hidden.'}</blockquote>
      <p className={s.about}>
        {r.speaker === 'user' ? 'You' : 'An AI'} · {day(r.at)} ·{' '}
        <button
          type="button"
          className={page.linkButton}
          title={r.short}
          onClick={() => {
            void useStore.getState().select(r.id)
          }}
        >
          Open the entry
        </button>
      </p>
    </>
  )
}

function Rule({ name, l }: { name: string; l: Brief }): ReactElement {
  return (
    <div className={s.side}>
      <span className="label">
        {name} · {day(l.said_at)}
      </span>
      <p className={s.ruleText}>{l.rule}</p>
      {l.quote === null ? null : <blockquote className={s.quote}>{l.quote}</blockquote>}
    </div>
  )
}

function Body({ item }: { item: Item }): ReactElement | null {
  if (item.kind === 'space_unsure' || item.kind === 'project_unsure') {
    const b = PlaceBody.safeParse(item.body)
    if (!b.success) return null
    return (
      <>
        <p className={s.about}>{placeAbout(b.data)}</p>
        <Entry r={b.data.record} />
        <p className={s.about}>
          Suggested: <b>{suggestionLine(b.data)}</b>
        </p>
      </>
    )
  }
  if (item.kind === 'lesson_conflict') {
    const b = ConflictBody.safeParse(item.body)
    if (!b.success) return null
    return (
      <div className={s.pair}>
        <Rule name="New" l={b.data.new} />
        <Rule name="Old" l={b.data.old} />
      </div>
    )
  }
  if (item.kind === 'lesson_update') {
    const b = WordingBody.safeParse(item.body)
    if (!b.success) return null
    return (
      <div className={s.pair}>
        {wordingRows(b.data).map((r) => (
          <div key={r.name} style={{ display: 'contents' }}>
            <span className={s.fieldName}>{r.name}</span>
            <div className={s.side}>
              <span className="label">Yours</span>
              <p className={s.ruleText}>{r.current === '' ? '–' : r.current}</p>
            </div>
            <div className={s.side}>
              <span className="label">Suggested</span>
              <p className={s.ruleText}>{r.suggested}</p>
            </div>
          </div>
        ))}
      </div>
    )
  }
  if (item.kind === 'lesson_archived_corrected') {
    const b = ArchivedBody.safeParse(item.body)
    if (!b.success) return null
    return (
      <>
        <p className={s.ruleText}>{b.data.lesson.rule}</p>
        <Entry r={b.data.record} />
      </>
    )
  }
  const b = PlainBody.safeParse(item.body)
  if (!b.success) return null
  return (
    <>
      {b.data.statement === null ? null : <p className={s.ruleText}>{b.data.statement}</p>}
      <Entry r={b.data.record} />
    </>
  )
}

/** The kinds whose answer carries the person's own words (spec 24). */
const PREDICTION_KINDS = new Set(['prediction_due', 'prediction_suggest'])

/**
 * "Did it hold?" and "Add a check date?" (spec 24): the prediction, and what the person adds to the
 * answer — a sentence in their own words, or the fields of the commitment, filled in and editable.
 */
function PredictionBody({
  item,
  said,
  onSaid,
  fields,
  onFields,
}: {
  item: Item
  said: string
  onSaid: (v: string) => void
  fields: CheckFields | null
  onFields: (v: CheckFields) => void
}): ReactElement | null {
  const dayId = useId()
  const open = item.status === 'open' || item.status === 'snoozed'
  if (item.kind === 'prediction_due') {
    const b = DueBody.safeParse(item.body)
    if (!b.success) return null
    const d = b.data.direction
    const hint = suggestedWord(b.data.suggested)
    return (
      <>
        {d === null ? null : <p className={s.ruleText}>{d.statement}</p>}
        {d?.criterion == null ? null : (
          <p className={s.about}>
            Holds if: <b>{d.criterion}</b>
          </p>
        )}
        <p className={s.about}>{dueLine(b.data)}</p>
        <Entry r={b.data.record} />
        {hint === null ? null : (
          <p className={s.about}>
            A model read this entry as <b>{hint}</b>. Only your answer counts.
          </p>
        )}
        {open ? (
          <input
            className={`${s.input} ${s.said}`}
            aria-label="In your own words"
            placeholder="In your own words (optional)"
            maxLength={240}
            value={said}
            onChange={(e) => {
              onSaid(e.target.value)
            }}
            onKeyDown={(e) => {
              e.stopPropagation()
            }}
          />
        ) : null}
      </>
    )
  }
  const b = SuggestBody.safeParse(item.body)
  if (!b.success) return null
  const f = fields ?? b.data.suggestion
  const set = (patch: Partial<CheckFields>): void => {
    onFields({ ...f, ...patch })
  }
  const stop = (e: { stopPropagation: () => void }): void => {
    e.stopPropagation()
  }
  return (
    <>
      <Entry r={b.data.record} />
      <p className={s.about}>
        {b.data.time_words === null
          ? 'A hypothesis with a date.'
          : `“${b.data.time_words}” sounds like a date.`}{' '}
        Suggested: <b>check by {ymdLabel(b.data.suggestion.check_by)}</b>. Nothing is sealed until you add it.
      </p>
      {open ? (
        <div className={s.inputs}>
          <label>
            Prediction
            <input
              className={s.input}
              aria-label="Prediction"
              maxLength={240}
              value={f.prediction}
              onKeyDown={stop}
              onChange={(e) => {
                set({ prediction: e.target.value })
              }}
            />
          </label>
          <label>
            Holds if
            <input
              className={s.input}
              aria-label="Holds if"
              maxLength={240}
              value={f.holds_if}
              aria-invalid={f.holds_if.trim() === ''}
              onKeyDown={stop}
              onChange={(e) => {
                set({ holds_if: e.target.value })
              }}
            />
          </label>
          <label htmlFor={dayId}>
            Check by
            <DayField
              id={dayId}
              className={s.input}
              value={f.check_by}
              invalid={f.check_by === ''}
              stop
              onChange={(v) => {
                set({ check_by: v })
              }}
            />
          </label>
          <label>
            Probability
            <input
              className={s.input}
              aria-label="Probability"
              placeholder="–%"
              inputMode="numeric"
              value={f.probability === null ? '' : String(f.probability)}
              onKeyDown={stop}
              onChange={(e) => {
                const v = e.target.value.replace(/[^0-9]/g, '').slice(0, 2)
                set({ probability: v === '' ? null : Number(v) })
              }}
            />
          </label>
        </div>
      ) : null}
    </>
  )
}

function Card({
  item,
  at,
  places,
}: {
  item: Item
  /** The keyboard is on this card: `1`–`4` and `Z` answer it. */
  at: boolean
  places: Record<'space' | 'project', Named[]>
}): ReactElement {
  const busy = useInbox((st) => st.busy[item.id] === true)
  const failed = useInbox((st) => st.cardError[item.id] ?? '')
  const open = item.status === 'open' || item.status === 'snoozed'
  const [said, setSaid] = useState('')
  const [fields, setFields] = useState<CheckFields | null>(null)
  const prediction = PREDICTION_KINDS.has(item.kind)
  // what the person adds to the answer of a prediction card: their sentence, or the edited fields
  const value = (): string | undefined => {
    if (item.kind === 'prediction_due') return said.trim() === '' ? undefined : said.trim()
    if (item.kind === 'prediction_suggest' && fields !== null) return JSON.stringify(fields)
    return undefined
  }
  return (
    <li className={s.card} data-card={item.id} data-at={at} aria-current={at ? 'true' : undefined}>
      <div className={s.cardHead}>
        <span className="label">{item.head}</span>
        <span className={s.when}>{day(item.created_at)}</span>
      </div>
      <h2 className={s.title}>{item.title}</h2>
      {prediction ? (
        <PredictionBody item={item} said={said} onSaid={setSaid} fields={fields} onFields={setFields} />
      ) : (
        <Body item={item} />
      )}
      {failed !== '' ? (
        <p className={`${s.about} ${s.danger}`} role="alert">
          {failed}
        </p>
      ) : null}
      <div className={s.acts}>
        {open ? (
          <>
            {item.actions.map((a, i) => {
              if (a.needs !== null)
                return (
                  <Dropdown
                    key={a.id}
                    text={a.label}
                    label={a.label}
                    value={null}
                    disabled={busy || places[a.needs].length === 0}
                    options={places[a.needs].map((p) => ({ value: p.id, label: p.name }))}
                    onChange={(v) => {
                      void useInbox.getState().answer(item.id, a.id, v)
                    }}
                  />
                )
              return (
                <button
                  key={a.id}
                  type="button"
                  className={i === 0 ? page.button : page.ghost}
                  disabled={busy}
                  onClick={() => {
                    void useInbox.getState().answer(item.id, a.id, value())
                  }}
                >
                  {a.label}
                  {at ? <span className={s.key}>{String(i + 1)}</span> : null}
                </button>
              )
            })}
            {item.actions.length === 0 ? (
              <span className={s.later} title="The answers of this card arrive with its own view">
                ANSWERS LATER
              </span>
            ) : null}
            <button
              type="button"
              className={`${page.ghost} ${s.push}`}
              disabled={busy}
              title="Put this card away without an answer (Z)"
              onClick={() => {
                void useInbox.getState().dismiss(item.id)
              }}
            >
              Dismiss
            </button>
          </>
        ) : (
          <>
            <span className={s.answered}>{answeredLine(item)}</span>
            <button
              type="button"
              className={`${page.ghost} ${s.push}`}
              disabled={busy}
              onClick={() => {
                void useInbox.getState().undo(item.id)
              }}
            >
              Undo
            </button>
          </>
        )}
      </div>
    </li>
  )
}

function Toast(): ReactElement | null {
  const decided = useInbox((st) => st.decided)
  useEffect(() => {
    if (decided === null) return undefined
    const t = window.setTimeout(() => {
      useInbox.getState().clearDecided()
    }, 5000)
    return () => {
      window.clearTimeout(t)
    }
  }, [decided])
  if (decided === null) return null
  return (
    <div className={s.toast} role="status">
      <span>{decided.text === '' ? 'Dismissed' : decided.text}</span>
      <button
        type="button"
        onClick={() => {
          void useInbox.getState().undo(decided.id)
        }}
      >
        Undo
      </button>
    </div>
  )
}

export function InboxPage(): ReactElement {
  // cards proposed from the record wait here too: they count as "to decide" (critic 8A L7)
  const cardProposals = useCards((st) => st.proposals.length)
  const data = useInbox((st) => st.data)
  const loading = useInbox((st) => st.loading)
  const error = useInbox((st) => st.error)
  const tab = useInbox((st) => st.tab)
  const group = useInbox((st) => st.group)
  const at = useInbox((st) => st.at)
  const recordOpen = useStore((st) => st.selectedId !== null)
  const app = useStartFlow((st) => st.stage === 'app')
  const list = useRef<HTMLUListElement>(null)

  useEffect(() => {
    if (!app) return undefined
    // `#page=inbox&tab=done&group=lessons` (tests, screenshots)
    const h = new URLSearchParams(window.location.hash.slice(1))
    const want = GROUPS.find(([g]) => g === h.get('group'))?.[0]
    if (want !== undefined) useInbox.getState().setGroup(want)
    if (h.get('tab') === 'done') useInbox.getState().setTab('done')
    else void useInbox.getState().load()
    if (h.has('static')) return undefined
    let timer = 0
    const stop = subscribe((kind) => {
      if (kind !== 'job.done') return
      window.clearTimeout(timer)
      timer = window.setTimeout(() => void useInbox.getState().load(), 300)
    })
    return () => {
      window.clearTimeout(timer)
      stop()
    }
  }, [app])

  const items = visible(data?.items ?? [], group)

  useEffect(() => {
    const onKey = (e: KeyboardEvent): void => {
      const st = useInbox.getState()
      const typing = e.target instanceof HTMLInputElement || e.target instanceof HTMLTextAreaElement
      if (e.metaKey && (e.key === 'z' || e.key === 'Z') && st.decided !== null) {
        e.preventDefault()
        void st.undo(st.decided.id)
        return
      }
      if (e.metaKey || e.ctrlKey || e.altKey || typing) return
      if (CANVAS_KEYS.has(e.key)) e.stopPropagation()
      const shown = visible(st.data?.items ?? [], st.group)
      if (e.key === 'j' || e.key === 'J' || e.key === 'k' || e.key === 'K') {
        const to = step(
          shown.map((i) => i.id),
          st.at ?? shown[0]?.id ?? null,
          e.key === 'j' || e.key === 'J' ? 1 : -1,
        )
        if (to !== null) {
          st.setAt(to)
          list.current
            ?.querySelector<HTMLElement>(`[data-card="${to}"]`)
            ?.scrollIntoView({ block: 'nearest' })
        }
        return
      }
      // the keyboard starts on the first card
      const item = shown.find((i) => i.id === st.at) ?? shown[0]
      if (item === undefined || st.tab !== 'open') return
      const a = keyAnswer(item, e.key)
      if (a === 'dismiss') void st.dismiss(item.id)
      else if (a !== null) void st.answer(item.id, a.action)
    }
    document.addEventListener('keydown', onKey)
    return () => {
      document.removeEventListener('keydown', onKey)
    }
  }, [])

  const places = { space: data?.spaces ?? [], project: data?.projects ?? [] }
  return (
    <section
      className={`${page.page} ${recordOpen ? s.withDetail : ''}`}
      aria-label="Review, Inbox"
      data-page="review"
    >
      <header className={page.head}>
        <div className={page.headText}>
          <div className="label">Review / Inbox</div>
          <h1 className={page.title}>Inbox</h1>
        </div>
        <span className={page.lastVerify}>
          {data === null ? '' : openLine(data.counts.open + cardProposals)}
        </span>
        <ReviewSwitch />
      </header>
      <div className={s.bar}>
        <div className={page.seg} role="tablist" aria-label="Kind">
          {GROUPS.map(([value, text]) => (
            <button
              key={value}
              type="button"
              role="tab"
              aria-selected={group === value}
              onClick={() => {
                useInbox.getState().setGroup(value)
              }}
            >
              {text}
              {data === null || tab !== 'open' ? null : (
                <span className={s.segCount}>
                  {String(groupCount(data.counts, value) + (value === 'all' ? cardProposals : 0))}
                </span>
              )}
            </button>
          ))}
        </div>
        <div className={page.seg} role="tablist" aria-label="Open or done">
          {(['open', 'done'] as const).map((t) => (
            <button
              key={t}
              type="button"
              role="tab"
              aria-selected={tab === t}
              onClick={() => {
                useInbox.getState().setTab(t)
              }}
            >
              {t === 'open' ? 'To decide' : 'Done'}
              {data === null ? null : (
                <span className={s.segCount}>
                  {String(data.counts[t] + (t === 'open' ? cardProposals : 0))}
                </span>
              )}
            </button>
          ))}
        </div>
        <span className={s.keys}>J K move · 1–4 answer · Z dismiss · ⌘Z undo</span>
      </div>
      <div className={s.body}>
        {/* cards proposed from the record wait here (spec/15 A4): A accept · X discard · E edit */}
        <Proposals keys={false} />
        {data === null ? (
          error !== null ? (
            <p className={s.note} role="alert">
              Could not load. {error}
              <button
                type="button"
                className={page.ghost}
                onClick={() => {
                  void useInbox.getState().load()
                }}
              >
                Retry
              </button>
            </p>
          ) : loading ? (
            <div className={s.loadingLine} role="progressbar" aria-label="Loading the Inbox" />
          ) : null
        ) : items.length === 0 ? (
          <p className={s.note}>
            {tab === 'done'
              ? 'Nothing decided yet.'
              : data.counts.open === 0
                ? cardProposals > 0
                  ? 'Nothing else needs you. cortex decided nothing on its own.'
                  : 'Nothing needs you. cortex decided nothing on its own.'
                : 'Nothing of this kind needs you.'}
          </p>
        ) : (
          <ul className={s.cards} ref={list} aria-label={tab === 'open' ? 'To decide' : 'Done'}>
            {items.map((i, n) => (
              <Card
                key={i.id}
                item={i}
                at={tab === 'open' && (at === null ? n === 0 : at === i.id)}
                places={places}
              />
            ))}
          </ul>
        )}
        <Toast />
      </div>
    </section>
  )
}
