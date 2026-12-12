// Lab → Directions (08 §5.11) as a page of zone C (§4.6): head with "Add a direction", the tab bar
// of the Lab (`agents/LabPage`: Directions, Council, Code), the status segment with its filters, and two columns —
// directions with their lifeline, dead ends with their reason. A card opens to its original words.
import { DayField } from './DayField'
import { useEffect, useId, useState, type ReactElement } from 'react'
import { LabTabs } from '../agents/LabTabs'
import { Seal } from '../design/icons'
import { LAB_FORMS, LAB_LABELS } from '../canvas/lab/names'
import { useNav } from '../lib/nav'
import { Dropdown, type Option } from '../ledger/Dropdown'
import page from '../ledger/ledger.module.css'
import { day } from '../lib/format'
import { Modal } from '../spaces/Modal'
import {
  arcShare,
  attemptsLabel,
  checkLine,
  dateLabel,
  overdueDays,
  percentLabel,
  daysLeft,
  deadEndMeta,
  emptyDeadEnds,
  emptyDirections,
  firstLabel,
  KINDS,
  lifelinePoints,
  MAX_TEXT,
  parseEvidence,
  parsePercent,
  predictionsLine,
  RESULTS,
  speakerLabel,
  STATUS_TABS,
  todayYmd,
  type DeadEnd,
  type Detail,
  type Direction,
  type Prediction,
} from './model'
import { useDirections } from './store'
import s from './directions.module.css'

// keys the particle canvas behind a page listens for on the window (as on the Files page)
const CANVAS_KEYS = new Set(['ArrowLeft', 'ArrowRight', 'ArrowUp', 'ArrowDown', '0', 'f', 'F', 't', 'T'])

/** The lifeline of 08 §5.11, 200 × 8: hollow circle = idea, dots = attempts, diamond = outcome. */
function Lifeline({ d }: { d: Direction }): ReactElement {
  const points = lifelinePoints(d)
  const step = points.length > 1 ? Math.min(64, 192 / (points.length - 1)) : 0
  const end = 4 + step * (points.length - 1)
  return (
    <svg
      className={s.lifeline}
      data-status={d.status}
      width={200}
      height={8}
      viewBox="0 0 200 8"
      role="img"
      aria-label={`Lifeline: ${points.map((p) => p.title).join('; ')}`}
    >
      {/* the whole 200 px is drawn: a dotted track for the time still ahead, so a young idea with one
          point still shows its line (critic p5 item 12) */}
      <path
        d={`M${String(points.length > 1 ? end : 7)} 4H196`}
        stroke="currentColor"
        strokeWidth={1}
        strokeDasharray="2 3"
        opacity={0.55}
        data-track=""
      />
      {points.length > 1 ? <path d={`M7 4H${String(end)}`} stroke="currentColor" strokeWidth={1} /> : null}
      {points.map((p, i) => {
        const x = 4 + step * i
        return p.type === 'idea' ? (
          <circle key={i} cx={x} cy={4} r={3} fill="var(--bg)" stroke="currentColor" strokeWidth={1}>
            <title>{p.title}</title>
          </circle>
        ) : p.type === 'attempt' ? (
          <circle key={i} cx={x} cy={4} r={2.5} fill="currentColor">
            <title>{p.title}</title>
          </circle>
        ) : (
          <path key={i} d={`M${String(x - 4)} 4l4-4l4 4l-4 4z`} fill="currentColor">
            <title>{p.title}</title>
          </path>
        )
      })}
    </svg>
  )
}

/**
 * The check date as a thin 1-px arc (spec 24 §6) that closes as the time from the commitment to the
 * check date runs out. Only data-bound: its length is that share, nothing moves on its own.
 */
function CheckArc({ p, today }: { p: Prediction; today: string }): ReactElement {
  const share = arcShare(p, today)
  const r = 4
  const a = share * 2 * Math.PI
  const x = 5 + r * Math.sin(a)
  const y = 5 - r * Math.cos(a)
  const due = p.result === 'open' && share >= 1
  const label = `Check by ${dateLabel(p.check_by)}, ${daysLeft(p.check_by, today)}`
  return (
    <svg
      className={s.arc}
      data-due={due}
      width={10}
      height={10}
      viewBox="0 0 10 10"
      role="img"
      aria-label={label}
    >
      <title>{label}</title>
      <circle cx={5} cy={5} r={r} fill="none" stroke="currentColor" strokeWidth={1} opacity={0.25} />
      {share >= 1 ? (
        <circle cx={5} cy={5} r={r} fill="none" stroke="currentColor" strokeWidth={1} />
      ) : share > 0 ? (
        <path
          d={`M5 1A${String(r)} ${String(r)} 0 ${share > 0.5 ? '1' : '0'} 1 ${x.toFixed(2)} ${y.toFixed(2)}`}
          fill="none"
          stroke="currentColor"
          strokeWidth={1}
        />
      ) : null}
    </svg>
  )
}

