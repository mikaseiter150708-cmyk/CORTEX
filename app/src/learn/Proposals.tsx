// Card proposals made from the record (spec/15 A4): they wait in Review until the person decides —
// `A` accepts, `X` discards, `E` edits (J/K move). Each shows its evidence quote and source chip; a
// near-duplicate is offered as a merge with the card it repeats. Nothing here is due before it is accepted.
import { useEffect, useState, type ReactElement } from 'react'
import page from '../ledger/ledger.module.css'
import { learnApi, type Proposal } from './api'
import { chipText } from './cards'
import { useCards } from './cardsStore'
import s from './cards.module.css'

/** The same words, apart from spaces, case and the closing stop. */
function same(a: string, b: string | null): boolean {
  if (b === null) return false
  const n = (x: string): string =>
    x
      .replace(/\s+/g, ' ')
      .replace(/[.!?”"]+$/, '')
      .trim()
      .toLowerCase()
  return n(a) === n(b)
}

function strip(html: string): string {
  const d = document.createElement('div')
  d.innerHTML = html
  return d.textContent
}

function Item({ p, active }: { p: Proposal; active: boolean }): ReactElement {
  const [editing, setEditing] = useState(false)
  const [vals, setVals] = useState(p.fields)
  useEffect(() => {
    if (!active) return
    const onKey = (e: KeyboardEvent): void => {
      const t = e.target as HTMLElement | null
      if (editing || t?.tagName === 'INPUT' || t?.tagName === 'TEXTAREA' || e.metaKey || e.ctrlKey) return
      const k = e.key.toLowerCase()
      if (k === 'a') void useCards.getState().propose(p.id, p.duplicate_of !== null ? 'merge' : 'accept')
      else if (k === 'x') void useCards.getState().propose(p.id, 'reject')
      else if (k === 'e') setEditing(true)
      else return
      e.preventDefault()
    }
    window.addEventListener('keydown', onKey)
    return () => {
      window.removeEventListener('keydown', onKey)
    }
  }, [active, editing, p.id, p.duplicate_of])
  return (
    <li className={s.proposal} data-active={active || undefined}>
      <div className={s.propHead}>
        <span className="label">
          {p.note_type} · {p.deck}
        </span>
        {p.duplicate_of !== null ? (
          <span className={s.dup} title="Very close to a card you have">
            duplicate · {Math.floor((p.similarity ?? 0) * 100)} %
          </span>
        ) : null}
      </div>
      {editing ? (
        <div className={s.propEdit}>
          {vals.map((v, i) => (
            <textarea
              key={i}
              value={v}
              rows={2}
              aria-label={`Field ${String(i + 1)}`}
              onChange={(e) => {
                const n = [...vals]
                n[i] = e.target.value
                setVals(n)
              }}
            />
          ))}
          <div className={page.actions}>
            <button
              type="button"
              className={page.ghost}
              onClick={() => {
                setEditing(false)
              }}
            >
              Cancel
            </button>
            <button
              type="button"
              className={page.button}
              onClick={() => {
                void learnApi.editProposal(p.id, vals).then(() => {
                  setEditing(false)
                  void useCards.getState().loadProposals()
                })
              }}
            >
              Save
            </button>
          </div>
        </div>
      ) : (
        <>
          <p className={s.propFront}>{strip(p.front)}</p>
          {/* a cloze's back is its quote again: the sentence shows once, as the evidence (critic 8A L9) */}
          {same(strip(p.back), p.quote) ? null : <p className={s.propBack}>{strip(p.back)}</p>}
        </>
      )}
      {p.quote !== null ? <blockquote className={s.quote}>“{p.quote}”</blockquote> : null}
      {p.source !== null ? <span className={s.chipStatic}>{chipText(p.source)}</span> : null}
      <div className={page.actions}>
        <button
          type="button"
          className={page.button}
          onClick={() => {
            void useCards.getState().propose(p.id, p.duplicate_of !== null ? 'merge' : 'accept')
          }}
        >
          {p.duplicate_of !== null ? 'Merge' : 'Accept'} <kbd>A</kbd>
        </button>
        <button
          type="button"
          className={page.ghost}
          onClick={() => {
            setEditing(true)
          }}
        >
          Edit <kbd>E</kbd>
        </button>
        <button
          type="button"
          className={page.ghost}
          onClick={() => {
            void useCards.getState().propose(p.id, 'reject')
          }}
        >
          Discard <kbd>X</kbd>
        </button>
      </div>
    </li>
  )
}

/** The list of open proposals (Review page and Learn → Cards). Renders nothing when there are none. */
export function Proposals({
  title = true,
  keys = true,
}: {
  title?: boolean
  keys?: boolean
}): ReactElement | null {
  const list = useCards((st) => st.proposals)
  const [at, setAt] = useState(0)
  useEffect(() => {
    void useCards.getState().loadProposals()
  }, [])
  useEffect(() => {
    // in the Review page J and K belong to the Inbox; the mouse picks the proposal there
    if (!keys) return
    const onKey = (e: KeyboardEvent): void => {
      const t = e.target as HTMLElement | null
      if (t?.tagName === 'INPUT' || t?.tagName === 'TEXTAREA') return
      if (e.key === 'j') setAt((a) => Math.min(list.length - 1, a + 1))
      else if (e.key === 'k') setAt((a) => Math.max(0, a - 1))
    }
    window.addEventListener('keydown', onKey)
    return () => {
      window.removeEventListener('keydown', onKey)
    }
  }, [list.length, keys])
  if (list.length === 0) return null
  const active = Math.min(at, list.length - 1)
  return (
    <section className={s.proposals} aria-label="Card proposals">
      {title ? (
        <div className={s.propTitle}>
          <span className="label">Card proposals · {list.length}</span>
          <span className={s.muted}>Made from your record. Nothing is studied before you accept it.</span>
        </div>
      ) : null}
      <ul>
        {list.map((p, i) => (
          <Item key={`${p.id}:${p.fields.join('\u001f')}`} p={p} active={i === active} />
        ))}
      </ul>
    </section>
  )
}
