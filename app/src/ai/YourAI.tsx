// Zone D2 "Your AI" (08 §5.9, `⌘J`): head with model, "+ world knowledge" and close; tabs Chat and
// Actions; the chat (§3.15) with citation chips (§3.16), the action line with Undo under answers that
// changed the window, SOURCES under answers with evidence; the field at the bottom.
import { useEffect, useMemo, useRef, useState, type ReactElement } from 'react'
import { Icon, Seal } from '../design/icons'
import { useStore } from '../lib/store'
import { uiClock } from '../lib/uiClock'
import { hoverLine } from './fx'
import {
  chipCode,
  copyText,
  clock,
  isoDay,
  leftOutLine,
  pieces,
  TABLE_COLS,
  usedCitations,
  type Citation,
} from './model'
import { useNav } from '../lib/nav'
import { useAi, type Action, type Message } from './store'
import { saveNote } from './api'
import { oidOfNum } from './window'
import { vizIndex } from '../canvas/vizIndex'
import s from './ai.module.css'

export const SUGGESTIONS = [
  'What is my rhythm?',
  'Show me everything about my thesis from last spring',
  'When did I first raise this idea?',
] as const

/** Words appear one after another (a stream without one: 05 §19 answers arrive whole over REST). */
function useReveal(text: string, run: boolean): number {
  const words = useMemo(() => text.split(/(\s+)/), [text])
  const animate = run && typeof window.requestAnimationFrame === 'function'
  const [n, setN] = useState(0)
  useEffect(() => {
    if (!animate) return undefined
    const t0 = uiClock.now()
    let raf = 0
    const tick = (): void => {
      // about 90 words a second; Off shows the whole text at once (09 §8.5)
      const off = document.documentElement.dataset['motion'] === 'off'
      const k = off ? words.length : Math.min(words.length, Math.floor((uiClock.now() - t0) / 11))
      setN(k)
      if (k < words.length) raf = window.requestAnimationFrame(tick)
    }
    raf = window.requestAnimationFrame(tick)
    return () => {
      window.cancelAnimationFrame(raf)
    }
  }, [words, animate])
  return animate ? words.slice(0, n).join('').length : text.length
}

function Chip({ c, mid, nums }: { c: Citation; mid: string; nums: Record<string, number> }): ReactElement {
  const first = c.record_ids[0]
  const num = first === undefined ? undefined : nums[first]
  const key = `${mid}-${String(c.n)}`
  return (
    <button
      type="button"
      className={s.chip}
      data-chip={key}
      title={`${chipCode(c)} · ${isoDay(c.date)}${c.claimed === true ? ' (claimed)' : ''}\n${c.quote}`}
      aria-label={`Source ${String(c.n)}: ${chipCode(c)}`}
      onMouseEnter={() => {
        if (num !== undefined) hoverLine(oidOfNum(num), key)
      }}
      onClick={() => {
        // opens the evidence in the inspector (zone D replaces D2)
        if (first !== undefined) {
          useAi.getState().setOpen(false)
          void useStore.getState().select(first)
        }
      }}
    >
      <i className={s.chipDot} />
      {c.n}
    </button>
  )
}

/** One line of an answer: text with chips; `*word*` is emphasis, a leading "- " a list item. */
/** Text with `*word*` as emphasis. */
function emphasis(text: string, key: string): (string | ReactElement)[] {
  return text
    .split(/(\*[^*]+\*)/)
    .map((t, k) =>
      t.startsWith('*') && t.endsWith('*') && t.length > 2 ? (
        <em key={`${key}-${String(k)}`}>{t.slice(1, -1)}</em>
      ) : (
        t
      ),
    )
}

function Line({ line, m, byN }: { line: string; m: Message; byN: Map<number, Citation> }): ReactElement {
  const item = line.startsWith('- ')
  const body = item ? line.slice(2) : line
  const ps = pieces(body)
  const parts: (string | ReactElement | null)[] = []
  ps.forEach((p, i) => {
    if (p.kind === 'world') {
      parts.push(
        <span key={i} className={s.world}>
          world
        </span>,
      )
      return
    }
    if (p.kind === 'cite') {
      const c = byN.get(p.n)
      if (c === undefined) return
      const chip = <Chip key={i} c={c} mid={m.id} nums={m.nums ?? {}} />
      // the full stop or comma after a chip stays on its line (critic round 2: a lone "." below)
      const next = ps[i + 1]
      const punct = next?.kind === 'text' ? /^[.,;:!?)]+/.exec(next.text)?.[0] : undefined
      if (punct === undefined) parts.push(chip)
      else
        parts.push(
          <span key={`g${String(i)}`} className={s.glued}>
            {chip}
            {punct}
          </span>,
        )
      return
    }
    const prev = ps[i - 1]
    const text = prev?.kind === 'cite' && byN.has(prev.n) ? p.text.replace(/^[.,;:!?)]+/, '') : p.text
    parts.push(...emphasis(text, String(i)))
  })
  return item ? <li dir="auto">{parts}</li> : <p dir="auto">{parts}</p>
}