/** The original words behind an open card, and what became of the idea. */
function Sources({ detail, error }: { detail: Detail | null; error: string | null }): ReactElement {
  if (error !== null)
    return (
      <p className={s.sourcesNote} role="alert">
        Could not load the sources. {error}
      </p>
    )
  if (detail === null) return <p className={`${s.sourcesNote} ${page.loadingText}`}>Loading…</p>
  const outcomes = detail.outcomes ?? []
  return (
    <div className={s.sources}>
      <div className="label">Sources</div>
      {detail.evidence.length === 0 ? (
        <p className={s.sourcesNote}>No source is kept for this entry.</p>
      ) : null}
      {detail.evidence.map((e, i) => (
        <figure key={`${e.record_id}-${String(i)}`} className={s.quote}>
          <blockquote dir="auto">
            {e.withheld ? (
              <span className={s.withheld}>These words are hidden in your record.</span>
            ) : (
              <>
                {e.quote}
                {e.whole && (e.quote?.length ?? 0) >= 280 ? '…' : ''}
              </>
            )}
          </blockquote>
          <figcaption>
            <Seal
              state={e.verified ? 'verified' : 'unverified'}
              title={e.verified ? 'Sealed live, the time is proven' : 'Imported, the date is only claimed'}
            />
            {speakerLabel(e)} · {day(e.created_at)}
            {e.conversation === null ? '' : ` · ${e.conversation}`}
            <span className={s.ref}>{e.seq === null ? e.short : `#${String(e.seq)}`}</span>
          </figcaption>
        </figure>
      ))}
      {outcomes.length > 0 ? <div className="label">Outcomes</div> : null}
      {outcomes.map((o) => (
        <p key={o.id} className={s.outcome}>
          <span className={s.word} data-status={o.status}>
            {o.status}
          </span>
          {day(o.at)} · {o.detected_by === 'user' ? 'you' : 'found by cortex'}
          <span className={s.ref}>#{String(o.seq)}</span>
          {o.note === null ? null : <span className={s.outcomeNote}>{o.note}</span>}
        </p>
      ))}
    </div>
  )
}

