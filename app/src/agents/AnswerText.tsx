// A Council answer as text (13 §1.1 COMPOSE): the composer writes a little markdown — a bold line per
// part of the question, "- **model**: …" for positions side by side, "_agreed · kept by 3/3_" and
// "> note" — and tags every sentence with its origin "[claude · rec_…, rec_…]". Here that becomes
// headings, a list, a quiet status line and small origin tags; no asterisk is ever shown.
import type { ReactElement, ReactNode } from 'react'
import s from './agents.module.css'

/** One inline piece: plain text, bold text or an origin tag. */
export type Piece =
  | { kind: 'text'; text: string }
  | { kind: 'bold'; text: string }
  | { kind: 'tag'; model: string; sources: string[] }

/** Split a line into text, **bold** and [model · sources] tags. */
export function pieces(line: string): Piece[] {
  const out: Piece[] = []
  const re = /\*\*(.+?)\*\*|\[([a-z0-9._-]+)(?: · ([^\]]*))?\]/gi
  let last = 0
  for (const m of line.matchAll(re)) {
    const i = m.index
    if (i > last) out.push({ kind: 'text', text: line.slice(last, i) })
    if (m[1] !== undefined) out.push({ kind: 'bold', text: m[1] })
    else
      out.push({
        kind: 'tag',
        model: m[2] ?? '',
        sources: (m[3] ?? '')
          .split(',')
          .map((x) => x.trim())
          .filter((x) => x !== ''),
      })
    last = i + m[0].length
  }
  if (last < line.length) out.push({ kind: 'text', text: line.slice(last) })
  return out
}

/** The blocks of an answer. */
export type Block =
  | { kind: 'heading'; text: string }
  | { kind: 'para'; line: string }
  | { kind: 'item'; line: string }
  | { kind: 'status'; text: string }
  | { kind: 'note'; text: string }

export function blocks(md: string): Block[] {
  const out: Block[] = []
  for (const raw of md.split('\n')) {
    const l = raw.trim()
    if (l === '') continue
    const head = /^\*\*(.+)\*\*$/.exec(l)
    if (head?.[1] !== undefined) out.push({ kind: 'heading', text: head[1] })
    else if (l.startsWith('- ')) out.push({ kind: 'item', line: l.slice(2) })
    else if (l.startsWith('> ')) out.push({ kind: 'note', text: l.slice(2) })
    else if (/^_.+_$/.test(l)) out.push({ kind: 'status', text: l.slice(1, -1) })
    else out.push({ kind: 'para', line: l })
  }
  return out
}

function Inline({ line }: { line: string }): ReactElement {
  return (
    <>
      {pieces(line).map((p, i) =>
        p.kind === 'text' ? (
          <span key={i}>{p.text}</span>
        ) : p.kind === 'bold' ? (
          <strong key={i}>{p.text}</strong>
        ) : (
          <span
            key={i}
            className={s.tag}
            title={p.sources.length > 0 ? `${p.model} · ${p.sources.join(', ')}` : p.model}
          >
            {p.model.toUpperCase()}
            {p.sources.length > 0
              ? ` · ${String(p.sources.length)} SOURCE${p.sources.length === 1 ? '' : 'S'}`
              : ''}
          </span>
        ),
      )}
    </>
  )
}

export function AnswerText({ md }: { md: string }): ReactElement {
  const items: ReactNode[] = []
  let list: ReactElement[] = []
  const flush = (key: number): void => {
    if (list.length > 0)
      items.push(
        <ul key={`l${String(key)}`} className={s.answerList}>
          {list}
        </ul>,
      )
    list = []
  }
  blocks(md).forEach((b, i) => {
    if (b.kind === 'item') {
      list.push(
        <li key={i}>
          <Inline line={b.line} />
        </li>,
      )
      return
    }
    flush(i)
    if (b.kind === 'heading')
      items.push(
        <h4 key={i} className={s.answerHead}>
          {b.text}
        </h4>,
      )
    else if (b.kind === 'status')
      items.push(
        <div key={i} className={s.answerStatus}>
          {b.text.toUpperCase()}
        </div>,
      )
    else if (b.kind === 'note')
      items.push(
        <p key={i} className={s.answerNote}>
          {b.text}
        </p>,
      )
    else
      items.push(
        <p key={i} className={s.answerPara}>
          <Inline line={b.line} />
        </p>,
      )
  })
  flush(-1)
  return <div className={s.answerText}>{items}</div>
}
