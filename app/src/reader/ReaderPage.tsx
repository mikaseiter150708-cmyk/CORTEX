// Files → Reader (02 §8, 08 §5.24): the library on the left, the reading column (640 wide, body 13/20,
// hyphenation in the article's language) with highlights and margin notes beside their paragraph, and
// CONNECTED on the right: up to five of your own entries that match the paragraph in view. Mark words
// and press H (or "Highlight") to keep them; N on a highlight writes a note in the margin.
// Deep links: `#page=reader&item=<ent_…>`.
import { useEffect, useRef, useState, type ReactElement } from 'react'
import page from '../ledger/ledger.module.css'
import { day } from '../lib/format'
import { offsets, progressOf, runs, type Paragraph } from './model'
import { useReader } from './store'
import s from './reader.module.css'

declare global {
  interface Window {
    /** Film and screenshot hook (09 §12): the Reader's store. */
    __cortexReader?: typeof useReader
  }
}

/** The save field in the page head: an address loads the page once; other text is kept as it is. */
export function ReaderHead(): ReactElement {
  const [v, setV] = useState('')
  const saving = useReader((st) => st.saving)
  return (
    <form
      className={s.save}
      onSubmit={(e) => {
        e.preventDefault()
        void useReader
          .getState()
          .save(v)
          .then(() => {
            setV('')
          })
      }}
    >
      <input
        className={s.saveInput}
        value={v}
        placeholder="Save a page: paste its address, or paste text"
        aria-label="Save a page by its address, or text"
        onChange={(e) => {
          setV(e.target.value)
        }}
      />
      <button type="submit" className={page.button} disabled={saving || v.trim() === ''}>
        {saving ? 'Saving…' : 'Save'}
      </button>
    </form>
  )
}

/** The current selection inside one paragraph element, as character offsets. */
function selectionIn(): { paragraph: string; start: number; end: number } | null {
  const sel = window.getSelection()
  if (sel === null || sel.rangeCount === 0 || sel.isCollapsed) return null
  const r = sel.getRangeAt(0)
  const el = (
    r.commonAncestorContainer instanceof Element
      ? r.commonAncestorContainer
      : r.commonAncestorContainer.parentElement
  )?.closest<HTMLElement>('[data-rec]')
  if (el === null || el === undefined) return null
  const pre = document.createRange()
  pre.selectNodeContents(el)
  pre.setEnd(r.startContainer, r.startOffset)
  const o = offsets(pre.toString(), r.toString())
  const rec = el.dataset['rec']
  if (o === null || rec === undefined) return null
  return { paragraph: rec, ...o }
}

function ParagraphView({ p }: { p: Paragraph }): ReactElement {
  const active = useReader((st) => st.active)
  const noting = useReader((st) => st.noting)
  const [draft, setDraft] = useState('')
  const Tag = p.heading ? 'h2' : 'p'
  return (
    <div className={s.row} data-para={p.record_id}>
      <Tag className={p.heading ? s.heading : s.para} data-rec={p.record_id}>
        {runs(p.text, p.highlights).map((r, i) =>
          r.hl === null ? (
            <span key={String(i)}>{r.text}</span>
          ) : (
            <span
              key={String(i)}
              className={s.hl}
              data-active={active === r.hl}
              role="button"
              tabIndex={0}
              aria-label={`Highlight: ${r.text}. Press N for a margin note.`}
              onClick={() => {
                useReader.getState().setActive(r.hl)
              }}
              onKeyDown={(e) => {
                if (e.key === 'Enter') useReader.getState().setActive(r.hl)
              }}
              onFocus={() => {
                useReader.getState().setActive(r.hl)
              }}
            >
              {r.text}
            </span>
          ),
        )}
      </Tag>
      <div className={s.margin}>
        {p.highlights.flatMap((h) =>
          h.notes.map((n) => (
            <div key={n.record_id} className={s.note} data-active={active === h.id}>
              {n.text}
              <span className={s.noteDate}>{day(n.created_at)}</span>
            </div>
          )),
        )}
        {p.highlights.some((h) => h.id === noting) ? (
          <form
            className={s.noteForm}
            onSubmit={(e) => {
              e.preventDefault()
              if (noting !== null) void useReader.getState().note(noting, draft)
              setDraft('')
            }}
          >
            <textarea
              className={s.noteInput}
              value={draft}
              // the note field opens on N; it takes the keyboard at once
              // eslint-disable-next-line jsx-a11y/no-autofocus
              autoFocus
              aria-label="Margin note"
              placeholder="Your note in the margin"
              onChange={(e) => {
                setDraft(e.target.value)
              }}
              onKeyDown={(e) => {
                if (e.key === 'Escape') useReader.getState().startNote(null)
                if (e.key === 'Enter' && e.metaKey && noting !== null) {
                  e.preventDefault()
                  void useReader.getState().note(noting, draft)
                  setDraft('')
                }
              }}
            />
            <button type="submit" className={page.ghost}>
              Keep note
            </button>
          </form>
        ) : null}
      </div>
    </div>
  )
}