function DirectionCard({
  d,
  onOutcome,
  onEdit,
  onRemove,
}: {
  d: Direction
  onOutcome: () => void
  onEdit: () => void
  onRemove: () => void
}): ReactElement {
  const [failed, setFailed] = useState<string | null>(null)
  const open = useDirections((st) => st.openId === d.id)
  const detail = useDirections((st) => (st.openId === d.id ? st.detail : null))
  const detailError = useDirections((st) => (st.openId === d.id ? st.detailError : null))
  const today = useDirections((st) => st.data?.today ?? todayYmd())
  const p = d.prediction
  // an open prediction past its check date is marked on the card (critic p5 item 12)
  const overdue = p !== null && p.result === 'open' ? overdueDays(p.check_by, today) : 0
  return (
    <li
      className={`${s.card} ${open ? s.cardOpen : ''}`}
      data-direction={d.id}
      data-overdue={overdue > 0 ? '' : undefined}
    >
      <button
        type="button"
        className={s.cardHead}
        aria-expanded={open}
        onClick={() => {
          void useDirections.getState().open(d.id)
        }}
      >
        <span className={s.statement} dir="auto">
          {d.statement}
        </span>
        <span className={s.meta}>
          <span className={s.kind}>{d.kind}</span> · {firstLabel(d)}
          <Seal
            state={d.verified ? 'verified' : 'unverified'}
            title={d.verified ? 'Sealed live, the time is proven' : 'Imported, the date is only claimed'}
          />
          {d.unconfirmed ? (
            <em
              className={s.badge}
              title="Found by word lists only. No model and no person has looked at it."
            >
              Unconfirmed
            </em>
          ) : null}
          {d.project === null ? null : <span className={s.project}>{d.project.name}</span>}
        </span>
        {p === null ? null : (
          <span
            className={s.check}
            data-due={p.result === 'open' && p.check_by <= today}
            data-overdue={overdue > 0 ? '' : undefined}
            dir="auto"
          >
            {checkLine(p)}
            {p.probability === null ? '' : ` · ${percentLabel(p.probability)}`}
            {overdue > 0 ? (
              <em className={s.overdue}>
                {' · '}
                {daysLeft(p.check_by, today)}
              </em>
            ) : null}
            {p.amended ? ' · amended later, the first version counts' : ''}
          </span>
        )}
        <span className={s.line}>
          <Lifeline d={d} />
          {p === null ? null : <CheckArc p={p} today={today} />}
          <span className={s.attempts}>
            {attemptsLabel(d)} ·{' '}
            <span className={s.word} data-status={d.status}>
              {d.status}
            </span>
          </span>
        </span>
      </button>
      <div className={s.cardActions}>
        <button type="button" className={page.button} onClick={onOutcome}>
          Record outcome
        </button>
        {d.status === 'open' ? null : (
          <button
            type="button"
            className={page.button}
            title="Open again. The outcome stays as a dated entry."
            onClick={() => {
              setFailed(null)
              void useDirections
                .getState()
                .reopen(d.id)
                .then((err) => {
                  setFailed(err)
                })
            }}
          >
            Reopen
          </button>
        )}
        <button
          type="button"
          className={page.button}
          disabled
          title="The proof dialog arrives in a later phase. The entry is already sealed."
        >
          Prove this idea <span className={page.later}>later</span>
        </button>
        <button type="button" className={page.ghost} onClick={onEdit}>
          Edit
        </button>
        <button type="button" className={`${page.ghost} ${s.remove}`} onClick={onRemove}>
          Not an idea
        </button>
      </div>
      {failed !== null ? (
        <p className={`${s.dialogNote} ${s.failed}`} role="alert">
          It was not reopened. {failed}
        </p>
      ) : null}
      {open ? <Sources detail={detail} error={detailError} /> : null}
    </li>
  )
}

function DeadEndCard({
  d,
  onEdit,
  onRemove,
}: {
  d: DeadEnd
  onEdit: () => void
  onRemove: () => void
}): ReactElement {
  const open = useDirections((st) => st.openId === d.id)
  const detail = useDirections((st) => (st.openId === d.id ? st.detail : null))
  const detailError = useDirections((st) => (st.openId === d.id ? st.detailError : null))
  return (
    <li className={`${s.card} ${s.dead} ${open ? s.cardOpen : ''}`} data-dead-end={d.id}>
      <button
        type="button"
        className={s.cardHead}
        aria-expanded={open}
        onClick={() => {
          void useDirections.getState().open(d.id)
        }}
      >
        <span className={s.statement} dir="auto">
          {d.statement}
        </span>
        <span className={s.reason} dir="auto">
          Reason: {d.reason}
        </span>
        <span className={s.meta}>
          {deadEndMeta(d)}
          {d.unconfirmed ? (
            <em
              className={s.badge}
              title="Found by word lists only. No model and no person has looked at it."
            >
              Unconfirmed
            </em>
          ) : null}
        </span>
      </button>
      {open ? (
        <>
          {d.direction === null ? null : <p className={s.ended}>Ended: {d.direction.statement}</p>}
          <Sources detail={detail} error={detailError} />
          <div className={s.cardActions}>
            <button type="button" className={page.ghost} onClick={onEdit}>
              Edit
            </button>
            <button type="button" className={`${page.ghost} ${s.remove}`} onClick={onRemove}>
              Not a dead end
            </button>
          </div>
        </>
      ) : null}
    </li>
  )
}

