// The launcher window ⌥Space (02 §9): one input line, results below. Before the sign-in it shows the
// lock line alone and asks the service nothing else (spec 21: every route answers 423 then). The
// actions use the routes that do them in the main window: `+` → /api/add, `?` → /api/launcher/ask,
// `save` → /api/reader/save, `>` → /api/seal, /api/verify, /api/lock/lock or a plugin command.
import { useCallback, useEffect, useRef, useState, type ReactElement } from 'react'
import { z } from 'zod'
import { ApiError, getJson, sendJson } from '../lib/api'
import {
  Answer,
  answerHeight,
  Captured,
  heightFor,
  hint,
  MODE_WORD,
  modeOf,
  openTarget,
  plainLine,
  Results,
  sealedLine,
  step,
  type Item,
} from './model'
import s from './launcher.module.css'

const LockView = z.object({ locked: z.boolean() }).loose()
const SaveDone = z.object({ item: z.object({ title: z.string() }).loose() })
const RunDone = z.object({ result: z.object({ ok: z.boolean(), message: z.string().optional() }).loose() })

function shell(cmd: string, args?: Record<string, unknown>): void {
  const t = window.__TAURI_INTERNALS__
  if (t === undefined) return
  try {
    void t.invoke(cmd, args).catch(() => undefined)
  } catch {
    // not in the app (a browser during development or a screenshot)
  }
}