function Library(): ReactElement {
  const items = useReader((st) => st.items)
  const current = useReader((st) => st.article?.item.id ?? null)
  return (
    <aside className={s.library} aria-label="Library">
      <div className={s.colHead}>
        <span className="label">Library</span>
        <span className={s.count}>{String(items.length)}</span>
      </div>
      {items.length === 0 ? (
        <p className={s.quiet}>
          Nothing saved yet. Paste an address above; the page is loaded once, when you save it.
        </p>
      ) : null}
      <ul className={s.items}>
        {items.map((i) => (
          <li key={i.id} data-current={i.id === current}>
            <button
              type="button"
              onClick={() => {
                void useReader.getState().open(i.id)
              }}
            >
              <span className={s.itemTitle}>{i.title}</span>
              <span className={s.itemSub}>
                {i.site ?? (i.kind === 'pdf' ? 'PDF' : 'Text')} · {String(i.highlights)} highlights ·{' '}
                {day(i.saved_at)}
              </span>
              <span className={s.progress} aria-hidden="true">
                <span style={{ width: `${String(Math.round(i.progress * 100))}%` }} />
              </span>
            </button>
          </li>
        ))}
      </ul>
    </aside>
  )
}

function ConnectedPanel(): ReactElement {
  const inView = useReader((st) => st.inView)
  const list = useReader((st) => (st.inView === null ? undefined : st.connected[st.inView]))
  return (
    <aside className={s.connected} aria-label="Connected">
      <div className={s.colHead}>
        <span className="label">Connected</span>
        <span className={s.count}>{list === undefined ? '' : String(list.length)}</span>
      </div>
      {inView === null || list === undefined ? (
        <p className={s.quiet}>Your own entries that match the paragraph you read.</p>
      ) : list.length === 0 ? (
        <p className={s.quiet}>Nothing of yours matches this paragraph.</p>
      ) : (
        <ul className={s.conn}>
          {list.map((c) => (
            <li key={c.record_id}>
              <div className={s.connText}>{c.text}</div>
              <div className={s.connMeta}>
                {day(c.created_at)}
                {c.conversation !== null ? ` · ${c.conversation}` : ''}
              </div>
            </li>
          ))}
        </ul>
      )}
    </aside>
  )
}