function OutcomeDialog({ d, onClose }: { d: Direction; onClose: () => void }): ReactElement {
  const [result, setResult] = useState<string>('held')
  const [text, setText] = useState('')
  const [evidence, setEvidence] = useState('')
  const [busy, setBusy] = useState(false)
  const [failed, setFailed] = useState<string | null>(null)
  const parsed = parseEvidence(evidence)
  const send = (): void => {
    if (busy || parsed.bad !== null) return
    setBusy(true)
    setFailed(null)
    void useDirections
      .getState()
      .record(d.id, result, text, parsed.ids)
      .then((err) => {
        setBusy(false)
        if (err === null) onClose()
        else setFailed(err)
      })
  }
  return (
    <Modal
      title="Record outcome"
      onClose={onClose}
      actions={
        <>
          <button type="button" className={page.button} onClick={onClose}>
            Cancel
          </button>
          <button
            type="button"
            className={`${page.button} ${s.primary}`}
            data-default
            disabled={parsed.bad !== null}
            aria-busy={busy}
            onClick={send}
          >
            {busy ? 'Working…' : 'Record outcome'}
          </button>
        </>
      }
    >
      <p className={page.modalText} dir="auto">
        {d.statement}
      </p>
      <div className={`${page.seg} ${s.field} ${s.choice}`} role="radiogroup" aria-label="Result">
        {RESULTS.map((r) => (
          <button
            key={r.value}
            type="button"
            role="radio"
            aria-checked={result === r.value}
            onClick={() => {
              setResult(r.value)
            }}
          >
            {r.label}
          </button>
        ))}
      </div>
      <textarea
        className={`${s.textarea} ${s.field}`}
        aria-label="What happened"
        placeholder="What happened (optional)"
        maxLength={MAX_TEXT}
        rows={3}
        value={text}
        data-autofocus
        onChange={(e) => {
          setText(e.target.value)
        }}
      />
      <input
        className={`${s.input} ${s.field}`}
        aria-label="Evidence"
        aria-invalid={parsed.bad !== null}
        placeholder="Evidence: entry ids like rec_… (optional)"
        spellCheck={false}
        value={evidence}
        onChange={(e) => {
          setEvidence(e.target.value)
        }}
      />
      {parsed.bad !== null ? (
        <p className={s.dialogNote} role="alert">
          “{parsed.bad}” is not an entry id. An id starts with rec_.
        </p>
      ) : null}
      <p className={s.dialogNote}>This adds a new dated entry. The idea itself stays unchanged.</p>
      {failed !== null ? (
        <p className={`${s.dialogNote} ${s.failed}`} role="alert">
          The outcome was not recorded. {failed}
        </p>
      ) : null}
    </Modal>
  )
}

function AddDialog({ onClose }: { onClose: () => void }): ReactElement {
  const [text, setText] = useState('')
  const [kind, setKind] = useState('idea')
  const [holds, setHolds] = useState('')
  const [checkBy, setCheckBy] = useState('')
  const dayId = useId()
  const [chance, setChance] = useState('')
  const [busy, setBusy] = useState(false)
  const [failed, setFailed] = useState<string | null>(null)
  // spec 24 §4.1: the three optional fields of a hypothesis; with them the sentence is a prediction
  const hypothesis = kind === 'hypothesis'
  const percent = parsePercent(chance)
  const dated = hypothesis && (holds.trim() !== '' || checkBy !== '' || chance.trim() !== '')
  const incomplete = dated && (holds.trim() === '' || checkBy === '')
  const blocked = text.trim() === '' || incomplete || (dated && percent.bad)
  const send = (): void => {
    if (busy || blocked) return
    setBusy(true)
    setFailed(null)
    void useDirections
      .getState()
      .add(
        text,
        kind,
        dated ? { holds_if: holds.trim(), check_by: checkBy, probability: percent.value } : undefined,
      )
      .then((err) => {
        setBusy(false)
        if (err === null) onClose()
        else setFailed(err)
      })
  }
  return (
    <Modal
      title="Add a direction"
      onClose={onClose}
      actions={
        <>
          <button type="button" className={page.button} onClick={onClose}>
            Cancel
          </button>
          <button
            type="button"
            className={`${page.button} ${s.primary}`}
            data-default
            disabled={blocked}
            aria-busy={busy}
            onClick={send}
          >
            {busy ? 'Working…' : dated ? 'Seal prediction' : 'Add direction'}
          </button>
        </>
      }
    >
      <textarea
        className={`${s.textarea} ${s.field}`}
        aria-label="Your idea"
        placeholder="An idea, a hypothesis, an open question or a plan, in one sentence"
        maxLength={MAX_TEXT}
        rows={3}
        value={text}
        data-autofocus
        onChange={(e) => {
          setText(e.target.value)
        }}
      />
      <div className={`${page.seg} ${s.field} ${s.choice}`} role="radiogroup" aria-label="Kind">
        {KINDS.map((k) => (
          <button
            key={k.value}
            type="button"
            role="radio"
            aria-checked={kind === k.value}
            onClick={() => {
              setKind(k.value)
            }}
          >
            {k.label}
          </button>
        ))}
      </div>
      {hypothesis ? (
        <div className={`${s.checkFields} ${s.field}`}>
          <label>
            Holds if
            <input
              className={s.input}
              aria-label="Holds if"
              placeholder="One sentence that decides it (optional)"
              maxLength={MAX_TEXT}
              value={holds}
              aria-invalid={incomplete && holds.trim() === ''}
              onChange={(e) => {
                setHolds(e.target.value)
              }}
            />
          </label>
          <label htmlFor={dayId}>
            Check by
            <DayField
              id={dayId}
              className={s.input}
              value={checkBy}
              invalid={incomplete && checkBy === ''}
              onChange={setCheckBy}
            />
          </label>
          <label>
            Probability
            <input
              className={s.input}
              aria-label="Probability"
              placeholder="70%"
              inputMode="numeric"
              value={chance}
              aria-invalid={percent.bad}
              onChange={(e) => {
                setChance(e.target.value)
              }}
            />
          </label>
        </div>
      ) : null}
      <p className={s.dialogNote}>
        {dated
          ? 'Sealed as your own entry, dated now: Prediction, Holds if, Check by. On the check date cortex asks you whether it held.'
          : 'Your sentence is sealed as your own entry, dated now.'}
      </p>
      {incomplete ? <p className={s.dialogNote}>A check date needs both Holds if and Check by.</p> : null}
      {dated && percent.bad ? (
        <p className={s.dialogNote} role="alert">
          Probability is a whole percent from 1 to 99.
        </p>
      ) : null}
      {failed !== null ? (
        <p className={`${s.dialogNote} ${s.failed}`} role="alert">
          The direction was not added. {failed}
        </p>
      ) : null}
    </Modal>
  )
}