function AnswerBody({ m, shown }: { m: Message; shown: number }): ReactElement {
  const a = m.answer
  const byN = useMemo(() => new Map((a?.citations ?? []).map((c) => [c.n, c])), [a])
  const text = m.text.slice(0, shown)
  const streaming = shown < m.text.length
  const lines = text.split('\n')
  const blocks: ReactElement[] = []
  let list: ReactElement[] = []
  lines.forEach((l, i) => {
    if (l.startsWith('- ')) list.push(<Line key={i} line={l} m={m} byN={byN} />)
    else {
      if (list.length > 0) blocks.push(<ul key={`u${String(i)}`}>{list}</ul>)
      list = []
      if (l.trim() !== '') blocks.push(<Line key={i} line={l} m={m} byN={byN} />)
    }
  })
  if (list.length > 0) blocks.push(<ul key="u-end">{list}</ul>)
  return (
    <div className={`${s.aiText} selectable`}>
      {blocks}
      {streaming ? <i className={s.cursor} aria-hidden="true" /> : null}
    </div>
  )
}

function Sources({ m }: { m: Message }): ReactElement | null {
  const [open, setOpen] = useState(true)
  const a = m.answer
  if (a === undefined || a.citations.length === 0) return null
  // in their numbers' order: the No-AI answers number their sources by date (critic round 2)
  const used = [...usedCitations(a.answer, a.citations)].sort((x, y) => x.n - y.n)
  return (
    <div className={s.sources}>
      <button
        type="button"
        className={`label ${s.sourcesHead}`}
        aria-expanded={open}
        onClick={() => {
          setOpen(!open)
        }}
      >
        <Icon name={open ? 'chevronDown' : 'chevronRight'} />
        Sources · {used.length}
      </button>
      {open ? (
        <ul className={s.sourceList}>
          {used.map((c) => (
            <li key={c.n}>
              <Chip c={c} mid={`${m.id}s`} nums={m.nums ?? {}} />
              <span className={s.sourceBody}>
                <span className={s.sourceQuote} dir="auto" title={c.quote}>
                  {c.quote}
                </span>
                <span className={s.sourceMeta}>
                  {speakerWord(c) === '' ? '' : `${speakerWord(c)} · `}
                  {isoDay(c.date)}
                  {c.date !== null ? (
                    <span className={s.sourceSeal}>
                      {/* the seal of 08 §3.18, as in every list: hollow = the date comes from an
                          import and is not proven, full = sealed when it happened */}
                      <Seal
                        state={c.claimed === true ? 'unverified' : 'verified'}
                        title={
                          c.claimed === true
                            ? `Unverified date · claimed ${isoDay(c.date)} by the import`
                            : `Verified · sealed ${isoDay(c.date)}`
                        }
                      />
                    </span>
                  ) : null}
                </span>
              </span>
            </li>
          ))}
        </ul>
      ) : null}
    </div>
  )
}

/** Who said a cited passage, for the SOURCES row: "You", "Assistant", or the kind of a derived item. */
function speakerWord(c: Citation): string {
  if (c.speaker === 'user') return 'You'
  if (c.speaker === 'assistant') return 'Assistant'
  if (c.speaker === 'other') return 'Other'
  if (c.speaker === 'machine') return 'Tool'
  if (c.type !== 'record') return c.type.replace('_', ' ')
  return ''
}

function ActionLine({ id }: { id: string }): ReactElement | null {
  const a = useAi((st) => st.actions.find((x) => x.id === id))
  if (a === undefined) return null
  return (
    <div className={`${s.actionLine} ${a.undone ? s.undone : ''}`}>
      <span>
        {a.verb ?? 'Opened'}: {a.line}
      </span>
      {a.undo !== null && !a.undone ? (
        <button
          type="button"
          className={s.ghost}
          onClick={() => {
            void useAi.getState().undo(a.id)
          }}
        >
          Undo
        </button>
      ) : null}
    </div>
  )
}

