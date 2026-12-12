// Outliner mode (02 §5): the note as blocks. Enter makes a block of the same level, Tab / ⇧Tab
// indents, ⌘↑ / ⌘↓ moves with children, ⌘. folds, `((` searches blocks to refer to, `!((` embeds,
// ⌘⇧C copies the block's reference. Words are written after 2 s without a change, on leaving the
// block, or when the note closes (02 §5.2).
import { useEffect, useRef, useState, type KeyboardEvent, type ReactElement } from 'react'
import { outlineApi } from '../superset/api'
import { closeRef, dotOf, editedLabel, openRef, readable, refsIn, sealLine, visibleBlocks } from './model'
import { uiClock } from '../lib/uiClock'
import { useOutline } from './store'

/** How long "Sealed · …" stands under a block (its CSS fade lasts as long). */
const SEAL_SHOWN_MS = 3200
import s from './outline.module.css'

declare global {
  interface Window {
    __cortexOutline?: typeof useOutline
  }
}

interface Pop {
  block: string
  items: { id: string; text: string; note_title: string }[]
  at: number
}

function Refs({ text, inline }: { text: string; inline: boolean }): ReactElement | null {
  const refs = useOutline((st) => st.refs)
  const list = refsIn(text)
  useEffect(() => {
    for (const r of list) void useOutline.getState().loadRef(r.id)
  })
  if (list.length === 0) return null
  return (
    <>
      {list.map((r) => {
        const v = refs[r.id]
        if (v === undefined) return null
        if (v === null)
          return (
            <div key={`${r.id}${String(r.embed)}`} className={`${s.embed} ${s.missing}`}>
              ((block not found))
            </div>
          )
        const edited = v.edited === null ? '' : ` · ${v.edited}`
        return r.embed ? (
          <div key={`${r.id}e`} className={s.embed} aria-label={`Embedded block from ${v.note_title}`}>
            {v.text}
            <div className={s.meta}>
              {v.note_title}
              {edited}
              {v.current_version > 1 ? ` · v${String(v.current_version)}` : ''}
            </div>
          </div>
        ) : inline ? null : (
          <div key={`${r.id}r`} className={s.ref}>
            <span>↳ {v.text.length > 120 ? `${v.text.slice(0, 120)}…` : v.text}</span>
            <span className={s.meta}>
              {v.note_title}
              {edited}
            </span>
          </div>
        )
      })}
    </>
  )
}

function grow(el: HTMLTextAreaElement | null): void {
  if (el === null) return
  el.style.height = '0px'
  el.style.height = `${String(el.scrollHeight)}px`
}