function EditDialog({
  id,
  statement,
  onClose,
}: {
  id: string
  statement: string
  onClose: () => void
}): ReactElement {
  const [text, setText] = useState(statement)
  const [busy, setBusy] = useState(false)
  const [failed, setFailed] = useState<string | null>(null)
  const unchanged = text.trim() === '' || text.trim() === statement
  const send = (): void => {
    if (busy || unchanged) return
    setBusy(true)
    setFailed(null)
    void useDirections
      .getState()
      .edit(id, text)
      .then((err) => {
        setBusy(false)
        if (err === null) onClose()
        else setFailed(err)
      })
  }
  return (
    <Modal
      title={id.startsWith('dead_') ? 'Edit dead end' : 'Edit direction'}
      onClose={onClose}
      actions={
        <>
          <button type="button" className={page.button} onClick={onClose}>
            Cancel
          </button>
          <button
            type="button"
            className={`${page.button} ${s.primary}`}
            data-default
            disabled={unchanged}
            aria-busy={busy}
            onClick={send}
          >
            {busy ? 'Working…' : 'Save'}
          </button>
        </>
      }
    >
      <textarea
        className={`${s.textarea} ${s.field}`}
        aria-label="Statement"
        maxLength={MAX_TEXT}
        rows={3}
        value={text}
        data-autofocus
        onChange={(e) => {
          setText(e.target.value)
        }}
      />
      <p className={s.dialogNote}>
        Only the words shown here change. The entry where it first appeared stays sealed as it was.
      </p>
      {failed !== null ? (
        <p className={`${s.dialogNote} ${s.failed}`} role="alert">
          It was not saved. {failed}
        </p>
      ) : null}
    </Modal>
  )
}

function RemoveDialog({
  id,
  dead,
  onClose,
}: {
  id: string
  dead: boolean
  onClose: () => void
}): ReactElement {
  const [failed, setFailed] = useState<string | null>(null)
  return (
    <Modal
      title={dead ? 'Not a dead end?' : 'Not an idea?'}
      onClose={onClose}
      actions={
        <>
          <button type="button" className={page.button} data-default onClick={onClose}>
            Cancel
          </button>
          <button
            type="button"
            className={page.button}
            onClick={() => {
              void useDirections
                .getState()
                .remove(id)
                .then((err) => {
                  if (err === null) onClose()
                  else setFailed(err)
                })
            }}
          >
            Remove
          </button>
        </>
      }
    >
      <p className={page.modalText}>
        It leaves this page and is not found again. The entries it came from stay in your record.
      </p>
      {failed !== null ? (
        <p className={`${s.dialogNote} ${s.failed}`} role="alert">
          It was not removed. {failed}
        </p>
      ) : null}
    </Modal>
  )
}