function Table({ m }: { m: Message }): ReactElement | null {
  const t = m.table
  if (t === undefined) return null
  // the column is 300 px wide: the first columns, and a last one that says how many more there are
  const cols = t.across.slice(0, TABLE_COLS)
  const more = t.across.length - cols.length
  return (
    <div className={s.tableWrap}>
      <table className={s.miniTable}>
        <thead>
          <tr>
            <th />
            {cols.map((x) => (
              <th key={x} scope="col">
                {x}
              </th>
            ))}
          </tr>
        </thead>
        <tbody>
          {t.down.map((d, i) => (
            <tr key={d}>
              <th scope="row">{d}</th>
              {cols.map((x, k) => (
                <td key={x}>{(t.cells[i]?.[k] ?? 0).toLocaleString('en')}</td>
              ))}
            </tr>
          ))}
        </tbody>
      </table>
      {/* the rest is in the table builder (critic round 3: four of ten months, no sign of more) */}
      {more > 0 ? (
        <p className={s.tableMore}>
          +{String(more)} more {more === 1 ? 'column' : 'columns'} ({t.across[cols.length]} to{' '}
          {t.across[t.across.length - 1]}) in the table builder
        </p>
      ) : null}
    </div>
  )
}

/** Per message on hover (08 §3.15): Copy, Save as note, Helpful, Not helpful — 20 × 20 icon buttons. */
function MsgTools({ m }: { m: Message }): ReactElement {
  const [saved, setSaved] = useState<'no' | 'saving' | 'saved' | 'failed'>('no')
  const rated = m.answer?.recall_id !== undefined && m.answer.recall_id !== ''
  return (
    <span className={s.msgTools}>
      <button
        type="button"
        aria-label="Copy"
        title="Copy"
        onClick={() => {
          copyText(m.text)
        }}
      >
        <svg width="12" height="12" viewBox="0 0 12 12" fill="none" aria-hidden="true">
          <path d="M4 4h6v6H4zM2 8V2h6" stroke="currentColor" />
        </svg>
      </button>
      <button
        type="button"
        aria-label="Save as note"
        title={
          saved === 'saved'
            ? 'Saved as a note in your record'
            : saved === 'failed'
              ? 'Could not save'
              : 'Save as note'
        }
        aria-pressed={saved === 'saved'}
        disabled={saved === 'saving' || saved === 'saved'}
        onClick={() => {
          setSaved('saving')
          saveNote(noteText(m))
            .then(() => {
              setSaved('saved')
            })
            .catch(() => {
              setSaved('failed')
            })
        }}
      >
        <svg width="12" height="12" viewBox="0 0 12 12" fill="none" aria-hidden="true">
          <path d="M3 1.5h6v9L6 8.5l-3 2z" stroke="currentColor" />
        </svg>
      </button>
      {rated ? (
        <>
          <button
            type="button"
            aria-label="Helpful"
            title="Helpful"
            aria-pressed={m.helpful === true}
            onClick={() => {
              void useAi.getState().rate(m.id, true)
            }}
          >
            <Thumb />
          </button>
          <button
            type="button"
            aria-label="Not helpful"
            title="Not helpful"
            aria-pressed={m.helpful === false}
            onClick={() => {
              void useAi.getState().rate(m.id, false)
            }}
          >
            <Thumb down />
          </button>
        </>
      ) : null}
    </span>
  )
}

/** A thumb, up or down (12 × 12, one stroke). */
function Thumb({ down = false }: { down?: boolean }): ReactElement {
  return (
    <svg
      width="12"
      height="12"
      viewBox="0 0 12 12"
      fill="none"
      aria-hidden="true"
      style={down ? { transform: 'scaleY(-1)' } : undefined}
    >
      <path
        d="M1.5 5.5h2v5h-2zM3.5 10.5h5l1.5-4.5V5H7l.5-3L6.5 1.5 3.5 5.5"
        stroke="currentColor"
        strokeLinejoin="round"
      />
    </svg>
  )
}

/** The note "Save as note" writes: the answer, its sources by date and words. */
function noteText(m: Message): string {
  const a = m.answer
  const lines = [m.text]
  if (a !== undefined && a.citations.length > 0) {
    lines.push('', 'Sources:')
    for (const c of usedCitations(a.answer, a.citations))
      lines.push(`[${String(c.n)}] ${isoDay(c.date)} · ${c.quote}`)
  }
  return lines.join('\n')
}