export function ReaderBody(): ReactElement {
  const article = useReader((st) => st.article)
  const error = useReader((st) => st.error)
  const notice = useReader((st) => st.notice)
  const col = useRef<HTMLDivElement>(null)
  const timer = useRef(0)

  useEffect(() => {
    window.__cortexReader = useReader
    // Daily Review's last line stays there (critic 8A D1)
    useReader.setState({ notice: null })
    void useReader
      .getState()
      .load()
      .then(() => {
        const h = new URLSearchParams(window.location.hash.slice(1))
        const it = h.get('item')
        if (it !== null) void useReader.getState().open(it)
      })
    return () => {
      useReader.setState({ notice: null })
      delete window.__cortexReader
    }
  }, [])

  // H highlights the marked words, N writes a margin note on the highlight in focus
  useEffect(() => {
    const onKey = (e: KeyboardEvent): void => {
      if (e.metaKey || e.ctrlKey || e.altKey) return
      const t = e.target
      if (t instanceof HTMLInputElement || t instanceof HTMLTextAreaElement) return
      if (e.key === 'h' || e.key === 'H') {
        const sel = selectionIn()
        if (sel === null) return
        e.preventDefault()
        e.stopPropagation()
        window.getSelection()?.removeAllRanges()
        void useReader.getState().highlight(sel.paragraph, sel.start, sel.end)
      } else if (e.key === 'n' || e.key === 'N') {
        const a = useReader.getState().active
        if (a === null) return
        e.preventDefault()
        e.stopPropagation()
        useReader.getState().startNote(a)
      }
    }
    document.addEventListener('keydown', onKey, true)
    return () => {
      document.removeEventListener('keydown', onKey, true)
    }
  }, [])

  // the paragraph in view feeds CONNECTED; the reading position is kept (no ledger entry)
  const onScroll = (): void => {
    const el = col.current
    if (el === null) return
    const top = el.getBoundingClientRect().top + 24
    const rows = Array.from(el.querySelectorAll<HTMLElement>('[data-para]'))
    const i = rows.findIndex((r) => r.getBoundingClientRect().bottom > top)
    const p = rows[Math.max(0, i)]?.dataset['para']
    if (p !== undefined) void useReader.getState().see(p)
    window.clearTimeout(timer.current)
    const pr = progressOf(el.scrollTop, el.clientHeight, el.scrollHeight)
    timer.current = window.setTimeout(() => {
      void useReader.getState().progress(pr, Math.max(0, i))
    }, 800)
  }

  const articleId = article?.item.id ?? null
  useEffect(() => {
    const el = col.current
    const a = useReader.getState().article
    if (el === null || a === null || articleId === null) return
    el.scrollTop = 0
    const first = a.paragraphs.find((p) => !p.heading)
    if (first !== undefined) void useReader.getState().see(first.record_id)
  }, [articleId])

  return (
    <div className={s.body}>
      <Library />
      <div className={s.reading} ref={col} onScroll={onScroll}>
        {error !== null ? <div className={s.banner}>{error}</div> : null}
        {notice !== null ? <div className={s.banner}>{notice}</div> : null}
        {article === null ? (
          <p className={s.quiet}>Choose an article on the left.</p>
        ) : (
          <article className={s.article} lang="en" aria-label={article.item.title}>
            <header className={s.articleHead}>
              <h1 className={s.articleTitle}>{article.item.title}</h1>
              <div className={s.articleMeta}>
                {article.item.site ?? ''}
                {article.item.url !== null ? ` · ${article.item.url}` : ''} · saved{' '}
                {day(article.item.saved_at)} · {String(article.paragraphs.length)} paragraphs, each a quoted
                entry
              </div>
              <div className={s.toolbar}>
                <button
                  type="button"
                  className={page.ghost}
                  onMouseDown={(e) => {
                    e.preventDefault()
                  }}
                  onClick={() => {
                    const sel = selectionIn()
                    if (sel !== null) void useReader.getState().highlight(sel.paragraph, sel.start, sel.end)
                  }}
                >
                  Highlight <span className={s.key}>H</span>
                </button>
                <span className={s.hint}>
                  Mark words, then H. A highlight is sealed as yours; the words stay the author’s.
                </span>
              </div>
            </header>
            {article.paragraphs
              // the page's own first heading repeats the title above
              .filter((p, i) => !(i === 0 && p.heading && p.text === article.item.title))
              .map((p) => (
                <ParagraphView key={p.record_id} p={p} />
              ))}
          </article>
        )}
      </div>
      <ConnectedPanel />
    </div>
  )
}