export function OutlineEditor({ noteId }: { noteId: string }): ReactElement {
  const outline = useOutline((st) => st.outline)
  const drafts = useOutline((st) => st.drafts)
  const focus = useOutline((st) => st.focus)
  const refsMap = useOutline((st) => st.refs)
  const error = useOutline((st) => st.error)
  const sealedNow = useOutline((st) => st.sealed)
  const [pop, setPop] = useState<Pop | null>(null)
  const refs = useRef(new Map<string, HTMLTextAreaElement>())
  const asked = useRef(0)

  useEffect(() => {
    window.__cortexOutline = useOutline
    void useOutline.getState().load(noteId)
    return () => {
      void useOutline.getState().flush()
    }
  }, [noteId])

  useEffect(() => {
    if (focus === null) return
    const el = refs.current.get(focus)
    if (el !== undefined && document.activeElement !== el) {
      el.focus()
      el.selectionStart = el.value.length
    }
  }, [focus, outline])

  useEffect(() => {
    // closing the window commits what is still open
    const onHide = (): void => {
      void useOutline.getState().flush()
    }
    window.addEventListener('pagehide', onHide)
    return () => {
      window.removeEventListener('pagehide', onHide)
    }
  }, [])

  if (outline === null || outline.note_id !== noteId) {
    return <div className={s.hint}>{error ?? 'Opening the outline…'}</div>
  }
  const blocks = visibleBlocks(outline.blocks)
  const st = useOutline.getState()

  const typed = (id: string, text: string, caret: number): void => {
    st.type(id, text)
    const o = openRef(text, caret)
    const n = ++asked.current
    if (o === null) {
      setPop(null)
      return
    }
    void outlineApi
      .search(o.typed)
      .then((r) => {
        if (n !== asked.current) return
        setPop({ block: id, items: r.blocks.filter((b) => b.id !== id), at: 0 })
      })
      .catch(() => {
        setPop(null)
      })
  }

  const choose = (id: string, target: string): void => {
    const el = refs.current.get(id)
    if (el === undefined) return
    const r = closeRef(el.value, el.selectionStart, target)
    if (r === null) return
    st.type(id, r.text)
    setPop(null)
    requestAnimationFrame(() => {
      el.selectionStart = r.caret
      el.selectionEnd = r.caret
    })
  }

  const onKey = (id: string, e: KeyboardEvent<HTMLTextAreaElement>): void => {
    const text = e.currentTarget.value
    if (pop !== null && pop.block === id && pop.items.length > 0) {
      if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
        e.preventDefault()
        const d = e.key === 'ArrowDown' ? 1 : -1
        setPop({ ...pop, at: (pop.at + d + pop.items.length) % pop.items.length })
        return
      }
      if (e.key === 'Enter') {
        e.preventDefault()
        const it = pop.items[pop.at]
        if (it !== undefined) choose(id, it.id)
        return
      }
      if (e.key === 'Escape') {
        setPop(null)
        return
      }
    }
    if (e.key === 'Enter' && !e.shiftKey && !e.metaKey) {
      e.preventDefault()
      void st.enter(id)
    } else if (e.key === 'Tab') {
      e.preventDefault()
      void st.move(id, e.shiftKey ? 'outdent' : 'indent')
    } else if (e.metaKey && (e.key === 'ArrowUp' || e.key === 'ArrowDown')) {
      e.preventDefault()
      void st.move(id, e.key === 'ArrowUp' ? 'up' : 'down')
    } else if (e.metaKey && e.key === '.') {
      e.preventDefault()
      void st.fold(id)
    } else if (e.metaKey && e.shiftKey && (e.key === 'c' || e.key === 'C')) {
      e.preventDefault()
      void navigator.clipboard.writeText(`((${id}))`).catch(() => undefined)
    } else if (e.key === 'Backspace' && text === '' && blocks.length > 1) {
      e.preventDefault()
      void st.remove(id)
    }
  }

  return (
    <div className={s.outline} role="tree" aria-label={`Outline of ${outline.title}`}>
      {error !== null ? (
        <div className={s.error} role="alert">
          {error}
        </div>
      ) : null}
      {blocks.map((b) => {
        const text = drafts[b.id] ?? b.text
        const dirty = drafts[b.id] !== undefined && drafts[b.id]?.trim() !== b.text.trim()
        const dot = dotOf(b, dirty)
        return (
          <div
            key={b.id}
            className={s.row}
            style={{ marginLeft: `${String(b.depth * 16)}px` }}
            role="treeitem"
            aria-level={b.depth + 1}
            aria-expanded={b.has_children ? !b.collapsed : undefined}
            aria-selected={focus === b.id}
            data-block={b.id}
          >
            {/* the dot folds a block with children (⌘. does the same from the keyboard) */}
            {/* eslint-disable-next-line jsx-a11y/click-events-have-key-events, jsx-a11y/no-static-element-interactions */}
            <span
              className={s.dotCell}
              title={
                dot === 'referenced'
                  ? `Referenced by ${String(b.referenced_by)} block${b.referenced_by === 1 ? '' : 's'}`
                  : dot === 'sealed'
                    ? b.edited_at !== null && b.version > 1
                      ? `Sealed · ${editedLabel(b.edited_at)}`
                      : 'Sealed'
                    : 'Not written yet'
              }
              onClick={() => {
                if (b.has_children) void st.fold(b.id)
              }}
            >
              <span
                className={s.dot}
                data-state={dot}
                data-folded={b.collapsed && b.has_children ? 'true' : 'false'}
              />
            </span>
            <div>
              {focus !== b.id && refsIn(text).length > 0 ? (
                // not being written: the references read as words, never as raw ids
                <div
                  className={`${s.text} ${s.read}`}
                  role="button"
                  tabIndex={0}
                  aria-label={`Block ${b.id}`}
                  onClick={() => {
                    st.setFocus(b.id)
                  }}
                  onKeyDown={(e) => {
                    if (e.key === 'Enter') st.setFocus(b.id)
                  }}
                >
                  {readable(text, (id) =>
                    refsMap[id] === undefined ? undefined : (refsMap[id]?.text ?? null),
                  )}
                </div>
              ) : (
                <textarea
                  ref={(el) => {
                    if (el === null) refs.current.delete(b.id)
                    else {
                      refs.current.set(b.id, el)
                      grow(el)
                    }
                  }}
                  className={s.text}
                  rows={1}
                  value={text}
                  aria-label={`Block ${b.id}`}
                  placeholder={blocks.length === 1 ? 'Write, or type (( to refer to a block.' : undefined}
                  spellCheck
                  onFocus={() => {
                    st.setFocus(b.id)
                  }}
                  onChange={(e) => {
                    grow(e.currentTarget)
                    typed(b.id, e.currentTarget.value, e.currentTarget.selectionStart)
                  }}
                  onKeyDown={(e) => {
                    onKey(b.id, e)
                  }}
                  onBlur={() => {
                    asked.current++
                    setPop(null)
                    void st.leave(b.id)
                  }}
                />
              )}
              <Refs text={text} inline={focus !== b.id} />
              {((): ReactElement | null => {
                // the 2-s seal, visible: waiting while the words change, then the entry and the
                // version it made, fading after 3 s (keyed by version: every seal shows again)
                // a seal older than its 3 s fade is not shown again when the outline opens anew
                const just = sealedNow[b.id]
                const line = sealLine(
                  dirty,
                  just !== undefined && uiClock.now() - just.at < SEAL_SHOWN_MS ? just : undefined,
                )
                if (line === null) return null
                return (
                  <span
                    key={dirty ? 'open' : `sealed:${String(sealedNow[b.id]?.version ?? 0)}`}
                    className={s.sealLine}
                    data-state={dirty ? 'open' : 'sealed'}
                    role="status"
                  >
                    {line}
                  </span>
                )
              })()}
              {pop !== null && pop.block === b.id && pop.items.length > 0 ? (
                <div className={s.popover} role="listbox" aria-label="Refer to a block">
                  {pop.items.map((it, i) => (
                    <div
                      key={it.id}
                      role="option"
                      tabIndex={-1}
                      aria-selected={i === pop.at}
                      className={s.option}
                      onMouseDown={(e) => {
                        e.preventDefault()
                        choose(b.id, it.id)
                      }}
                    >
                      <span>{it.text.length > 80 ? `${it.text.slice(0, 80)}…` : it.text}</span>
                      <span className={s.optionNote}>{it.note_title}</span>
                    </div>
                  ))}
                </div>
              ) : null}
            </div>
          </div>
        )
      })}
      <div className={s.hint}>
        Enter new block · Tab indent · ⌘↑ ⌘↓ move · ⌘. fold · (( refer · !(( embed · ⌘ Shift C copy reference
      </div>
    </div>
  )
}