/** The launcher page (`index.html#launcher`). */
export function Launcher(): ReactElement {
  const [locked, setLocked] = useState<boolean | null>(null)
  const [input, setInput] = useState('')
  const [items, setItems] = useState<Item[]>([])
  const [sel, setSel] = useState(0)
  const [answer, setAnswer] = useState<Answer | null>(null)
  const [note, setNote] = useState<{ text: string; done: boolean } | null>(null)
  const field = useRef<HTMLInputElement>(null)
  const asked = useRef(0)
  const { mode, text } = modeOf(input)

  const checkLock = useCallback(() => {
    void getJson(LockView, '/api/lock')
      .then((v) => {
        setLocked(v.locked)
      })
      .catch(() => {
        setLocked(true)
      })
  }, [])

  // every opening: an empty line, the lock asked again
  useEffect(() => {
    checkLock()
    const open = (): void => {
      setInput('')
      setItems([])
      setAnswer(null)
      setNote(null)
      checkLock()
      field.current?.focus()
    }
    window.addEventListener('cortex:launcher-open', open)
    return () => {
      window.removeEventListener('cortex:launcher-open', open)
    }
  }, [checkLock])

  // results while typing (search and commands): asked from the change, not from an effect
  const typed = (value: string): void => {
    setInput(value)
    setAnswer(null)
    setNote(null)
    const m = modeOf(value)
    const n = ++asked.current
    if (
      locked !== false ||
      (m.mode !== 'search' && m.mode !== 'command') ||
      (m.mode === 'search' && m.text === '')
    ) {
      setItems([])
      return
    }
    void getJson(Results, `/api/launcher?q=${encodeURIComponent(value)}`)
      .then((r) => {
        if (n !== asked.current) return
        setItems(r.items)
        setSel(0)
      })
      .catch((e: unknown) => {
        if (e instanceof ApiError && e.code === 'CORTEX_LOCKED') setLocked(true)
      })
  }

  // the line has the keyboard once the window is open and the record is
  useEffect(() => {
    if (locked === false) field.current?.focus()
  }, [locked])

  // the window follows its content (the shell sizes the native window; the page draws the same box)
  const extra =
    answer !== null
      ? answerHeight(
          answer.answer,
          answer.citations.map((c) => `${c.date ?? 'undated'} · ${plainLine(c.quote)}`),
        )
      : note !== null || items.length === 0
        ? 40
        : 0
  const height = heightFor(items.length, locked === false ? extra : 0)
  useEffect(() => {
    shell('launcher_resize', { height })
  }, [height])

  const fail = (e: unknown): void => {
    if (e instanceof ApiError && e.code === 'CORTEX_LOCKED') {
      setLocked(true)
      return
    }
    setNote({ text: e instanceof Error ? e.message : 'That did not work.', done: false })
  }

  const runCommand = (item: Item): void => {
    const done = (t: string): void => {
      setNote({ text: t, done: true })
    }
    if (item.plugin !== undefined) {
      void sendJson(
        RunDone,
        `/api/plugins/${encodeURIComponent(item.plugin)}/commands/${encodeURIComponent(item.id)}`,
        {},
      )
        .then((r) => {
          done(r.result.ok ? `${item.title}: done` : (r.result.message ?? 'The plugin did not finish.'))
        })
        .catch(fail)
      return
    }
    switch (item.id) {
      case 'seal-now':
        void sendJson(z.unknown(), '/api/seal', {})
          .then(() => {
            done('Sealed now')
          })
          .catch(fail)
        return
      case 'verify-ledger':
        void sendJson(z.object({ result: z.string() }).loose(), '/api/verify', {})
          .then((r) => {
            done(r.result === 'ok' ? 'Ledger verified · green' : `Ledger: ${r.result}`)
          })
          .catch(fail)
        return
      case 'lock':
        void sendJson(z.unknown(), '/api/lock/lock', {}).then(() => {
          setLocked(true)
        })
        return
      default:
        shell('launcher_open', { target: openTarget(item) })
    }
  }

  const choose = (it: Item): void => {
    if (it.kind === 'command') runCommand(it)
    else shell('launcher_open', { target: openTarget(it) })
  }

  const enter = (cmd: boolean): void => {
    if (locked !== false) return
    if (mode === 'ask') {
      if (text === '') return
      if (cmd) {
        shell('launcher_open', { target: { kind: 'ask', id: text } })
        return
      }
      setNote({ text: 'Looking in your record…', done: false })
      void sendJson(Answer, '/api/launcher/ask', { question: text })
        .then((a) => {
          setNote(null)
          setAnswer(a)
        })
        .catch(fail)
      return
    }
    if (mode === 'capture') {
      if (text === '') return
      void sendJson(Captured, '/api/add', { text, client: 'launcher' })
        .then((r) => {
          typed('')
          setNote({ text: sealedLine(r.sealed_at, r.verified), done: true })
        })
        .catch(fail)
      return
    }
    if (mode === 'save') {
      void sendJson(SaveDone, '/api/reader/save', { url: text })
        .then((r) => {
          setNote({ text: `Saved “${r.item.title}” to the Reader`, done: true })
        })
        .catch(fail)
      return
    }
    const item = items[sel]
    if (item !== undefined) choose(item)
  }

  const onKey = (e: React.KeyboardEvent<HTMLInputElement>): void => {
    if (e.key === 'Escape') {
      e.preventDefault()
      shell('launcher_hide')
    } else if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
      e.preventDefault()
      setSel((v) => step(v, items.length, e.key === 'ArrowDown' ? 1 : -1))
    } else if (e.key === 'Enter') {
      e.preventDefault()
      enter(e.metaKey)
    } else if (e.key === 'c' && e.metaKey && (answer !== null || items[sel] !== undefined)) {
      // ⌘C copies the source (02 §9): the first cited passage, or the chosen line
      const quote = answer?.citations[0]?.quote ?? items[sel]?.title ?? ''
      if ((field.current?.selectionStart ?? 0) === (field.current?.selectionEnd ?? 0) && quote !== '') {
        e.preventDefault()
        void navigator.clipboard.writeText(quote)
        setNote({ text: 'Source copied', done: true })
      }
    }
  }

  if (locked !== false) {
    return (
      <div className={s.window} data-launcher="locked" style={{ height: '56px' }}>
        <div className={s.locked} role="status">
          {locked === null ? '' : 'CORTEX is locked. Sign in in the CORTEX window first.'}
          <span className={s.keys}>esc</span>
        </div>
      </div>
    )
  }

  return (
    <div
      className={s.window}
      data-launcher={mode}
      data-height={height}
      style={{ height: `${String(height)}px` }}
    >
      <div className={s.line}>
        <span className={s.prefix} aria-hidden="true">
          {MODE_WORD[mode]}
        </span>
        <input
          ref={field}
          className={s.input}
          value={input}
          spellCheck={false}
          aria-label="Launcher"
          placeholder="Search, ? ask, + capture, > command, save url"
          onChange={(e) => {
            typed(e.target.value)
          }}
          onKeyDown={onKey}
        />
        <span className={s.keys}>↑↓ ↵ ⌘C esc</span>
      </div>
      {items.length > 0 ? (
        <div className={s.list} role="listbox" aria-label="Results">
          {items.map((it, i) => (
            <div
              key={`${it.kind}:${it.id}`}
              className={s.row}
              role="option"
              tabIndex={-1}
              aria-selected={i === sel}
              onMouseEnter={() => {
                setSel(i)
              }}
              onClick={() => {
                choose(it)
              }}
              onKeyDown={(e) => {
                if (e.key === 'Enter') choose(it)
              }}
            >
              <span className={s.kind}>{it.kind === 'record' ? 'entry' : it.kind}</span>
              <span className={s.texts}>
                <span className={s.title}>{plainLine(it.title)}</span>
                {it.subtitle !== '' ? <span className={s.sub}>{plainLine(it.subtitle)}</span> : null}
              </span>
            </div>
          ))}
        </div>
      ) : null}
      {answer !== null ? (
        <div className={s.answer} aria-label="Answer">
          <div>{answer.found ? plainLine(answer.answer) : 'Your record holds nothing about this yet.'}</div>
          {answer.found && answer.mode === 'extractive' ? (
            <div className={s.made}>No AI · quoted from your record</div>
          ) : null}
          {answer.citations.length > 0 ? (
            <div className={s.sources}>
              {answer.citations.map((c) => (
                <div key={`${String(c.n)}:${c.id}`} className={s.source}>
                  <span className={s.chip}>[{c.n}]</span>
                  {c.date ?? 'undated'} · {plainLine(c.quote)}
                </div>
              ))}
            </div>
          ) : null}
        </div>
      ) : null}
      {note !== null ? (
        <div className={`${s.note} ${note.done ? s.done : ''}`} role="status">
          {note.text}
        </div>
      ) : items.length === 0 && answer === null ? (
        <div className={s.note}>{hint(mode, text)}</div>
      ) : null}
    </div>
  )
}
