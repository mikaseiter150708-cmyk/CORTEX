// The open lesson (08 §4.7 "Lesson"): the rule, what the person can do with it (confirm, edit,
// archive, restore), its properties and fields, the evidence in the person's own words with a link
// to each entry, and the history.
import { useState, type ReactElement } from 'react'
import { Icon } from '../design/icons'
import { Dropdown, type Option } from '../ledger/Dropdown'
import page from '../ledger/ledger.module.css'
import { day, time } from '../lib/format'
import { useNav } from '../lib/nav'
import { useStore } from '../lib/store'
import {
  changes,
  confidenceWord,
  draftError,
  eventWord,
  roleWord,
  scopeValue,
  scopeWord,
  severityWord,
  type Evidence,
  type LessonDetail,
  type Named,
  type Severity,
} from './model'
import { useLessons } from './store'
import s from './lessons.module.css'

const LEVELS: readonly Severity[] = ['low', 'med', 'high', 'critical']

function Said({ e }: { e: Evidence }): ReactElement {
  return (
    <li className={s.said}>
      <div className={s.saidHead}>
        <b>{roleWord(e)}</b>
        <span>
          {day(e.at)} · {e.source}
          {e.verified ? ' · sealed live' : ''}
        </span>
      </div>
      {e.quote === null ? (
        <p className={s.quote}>This entry is hidden.</p>
      ) : (
        <blockquote className={s.quote} data-mine={e.mine}>
          {e.quote}
        </blockquote>
      )}
      <button
        type="button"
        className={s.link}
        title={e.conversation === null ? 'Open the entry' : `Open the entry in “${e.conversation}”`}
        onClick={() => {
          void useStore.getState().select(e.record_id)
        }}
      >
        Open entry {e.short}
      </button>
    </li>
  )
}

function Field({ name, text }: { name: string; text: string }): ReactElement {
  return (
    <div className={s.field}>
      <span className="label">{name}</span>
      <p className={text === '' ? s.none : undefined}>{text === '' ? '–' : text}</p>
    </div>
  )
}

function EditForm({
  d,
  scopes,
  onDone,
}: {
  d: LessonDetail
  scopes: Option[]
  onDone: () => void
}): ReactElement {
  const busy = useLessons((st) => st.busy)
  const failed = useLessons((st) => st.actionError)
  const [draft, setDraft] = useState({
    rule: d.rule,
    title: d.title,
    never_when: d.never_when,
    severity: d.severity,
    scope: scopeValue(d),
  })
  const error = draftError(draft)
  const body = changes(d, draft)
  return (
    <form
      className={s.form}
      aria-label="Edit lesson"
      onSubmit={(e) => {
        e.preventDefault()
        if (error !== null || body === null) return
        void useLessons
          .getState()
          .save(body)
          .then((ok) => {
            if (ok) onDone()
          })
      }}
    >
      <div className={s.field}>
        <label className="label" htmlFor="lesson-rule">
          Rule
        </label>
        <textarea
          id="lesson-rule"
          className={s.area}
          value={draft.rule}
          maxLength={160}
          onChange={(e) => {
            setDraft({ ...draft, rule: e.target.value })
          }}
        />
      </div>
      <div className={s.field}>
        <label className="label" htmlFor="lesson-title">
          Title
        </label>
        <input
          id="lesson-title"
          className={s.input}
          value={draft.title}
          maxLength={80}
          onChange={(e) => {
            setDraft({ ...draft, title: e.target.value })
          }}
        />
      </div>
      <div className={s.field}>
        <label className="label" htmlFor="lesson-never">
          Never when
        </label>
        <textarea
          id="lesson-never"
          className={s.area}
          value={draft.never_when}
          maxLength={240}
          onChange={(e) => {
            setDraft({ ...draft, never_when: e.target.value })
          }}
        />
      </div>
      <div className={s.field}>
        <span className="label">Severity</span>
        <div className={`${page.seg} ${s.fit}`} role="tablist" aria-label="Severity">
          {LEVELS.map((v) => (
            <button
              key={v}
              type="button"
              role="tab"
              aria-selected={draft.severity === v}
              onClick={() => {
                setDraft({ ...draft, severity: v })
              }}
            >
              {severityWord(v)}
            </button>
          ))}
        </div>
      </div>
      <div className={s.field}>
        <span className="label">Applies</span>
        <Dropdown
          text={scopes.find((o) => o.value === draft.scope)?.label ?? 'Everywhere'}
          label="Where the rule applies"
          value={draft.scope}
          options={scopes}
          onChange={(v) => {
            setDraft({ ...draft, scope: v })
          }}
        />
      </div>
      <p className={`${s.formNote} ${error !== null || failed !== null ? s.danger : ''}`} role="status">
        {error ?? failed ?? 'What you set here stays: no later run changes these fields.'}
      </p>
      <div className={s.acts}>
        <button type="submit" className={page.button} disabled={busy || error !== null || body === null}>
          Save
        </button>
        <button type="button" className={page.ghost} onClick={onDone}>
          Cancel
        </button>
      </div>
    </form>
  )
}