function Search(): ReactElement {
  const q = useDirections((st) => st.filter.q)
  const [text, setText] = useState(q)
  useEffect(() => {
    if (text === q) return undefined
    const t = window.setTimeout(() => {
      useDirections.getState().setFilter({ q: text })
    }, 200)
    return () => {
      window.clearTimeout(t)
    }
  }, [text, q])
  return (
    <input
      className={s.search}
      aria-label="Search directions and dead ends"
      placeholder="Search"
      spellCheck={false}
      value={text}
      onChange={(e) => {
        setText(e.target.value)
      }}
      onKeyDown={(e) => {
        if (e.key === 'Escape' && text !== '') {
          e.stopPropagation()
          setText('')
        }
      }}
    />
  )
}

type Dialog =
  | { type: 'add' }
  | { type: 'outcome'; d: Direction }
  | { type: 'edit'; id: string; statement: string }
  | { type: 'remove'; id: string }
  | null

export function DirectionsPage(): ReactElement {
  const data = useDirections((st) => st.data)
  const error = useDirections((st) => st.error)
  const loading = useDirections((st) => st.loading)
  const filter = useDirections((st) => st.filter)
  const [dialog, setDialog] = useState<Dialog>(() =>
    new URLSearchParams(window.location.hash.slice(1)).has('add') ? { type: 'add' } : null,
  )

  useEffect(() => {
    // deep links for tests and screenshots: #status=held, #open=<id>, #add, #outcome=<id>
    const h = new URLSearchParams(window.location.hash.slice(1))
    const status = STATUS_TABS.find((t) => t.value === h.get('status'))?.value
    if (status !== undefined) useDirections.setState((st) => ({ filter: { ...st.filter, status } }))
    void useDirections
      .getState()
      .load()
      .then(() => {
        const open = h.get('open')
        if (open !== null) void useDirections.getState().open(open)
        const want = h.get('outcome')
        const d = useDirections.getState().data?.directions.find((x) => x.id === want)
        if (d !== undefined) setDialog({ type: 'outcome', d })
      })
  }, [])

  useEffect(() => {
    const guard = (e: KeyboardEvent): void => {
      if (e.metaKey || e.ctrlKey) return
      if (CANVAS_KEYS.has(e.key) || (e.altKey && /^Digit[1-6]$/.test(e.code))) e.stopPropagation()
    }
    document.addEventListener('keydown', guard)
    return () => {
      document.removeEventListener('keydown', guard)
    }
  }, [])

  const kinds: Option[] = [{ value: 'all', label: 'All' }, ...KINDS]
  const projects: Option[] = [
    { value: 'all', label: 'All' },
    ...(data?.projects ?? []).map((p) => ({ value: p.id, label: p.name })),
  ]
  const more = (shown: number, total: number): ReactElement | null =>
    shown < total ? (
      <p className={s.more}>
        Showing the newest {String(shown)} of {String(total)}. Narrow the list with the filters.
      </p>
    ) : null
  const shownTotal = data === null ? 0 : data.counts[filter.status]

  return (
    <section className={page.page} aria-label="Lab, Directions" data-page="lab" data-tab="directions">
      <header className={page.head}>
        <div className={page.headText}>
          <div className="label">Lab / Directions</div>
          <h1 className={page.title}>Directions</h1>
        </div>
        <div className={page.actions}>
          <button
            type="button"
            className={page.button}
            onClick={() => {
              setDialog({ type: 'add' })
            }}
          >
            Add a direction
          </button>
        </div>
      </header>
      <LabTabs />
      <div className={page.tabs}>
        {/* the Lab's canvas views (phase 8, D-065): they open on the canvas, turnable like every view */}
        <div className={page.seg} role="group" aria-label="Lab views">
          {LAB_FORMS.map((f) => (
            <button
              key={f}
              type="button"
              onClick={() => {
                // the canvas store loads only with the canvas (its tests run without one)
                void import('../canvas/vizStore').then(({ useViz }) => {
                  useViz.getState().setForm(f)
                  useNav.getState().setPage('brain')
                })
              }}
            >
              {LAB_LABELS[f]}
            </button>
          ))}
        </div>
      </div>
      <div className={page.filters}>
        <div className={page.seg} role="tablist" aria-label="Status">
          {STATUS_TABS.map((t) => (
            <button
              key={t.value}
              type="button"
              role="tab"
              aria-selected={filter.status === t.value}
              onClick={() => {
                useDirections.getState().setFilter({ status: t.value })
              }}
            >
              {t.label}
              {data === null ? null : <span className={s.count}>{String(data.counts[t.value])}</span>}
            </button>
          ))}
        </div>
        <Dropdown
          text={`Kind: ${kinds.find((o) => o.value === filter.kind)?.label ?? 'All'}`}
          label="Kind"
          value={filter.kind}
          options={kinds}
          onChange={(v) => {
            useDirections.getState().setFilter({ kind: v })
          }}
        />
        <Dropdown
          text={`Project: ${projects.find((o) => o.value === filter.project)?.label ?? 'All'}`}
          label="Project"
          value={filter.project}
          options={projects}
          disabled={projects.length < 2}
          onChange={(v) => {
            useDirections.getState().setFilter({ project: v })
          }}
        />
        <Search />
      </div>
      <div className={s.body} aria-busy={loading}>
        {data === null && error === null ? <div className={page.loadingText}>Loading…</div> : null}
        {error !== null ? (
          <div className={page.notice} role="alert">
            Could not load. {error}
            <button
              type="button"
              className={page.linkButton}
              onClick={() => {
                void useDirections.getState().load()
              }}
            >
              Retry
            </button>
          </div>
        ) : null}
        {data !== null ? (
          <div className={s.columns}>
            <section className={s.column} aria-label="Directions">
              <h2 className="label">
                Directions · <span className={s.total}>{String(shownTotal)}</span>
              </h2>
              {filter.status === 'due' && data.predictions !== undefined ? (
                <p
                  className={s.tally}
                  data-tally
                  title="Every hypothesis with a check date, by your own answers"
                >
                  {predictionsLine(data.predictions)}
                </p>
              ) : null}
              {data.directions.length === 0 ? (
                <p className={s.empty}>{emptyDirections(filter.status, filter.q)}</p>
              ) : (
                <ul className={s.cards}>
                  {data.directions.map((d) => (
                    <DirectionCard
                      key={d.id}
                      d={d}
                      onOutcome={() => {
                        setDialog({ type: 'outcome', d })
                      }}
                      onEdit={() => {
                        setDialog({ type: 'edit', id: d.id, statement: d.statement })
                      }}
                      onRemove={() => {
                        setDialog({ type: 'remove', id: d.id })
                      }}
                    />
                  ))}
                </ul>
              )}
              {more(data.directions.length, shownTotal)}
            </section>
            <section className={s.column} aria-label="Dead ends">
              <h2 className="label">
                Dead ends · <span className={s.total}>{String(data.counts.dead_ends)}</span>
              </h2>
              {data.dead_ends.length === 0 ? (
                <p className={s.empty}>{emptyDeadEnds(filter.q)}</p>
              ) : (
                <ul className={s.cards}>
                  {data.dead_ends.map((d) => (
                    <DeadEndCard
                      key={d.id}
                      d={d}
                      onEdit={() => {
                        setDialog({ type: 'edit', id: d.id, statement: d.statement })
                      }}
                      onRemove={() => {
                        setDialog({ type: 'remove', id: d.id })
                      }}
                    />
                  ))}
                </ul>
              )}
              {more(data.dead_ends.length, data.counts.dead_ends)}
            </section>
          </div>
        ) : null}
      </div>
      {dialog?.type === 'add' ? (
        <AddDialog
          onClose={() => {
            setDialog(null)
          }}
        />
      ) : null}
      {dialog?.type === 'outcome' ? (
        <OutcomeDialog
          d={dialog.d}
          onClose={() => {
            setDialog(null)
          }}
        />
      ) : null}
      {dialog?.type === 'edit' ? (
        <EditDialog
          id={dialog.id}
          statement={dialog.statement}
          onClose={() => {
            setDialog(null)
          }}
        />
      ) : null}
      {dialog?.type === 'remove' ? (
        <RemoveDialog
          id={dialog.id}
          dead={dialog.id.startsWith('dead_')}
          onClose={() => {
            setDialog(null)
          }}
        />
      ) : null}
    </section>
  )
}