function Msg({ m, last, retry }: { m: Message; last: boolean; retry: (text: string) => void }): ReactElement {
  // a used-up budget is not tried again (08 §5.9: the field waits until the budget resets)
  const spent = useAi((st) => st.notice?.kind === 'budget')
  // the answer's words appear one after another; what hangs under it (SOURCES, the footnotes) comes
  // when the sentence that cites them is complete (critic round 3: SOURCES · 5 stood complete while
  // the sentence was still at "First mention: 2 March 2026, in")
  const shown = useReveal(m.text, m.role !== 'you' && m.answer !== undefined)
  const streaming = m.role !== 'you' && m.answer !== undefined && shown < m.text.length
  if (m.role === 'you')
    return (
      <div className={s.msg}>
        <div className={`label ${s.msgHead}`}>You · {clock(m.at)}</div>
        <div className={`${s.youText} selectable`} dir="auto">
          {m.text}
        </div>
      </div>
    )
  const sources = m.answer?.citations.length ?? 0
  const thin = m.answer !== undefined && !m.answer.found
  return (
    <div className={s.msg} data-pending={m.pending === true || undefined}>
      <div className={`label ${s.msgHead}`}>
        Your AI
        {/* one rule for every answer (critic round 3: some heads named "No AI", some none): the model
            that wrote it, or "No AI" when none did — a table, an action, a show, an error alike */}
        {m.pending === true ? null : (
          <span className={s.model}>
            {'\u00a0·\u00a0'}
            {m.model ?? 'No AI'}
          </span>
        )}
        {`\u00a0·\u00a0${clock(m.at)}`}
        {m.answer !== undefined ? <MsgTools m={m} /> : null}
      </div>
      {m.pending === true ? (
        <div className={s.thinking}>
          <i className={s.loadLine} />
          <span>Reading your record…</span>
        </div>
      ) : m.error !== undefined ? (
        <div className={s.failed} role="alert">
          <p>Your AI could not answer. {m.error}</p>
          {last && !spent ? (
            <button
              type="button"
              className={s.ghost}
              onClick={() => {
                retry(m.text)
              }}
            >
              Try again
            </button>
          ) : null}
        </div>
      ) : m.answer !== undefined ? (
        <AnswerBody m={m} shown={shown} />
      ) : (
        <div className={`${s.aiText} selectable`}>
          <p>{m.text}</p>
        </div>
      )}
      <Table m={m} />
      {m.actions.map((id) => (
        <ActionLine key={id} id={id} />
      ))}
      {streaming ? null : <Sources m={m} />}
      {!streaming && leftOutLine(m.answer?.left_out ?? []) !== null ? (
        <div className={s.footnote}>{leftOutLine(m.answer?.left_out ?? [])}</div>
      ) : null}
      {!streaming && (thin || (m.answer?.mode === 'extractive' && sources <= 3)) ? (
        <div className={s.footnote}>
          Answered only from your record. {sources} {sources === 1 ? 'entry' : 'entries'} found.
        </div>
      ) : null}
    </div>
  )
}

function Chat(): ReactElement {
  const messages = useAi((st) => st.messages)
  const log = useRef<HTMLDivElement>(null)
  const inner = useRef<HTMLDivElement>(null)
  // the log stays at its end while an answer streams in and its SOURCES open — unless the person
  // scrolled up to read
  const stick = useRef(true)
  useEffect(() => {
    const el = log.current
    if (el !== null) el.scrollTop = el.scrollHeight
    stick.current = true
  }, [messages.length])
  const empty = messages.length === 0
  useEffect(() => {
    const el = log.current
    const body = inner.current
    if (el === null || body === null || typeof ResizeObserver === 'undefined') return undefined
    const ro = new ResizeObserver(() => {
      if (stick.current) el.scrollTop = el.scrollHeight
    })
    ro.observe(body)
    return () => {
      ro.disconnect()
    }
  }, [empty])
  const lastQuestion = [...messages].reverse().find((m) => m.role === 'you')?.text ?? ''
  if (messages.length === 0)
    return (
      <div className={s.empty}>
        {SUGGESTIONS.map((t) => (
          <button
            key={t}
            type="button"
            className={s.suggestion}
            onClick={() => {
              void useAi.getState().send(t)
            }}
          >
            {t}
          </button>
        ))}
        <p className={s.emptyNote}>
          Answers come from your record. Every change to this window can be undone.
        </p>
      </div>
    )
  return (
    <div
      ref={log}
      className={s.log}
      role="log"
      aria-live="polite"
      aria-label="Chat with your AI"
      onScroll={(e) => {
        const el = e.currentTarget
        stick.current = el.scrollHeight - el.scrollTop - el.clientHeight < 24
      }}
    >
      <div ref={inner} className={s.logInner}>
        {messages.map((m, i) => (
          <Msg
            key={m.id}
            m={m}
            last={i === messages.length - 1}
            retry={() => {
              void useAi.getState().send(lastQuestion)
            }}
          />
        ))}
      </div>
    </div>
  )
}