export function LessonDetailPane({ spaces, projects }: { spaces: Named[]; projects: Named[] }): ReactElement {
  const d = useLessons((st) => st.detail)
  const error = useLessons((st) => st.detailError)
  const busy = useLessons((st) => st.busy)
  const failed = useLessons((st) => st.actionError)
  const [editing, setEditing] = useState(false)

  const close = (
    <button
      type="button"
      className={s.close}
      aria-label="Close lesson"
      title="Close (Esc)"
      onClick={() => {
        void useLessons.getState().select(null)
      }}
    >
      <Icon name="close" />
    </button>
  )
  if (d === null) {
    return (
      <aside className={s.detail} aria-label="Lesson">
        <div className={s.detailHead}>
          <span className="label">Lesson</span>
          {close}
        </div>
        {error !== null ? (
          <p className={s.formNote} role="alert">
            Could not load. {error}
          </p>
        ) : (
          <div className={s.loadingLine} role="progressbar" aria-label="Loading lesson" />
        )}
      </aside>
    )
  }
  const scopes: Option[] = [
    { value: 'global', label: 'Everywhere' },
    ...projects.map((p) => ({ value: p.id, label: p.name, note: 'project' })),
    ...spaces.map((p) => ({ value: p.id, label: p.name, note: 'space' })),
  ]
  const certain = d.marks.confirmed || d.marks.created
  const mine = d.evidence.filter((e) => e.mine)
  const others = d.evidence.filter((e) => !e.mine)
  return (
    <aside className={s.detail} aria-label="Lesson">
      <div className={s.detailHead}>
        <span className={s.badge} data-severity={d.severity}>
          {severityWord(d.severity)}
        </span>
        {d.status === 'archived' ? <span className={s.tag}>ARCHIVED</span> : null}
        {certain ? <span className={`${s.tag} ${s.ok}`}>CONFIRMED</span> : null}
        {close}
      </div>
      <h2 className={s.detailRule}>{d.rule}</h2>
      <div className={s.detailMeta}>
        {d.kind === 'keep_doing' ? 'Keep doing' : 'Lesson'} · {severityWord(d.severity).toLowerCase()} ·{' '}
        {d.kind === 'keep_doing' ? 'praised' : 'corrected'} {String(d.times_corrected)}×
        {d.title !== d.rule ? ` · ${d.title}` : ''}
      </div>
      {editing ? (
        <EditForm
          d={d}
          scopes={scopes}
          onDone={() => {
            setEditing(false)
          }}
        />
      ) : (
        <>
          <div className={s.acts}>
            {certain ? null : (
              <button
                type="button"
                className={page.button}
                disabled={busy}
                title="You stand behind this rule: its confidence becomes 100%"
                onClick={() => {
                  void useLessons.getState().act('confirm')
                }}
              >
                Confirm
              </button>
            )}
            <button
              type="button"
              className={certain ? page.button : page.ghost}
              disabled={busy}
              onClick={() => {
                setEditing(true)
              }}
            >
              Edit
            </button>
            {d.status === 'active' ? (
              <button
                type="button"
                className={page.ghost}
                disabled={busy}
                title="Put the rule away. It is kept, and no AI gets it."
                onClick={() => {
                  void useLessons.getState().act('archive')
                }}
              >
                Archive
              </button>
            ) : (
              <button
                type="button"
                className={page.ghost}
                disabled={busy || d.merged_into !== null}
                title={d.merged_into !== null ? 'This rule was merged into another one' : undefined}
                onClick={() => {
                  void useLessons.getState().act('restore')
                }}
              >
                Restore
              </button>
            )}
            {d.inbox.length > 0 ? (
              <button
                type="button"
                className={page.ghost}
                onClick={() => {
                  useNav.getState().setPage('review')
                }}
              >
                {d.inbox.length === 1
                  ? '1 question in Inbox'
                  : `${String(d.inbox.length)} questions in Inbox`}
              </button>
            ) : null}
          </div>
          {failed !== null ? (
            <p className={`${s.formNote} ${s.danger}`} role="alert">
              {failed}
            </p>
          ) : null}
          <dl className={s.props}>
            <dt>Applies</dt>
            <dd>{scopeWord(d)}</dd>
            <dt>Confidence</dt>
            <dd>{certain ? '100% · confirmed by you' : confidenceWord(d)}</dd>
            <dt>Corrected</dt>
            <dd>
              {String(d.times_corrected)}×
              {d.last_corrected_at === null ? '' : ` · last ${day(d.last_corrected_at)}`}
            </dd>
            <dt>Triggered</dt>
            <dd>{String(d.times_triggered)}×</dd>
            <dt>Violated</dt>
            <dd>{String(d.times_violated)}×</dd>
            <dt>Last used</dt>
            <dd>{d.last_triggered_at === null ? 'never' : day(d.last_triggered_at)}</dd>
          </dl>
          <h3 className={`label ${s.sectionName}`}>What you said</h3>
          {mine.length === 0 ? (
            <p className={s.formNote}>No words of yours are stored with this lesson.</p>
          ) : (
            <ul className={s.saidList}>
              {mine.map((e) => (
                <Said key={`${e.record_id}:${e.role}`} e={e} />
              ))}
            </ul>
          )}
          {others.length > 0 ? (
            <ul className={s.saidList}>
              {others.map((e) => (
                <Said key={`${e.record_id}:${e.role}`} e={e} />
              ))}
            </ul>
          ) : null}
          <h3 className={`label ${s.sectionName}`}>The lesson</h3>
          <Field name="Mistake" text={d.mistake} />
          <Field name="Correction" text={d.correction} />
          <Field name="Applies when" text={d.applies_when} />
          <Field name="Never when" text={d.never_when} />
          <h3 className={`label ${s.sectionName}`}>History</h3>
          <ul className={s.history}>
            {d.history.map((e, i) => (
              <li key={`${String(e.at)}:${e.event}:${String(i)}`}>
                <time dateTime={new Date(e.at).toISOString()}>
                  {day(e.at)} {time(e.at)}
                </time>
                <span>{eventWord(e)}</span>
              </li>
            ))}
          </ul>
        </>
      )}
    </aside>
  )
}
