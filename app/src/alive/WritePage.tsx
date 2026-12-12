// The write editor (08 §5.14) as a page of zone C: title and text, `[[` suggests notes, `#`
// suggests tags, every save is a sealed version (HISTORY on the right), `⌘S` saves, `⌘↩` is Done.
// A note changed outside cortex is never overwritten without the person's word. The segment
// `Write | Outline` (`⌘⇧O`, 02 §5.1) edits the same note as blocks.
import { useEffect, useRef, useState, type KeyboardEvent, type ReactElement } from 'react'
import page from '../ledger/ledger.module.css'
import { useNav } from '../lib/nav'
import { OutlineEditor } from '../outline/OutlineEditor'
import { useOutline } from '../outline/store'
import { closeLink, noteMeta, openLink, saveStatus } from './model'
import { useWrite } from './store'
import s from './alive.module.css'

interface Pop {
  items: { id: string; title: string; origin: string; updated_at?: number | undefined }[]
  at: number
}

export function WritePage(): ReactElement {
  const note = useWrite((st) => st.note)
  const title = useWrite((st) => st.title)
  const body = useWrite((st) => st.body)
  const status = useWrite((st) => st.status)
  const savedAt = useWrite((st) => st.savedAt)
  const reason = useWrite((st) => st.reason)
  const theirs = useWrite((st) => st.theirs)
  const versions = useWrite((st) => st.versions)
  const [pop, setPop] = useState<Pop | null>(null)
  const area = useRef<HTMLTextAreaElement>(null)
  // only the answer to the newest question may open the popover
  const asked = useRef(0)

  useEffect(() => {
    // `#page=write&note=…` opens a given note instead of starting a new one
    const wanted = new URLSearchParams(window.location.hash.slice(1)).get('note')
    if (wanted === null && useWrite.getState().note === null) void useWrite.getState().create()
  }, [])
  useEffect(() => {
    if (note !== null) void useWrite.getState().loadVersions()
  }, [note?.id, note?.version, note])

  // the mode the note is edited in (02 §5.1): read with the note, switched with ⌘⇧O
  const outline = useOutline((st) => st.outline)
  const noteId = note?.id ?? null
  useEffect(() => {
    if (noteId !== null) void useOutline.getState().load(noteId)
  }, [noteId])
  const mode = outline !== null && outline.note_id === noteId ? outline.mode : 'document'
  const switchMode = async (to: 'document' | 'outline'): Promise<void> => {
    if (noteId === null || to === mode) return
    if (to === 'outline') await useWrite.getState().save()
    await useOutline.getState().setMode(noteId, to)
    if (to === 'document') await useWrite.getState().open(noteId)
  }
  useEffect(() => {
    const onKey = (e: globalThis.KeyboardEvent): void => {
      if (e.metaKey && e.shiftKey && (e.key === 'o' || e.key === 'O')) {
        e.preventDefault()
        void switchMode(mode === 'outline' ? 'document' : 'outline')
      }
    }
    window.addEventListener('keydown', onKey)
    return () => {
      window.removeEventListener('keydown', onKey)
    }
  })

  const afterType = (text: string, caret: number): void => {
    useWrite.getState().edit(title, text)
    const o = openLink(text, caret)
    const n = ++asked.current
    if (o === null) {
      setPop(null)
      return
    }
    void useWrite
      .getState()
      .suggest(o.typed, 'note')
      .then((r) => {
        if (n !== asked.current) return
        setPop({ items: (r.notes ?? []).filter((x) => x.id !== note?.id), at: 0 })
      })
  }

  const choose = (t: string): void => {
    const el = area.current
    if (el === null) return
    const r = closeLink(body, el.selectionStart, t)
    if (r === null) return
    useWrite.getState().edit(title, r.text)
    setPop(null)
    requestAnimationFrame(() => {
      el.selectionStart = r.caret
      el.selectionEnd = r.caret
      el.focus()
    })
  }

  const onKey = (e: KeyboardEvent<HTMLTextAreaElement>): void => {
    if (e.metaKey && e.key === 's') {
      e.preventDefault()
      void useWrite.getState().save()
      return
    }
    if (e.metaKey && e.key === 'Enter') {
      e.preventDefault()
      void useWrite
        .getState()
        .save()
        .then(() => {
          useNav.getState().setPage('brain')
        })
      return
    }
    if (pop === null || pop.items.length === 0) return
    if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
      e.preventDefault()
      const d = e.key === 'ArrowDown' ? 1 : -1
      setPop({ ...pop, at: (pop.at + d + pop.items.length) % pop.items.length })
    } else if (e.key === 'Enter') {
      e.preventDefault()
      const it = pop.items[pop.at]
      if (it !== undefined) choose(it.title)
    } else if (e.key === 'Escape') {
      setPop(null)
    }
  }

  return (
    <section className={page.page} aria-label="Write" data-page="write">
      <header className={s.editBar}>
        <span className={s.crumb}>
          {note?.folder ?? 'Notes'} / {title === '' ? 'Untitled' : title}
        </span>
        <span className={s.mono} aria-live="polite">
          {saveStatus(status, savedAt, reason)}
        </span>
        <div className={page.seg} role="tablist" aria-label="Edit as">
          {(['document', 'outline'] as const).map((m) => (
            <button
              key={m}
              type="button"
              role="tab"
              aria-selected={mode === m}
              disabled={note === null}
              title={m === 'outline' ? 'Edit as blocks (⌘⇧O)' : 'Edit as running text (⌘⇧O)'}
              onClick={() => {
                void switchMode(m)
              }}
            >
              {m === 'document' ? 'Write' : 'Outline'}
            </button>
          ))}
        </div>
        <button
          type="button"
          className={page.button}
          disabled={note === null}
          onClick={() => {
            void useWrite.getState().save()
          }}
        >
          Save
        </button>
        <button
          type="button"
          className={page.button}
          onClick={() => {
            void useWrite
              .getState()
              .save()
              .then(() => {
                useNav.getState().setPage('brain')
              })
          }}
        >
          Done
        </button>
      </header>
      {theirs !== null ? (
        <div className={s.banner} role="alert">
          <span>This note changed outside cortex.</span>
          <button
            type="button"
            className={page.ghost}
            onClick={() => {
              useWrite.getState().takeTheirs()
            }}
          >
            Show theirs
          </button>
          <button
            type="button"
            className={page.ghost}
            onClick={() => {
              void useWrite.getState().save(true)
            }}
          >
            Keep mine
          </button>
        </div>
      ) : null}
      <div className={s.editor}>
        <div className={s.column}>
          <input
            className={s.titleInput}
            aria-label="Title"
            placeholder="Untitled"
            value={title}
            onChange={(e) => {
              useWrite.getState().edit(e.target.value, body)
            }}
          />
          {mode === 'outline' && noteId !== null ? (
            <OutlineEditor noteId={noteId} />
          ) : (
            <textarea
              ref={area}
              className={s.text}
              aria-label="Text"
              placeholder="Write, or type [[ to link a note."
              value={body}
              onChange={(e) => {
                afterType(e.target.value, e.target.selectionStart)
              }}
              onKeyDown={onKey}
              onBlur={() => {
                asked.current++
                setPop(null)
              }}
              spellCheck
            />
          )}
          {pop !== null && pop.items.length > 0 ? (
            <div className={s.popover} role="listbox" aria-label="Link a note">
              {pop.items.map((n, i) => (
                <div
                  key={n.id}
                  role="option"
                  tabIndex={-1}
                  aria-selected={i === pop.at}
                  className={s.option}
                  onMouseDown={(e) => {
                    e.preventDefault()
                    choose(n.title)
                  }}
                >
                  <span className={s.optionTitle}>{n.title}</span>
                  <span className={s.optionMeta}>{noteMeta(n)}</span>
                </div>
              ))}
            </div>
          ) : null}
        </div>
        <aside className={s.history} aria-label="History">
          <div className="label">History</div>
          <ul className={s.rows}>
            {versions.map((v) => (
              <li key={v.version} className={s.version}>
                <span className={s.mono}>v{String(v.version)}</span>
                <span className={s.rowMeta}>
                  {v.author === 'human' ? 'You' : 'cortex'} · +{String(v.added)} −{String(v.removed)}
                  {v.ledger_seq === null ? '' : ` · #${String(v.ledger_seq)}`}
                </span>
              </li>
            ))}
          </ul>
        </aside>
      </div>
    </section>
  )
}