function ActionRow({ a }: { a: Action }): ReactElement {
  return (
    <li className={`${s.actionRow} ${a.undone ? s.undone : ''}`}>
      <span className={s.actionTime}>{clock(a.at)}</span>
      <span className={s.actionText}>
        <span>{a.sentence}</span>
        <span className={s.actionView}>{a.line}</span>
      </span>
      {a.undo !== null && !a.undone ? (
        <button
          type="button"
          className={s.ghost}
          onClick={() => {
            void useAi.getState().undo(a.id)
          }}
        >
          Undo
        </button>
      ) : null}
    </li>
  )
}

function Actions(): ReactElement {
  const actions = useAi((st) => st.actions)
  if (actions.length === 0)
    return (
      <div className={s.empty}>
        <p className={s.emptyNote}>
          Nothing changed yet. Every change your AI makes to this window is listed here.
        </p>
      </div>
    )
  return (
    <ul className={s.actionList} aria-label="Actions of your AI">
      {actions.map((a) => (
        <ActionRow key={a.id} a={a} />
      ))}
    </ul>
  )
}

/** No AI set up, or the budget used up (08 §5.9): a line above the field. "Set up an AI" opens
 *  Settings → Models (the built-in AI); budgets can be changed in a later version, so the budget line
 *  only says when it resets (no button to a page that is not there yet). */
function NoticeLine(): ReactElement | null {
  const notice = useAi((st) => st.notice)
  if (notice === null) return null
  return (
    <div className={s.notice} role="status">
      <p>
        {notice.kind === 'none'
          ? 'No AI is set up. You can still search with ⌘K.'
          : `This month's budget is used up. It resets on ${notice.resets}.`}
      </p>
      {notice.kind === 'none' ? (
        <button
          type="button"
          className={s.ghost}
          onClick={() => {
            useAi.getState().setOpen(false)
            useNav.getState().openSettings('models')
          }}
        >
          Set up an AI
        </button>
      ) : null}
    </div>
  )
}

function Field(): ReactElement {
  const [text, setText] = useState('')
  const [hist, setHist] = useState(-1)
  const spent = useAi((st) => st.notice?.kind === 'budget')
  const busy = useAi((st) => st.busy) || spent
  const history = useAi((st) => st.history)
  const ref = useRef<HTMLTextAreaElement>(null)
  useEffect(() => {
    ref.current?.focus()
  }, [])
  const go = (): void => {
    const t = text.trim()
    if (t === '' || busy) return
    setText('')
    setHist(-1)
    void useAi.getState().send(t)
  }
  return (
    <div className={s.field} data-disabled={spent || undefined}>
      <textarea
        ref={ref}
        rows={2}
        aria-label="Ask your record, or tell the window what to show"
        placeholder={
          spent ? 'Waiting for next month’s budget' : 'Ask your record, or tell the window what to show'
        }
        value={text}
        disabled={spent}
        spellCheck={false}
        onChange={(e) => {
          setText(e.target.value)
        }}
        onKeyDown={(e) => {
          if (e.key === 'Enter' && !e.shiftKey) {
            e.preventDefault()
            go()
          } else if (e.key === 'ArrowUp' && text === '' && history.length > 0) {
            e.preventDefault()
            const k = Math.min(history.length - 1, hist + 1)
            setHist(k)
            setText(history[k] ?? '')
          } else if (e.key === 'Escape') {
            e.stopPropagation()
            if (text !== '') setText('')
            else useAi.getState().setOpen(false)
          }
        }}
      />
      <div className={s.fieldTools}>
        <button
          type="button"
          className={s.iconButton}
          disabled
          title="Speaking to your AI arrives with local Whisper"
        >
          <svg width="12" height="12" viewBox="0 0 12 12" fill="none" aria-hidden="true">
            <path
              d="M4.5 1.5h3v5h-3zM2.5 5.5c0 2 1.5 3.5 3.5 3.5s3.5-1.5 3.5-3.5M6 9v2"
              stroke="currentColor"
            />
          </svg>
        </button>
        <button
          type="button"
          className={s.send}
          disabled={busy || text.trim() === ''}
          onClick={go}
          aria-label="Send"
          title="Send ↩ · new line ⇧↩"
        >
          ↩
        </button>
      </div>
    </div>
  )
}

