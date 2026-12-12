// A text with footnote markers `[n]` drawn as chips (15 B2: every statement with its footnote); a chip
// opens the evidence panel at the quoted words.
import type { ReactElement } from 'react'
import { footnotePlace, splitMarkers, type Footnote } from './model'
import { useNotebooks } from './store'
import s from './notebooks.module.css'

/** An answer with its footnote markers as chips. */
export function Cited({ text, footnotes }: { text: string; footnotes: readonly Footnote[] }): ReactElement {
  const openEvidence = useNotebooks((st) => st.openEvidence)
  const known = footnotes.map((f) => f.n)
  return (
    <>
      {splitMarkers(text, known).map((p, i) => {
        if ('text' in p) return <span key={String(i)}>{p.text}</span>
        const f = footnotes.find((x) => x.n === p.n)
        return (
          <button
            key={String(i)}
            type="button"
            className={s.chip}
            title={f === undefined ? undefined : `${f.quote} — ${footnotePlace(f)}`}
            aria-label={`Source ${String(p.n)}`}
            onClick={() => {
              if (f !== undefined) void openEvidence(f)
            }}
          >
            {p.n}
          </button>
        )
      })}
    </>
  )
}