/** 960–1099 px (08 §4.8): the column lies over zone C as a panel. The picture moves into the part of
 *  the canvas it leaves free and fits it (§4.2: the canvas re-projects, the particles keep their
 *  layout) — also when the column was open before the brain stood, and again after every new form
 *  (each lands on its own start view); closing the column gives the whole canvas back. */
function useBesideColumn(ref: { current: HTMLElement | null }): void {
  useEffect(() => {
    const el = ref.current
    if (el === null || getComputedStyle(el).position !== 'absolute') return undefined
    const near = (a: number, b: number, tol: number): boolean => Math.abs(a - b) <= tol
    /** the start view of the form on screen, moved beside the column and fitted to what is left */
    const beside = (): { panX: number; distance: number; homePan: number; homeDist: number } | null => {
      const e = vizIndex.engine
      const h = vizIndex.layout?.home
      if (e === null || h === undefined) return null
      const w = el.getBoundingClientRect().width
      const cw = Math.max(1, e.canvas.clientWidth)
      const k = Math.min(1.6, 1 / Math.max(0.3, (cw - w) / cw))
      return { panX: h.panX - w / 2, distance: h.distance * k, homePan: h.panX, homeDist: h.distance }
    }
    // whenever the camera heads for the start view (a new form, key 0), it goes beside the column
    const tick = (): void => {
      const e = vizIndex.engine
      const b = beside()
      if (e === null || b === null) return
      const g = e.camera.goalState
      if (near(g.panX, b.homePan, 2) && near(g.distance, b.homeDist, b.homeDist * 1e-3))
        e.camera.goTo({ panX: b.panX, distance: b.distance })
    }
    tick()
    const poll = window.setInterval(tick, 200)
    return () => {
      window.clearInterval(poll)
      const e = vizIndex.engine
      const b = beside()
      if (e === null || b === null) return
      const g = e.camera.goalState
      if (near(g.panX, b.panX, 2) && near(g.distance, b.distance, b.distance * 1e-3))
        e.camera.goTo({ panX: b.homePan, distance: b.homeDist })
    }
  }, [ref])
}

export function YourAI(): ReactElement {
  const tab = useAi((st) => st.tab)
  const world = useAi((st) => st.world)
  const model = useAi((st) => st.model)
  const col = useRef<HTMLElement>(null)
  useBesideColumn(col)
  return (
    <aside ref={col} className={s.column} aria-label="Your AI">
      <div className={s.head}>
        <span className={s.title}>Your AI</span>
        <span className={s.modelPick} title={`${model} · the models you set up show here`}>
          <span className={s.modelName}>{model}</span>
          <Icon name="chevronDown" />
        </span>
        <button
          type="button"
          className={s.iconButton}
          aria-label="Close Your AI"
          title="Close ⌘J"
          onClick={() => {
            useAi.getState().setOpen(false)
          }}
        >
          <Icon name="close" />
        </button>
      </div>
      <div className={s.tabRow}>
        <div className={s.tabs} role="tablist" aria-label="Your AI">
          {(['chat', 'actions'] as const).map((t) => (
            <button
              key={t}
              type="button"
              role="tab"
              aria-selected={tab === t}
              onClick={() => {
                useAi.getState().setTab(t)
              }}
            >
              {t === 'chat' ? 'Chat' : 'Actions'}
            </button>
          ))}
        </div>
        {/* beside the tabs, so the model's whole name fits in the head of a 300 px column */}
        <button
          type="button"
          role="switch"
          aria-checked={world}
          className={s.worldSwitch}
          title="Off: answers come only from your record"
          onClick={() => {
            useAi.getState().setWorld(!world)
          }}
        >
          <i className={world ? s.boxOn : s.box} />+ world knowledge
        </button>
      </div>
      {tab === 'chat' ? <Chat /> : <Actions />}
      <NoticeLine />
      <Field />
    </aside>
  )
}
