// Navigator → Spaces (08 §5.6) as a page of zone C (§4.6): head with "New space", the tab bar of
// the Navigator (Spaces, Collections and Canvases are built), the table of spaces with the row of what is in no space,
// and the two questions of the spec (open a sensitive space to every AI, delete a space).
import { useEffect, useRef, useState, type KeyboardEvent, type ReactElement } from 'react'
import { Dropdown } from '../ledger/Dropdown'
import page from '../ledger/ledger.module.css'
import { Modal } from './Modal'
import { NavigatorTabs } from './NavigatorTabs'
import { ACCESS, accessLabel, allowText, cell, deleteText, moved, PALETTE_TOKENS, type Space } from './model'
import { useSpaces } from './store'
import s from './spaces.module.css'

// keys the particle canvas behind a page listens for on the window (as on the Files page)
const CANVAS_KEYS = new Set(['ArrowLeft', 'ArrowRight', 'ArrowUp', 'ArrowDown', '0', 'f', 'F', 't', 'T'])

/** A cell that is text until it is edited in place: Enter or leaving keeps, Esc puts the old text back. */
function InlineEdit({
  value,
  label,
  placeholder,
  maxLength,
  onCommit,
}: {
  value: string
  label: string
  placeholder?: string
  maxLength: number
  onCommit: (text: string) => void
}): ReactElement {
  // the text being typed; null while the cell only shows what the service has
  const [draft, setDraft] = useState<string | null>(null)
  const text = draft ?? value
  return (
    <input
      className={s.edit}
      aria-label={label}
      value={text}
      placeholder={placeholder}
      maxLength={maxLength}
      spellCheck={false}
      onFocus={() => {
        setDraft(value)
      }}
      onChange={(e) => {
        setDraft(e.target.value)
      }}
      onBlur={() => {
        if (draft !== null && draft.trim() !== value.trim()) onCommit(draft)
        setDraft(null)
      }}
      onKeyDown={(e) => {
        if (e.key === 'Enter') e.currentTarget.blur()
        else if (e.key === 'Escape') {
          // leave without keeping: the blur finds no draft
          e.stopPropagation()
          setDraft(null)
          const field = e.currentTarget
          window.setTimeout(() => {
            field.blur()
          }, 0)
        }
      }}
    />
  )
}

/** A small popover under its trigger that closes on a click elsewhere or Esc. */
function usePopover(): [boolean, (v: boolean) => void, React.RefObject<HTMLDivElement | null>] {
  const [open, setOpen] = useState(false)
  const root = useRef<HTMLDivElement>(null)
  useEffect(() => {
    if (!open) return undefined
    const away = (e: MouseEvent): void => {
      if (e.target instanceof Node && root.current?.contains(e.target) !== true) setOpen(false)
    }
    const esc = (e: globalThis.KeyboardEvent): void => {
      if (e.key === 'Escape') {
        e.stopPropagation()
        setOpen(false)
      }
    }
    document.addEventListener('mousedown', away)
    document.addEventListener('keydown', esc, true)
    return () => {
      document.removeEventListener('mousedown', away)
      document.removeEventListener('keydown', esc, true)
    }
  }, [open])
  return [open, setOpen, root]
}

function ColourCell({ space }: { space: Space }): ReactElement {
  const [open, setOpen, root] = usePopover()
  return (
    <div className={s.pop} ref={root}>
      <button
        type="button"
        className={s.dotButton}
        aria-label={`Colour of ${space.name}`}
        aria-haspopup="true"
        aria-expanded={open}
        title="Change colour"
        onClick={() => {
          setOpen(!open)
        }}
      >
        <i className={s.dot} style={{ background: space.color }} />
      </button>
      {open ? (
        <div className={s.palette} role="group" aria-label="Colours">
          {PALETTE_TOKENS.map((token, i) => (
            <button
              key={token}
              type="button"
              aria-label={`Colour ${String(i + 1)}`}
              onClick={(e) => {
                // the stored colour is the value the palette gives this token right now (08 §2.3.2)
                const hex = getComputedStyle(e.currentTarget).getPropertyValue(token).trim()
                setOpen(false)
                if (hex !== '') void useSpaces.getState().patch(space.id, { color: hex })
              }}
            >
              <i className={s.dot} style={{ background: `var(${token})` }} />
            </button>
          ))}
        </div>
      ) : null}
    </div>
  )
}

function MoreCell({ space, onDelete }: { space: Space; onDelete: () => void }): ReactElement {
  const [open, setOpen, root] = usePopover()
  return (
    <div className={`${s.pop} ${s.more}`} ref={root}>
      <button
        type="button"
        className={s.moreButton}
        aria-label={`More for ${space.name}`}
        aria-haspopup="menu"
        aria-expanded={open}
        onClick={() => {
          setOpen(!open)
        }}
      >
        ⋯
      </button>
      {open ? (
        <div className={s.menu} role="menu">
          <button
            type="button"
            role="menuitem"
            onClick={() => {
              setOpen(false)
              void useSpaces.getState().patch(space.id, { sealed: !space.sealed })
            }}
          >
            {space.sealed ? 'Unseal space' : 'Seal space'}
          </button>
          <button
            type="button"
            role="menuitem"
            className={s.menuDanger}
            onClick={() => {
              setOpen(false)
              onDelete()
            }}
          >
            Delete space…
          </button>
        </div>
      ) : null}
    </div>
  )
}

function Row({
  space,
  index,
  dropAt,
  onDrag,
  onDrop,
  onStep,
  onDelete,
}: {
  space: Space
  index: number
  dropAt: number | null
  onDrag: (from: number | null, over: number | null) => void
  onDrop: () => void
  onStep: (by: -1 | 1) => void
  onDelete: () => void
}): ReactElement {
  const failed = useSpaces((st) => st.rowError[space.id] ?? '')
  const onKey = (e: KeyboardEvent<HTMLDivElement>): void => {
    // ⌥↑ / ⌥↓ move the row (08 §5.6)
    if (e.altKey && (e.key === 'ArrowUp' || e.key === 'ArrowDown')) {
      e.preventDefault()
      onStep(e.key === 'ArrowUp' ? -1 : 1)
    }
  }
  return (
    // the row is a group of controls; the keys move it in the order
    <div
      className={`${s.row} ${dropAt === index ? s.insertBefore : ''}`}
      role="row"
      tabIndex={-1}
      data-space={space.id}
      onKeyDown={onKey}
      onDragOver={(e) => {
        e.preventDefault()
        const box = e.currentTarget.getBoundingClientRect()
        onDrag(null, e.clientY < box.top + box.height / 2 ? index : index + 1)
      }}
      onDrop={(e) => {
        e.preventDefault()
        onDrop()
      }}
    >
      <span
        className={s.grip}
        role="button"
        tabIndex={0}
        draggable
        aria-label={`Move ${space.name}. Press Option and an arrow key.`}
        title="Drag to reorder, or ⌥↑ / ⌥↓"
        onDragStart={(e) => {
          e.dataTransfer.effectAllowed = 'move'
          e.dataTransfer.setData('text/plain', space.id)
          onDrag(index, index)
        }}
        onDragEnd={() => {
          onDrag(null, null)
        }}
      >
        <i />
        <i />
        <i />
      </span>
      <ColourCell space={space} />
      <span className={s.nameCell} role="cell">
        <InlineEdit
          value={space.name}
          label={`Name of ${space.name}`}
          maxLength={60}
          onCommit={(name) => {
            if (name.trim() !== '') void useSpaces.getState().patch(space.id, { name })
          }}
        />
        {space.sealed ? <em className={s.badge}>Sealed</em> : null}
        {failed !== '' ? (
          <em className={s.failed} role="alert">
            {failed}
          </em>
        ) : null}
      </span>
      <span className={s.num} role="cell">
        {cell(space.notes)}
      </span>
      <span className={s.num} role="cell">
        {cell(space.records)}
      </span>
      <span role="cell" className={s.access}>
        <Dropdown
          text={accessLabel(space.ai_access)}
          label={`AI access of ${space.name}`}
          value={space.ai_access}
          options={ACCESS.map((o) => ({ value: o.value, label: o.label }))}
          onChange={(v) => {
            const to = ACCESS.find((o) => o.value === v)?.value
            if (to !== undefined && to !== space.ai_access)
              void useSpaces.getState().patch(space.id, { ai_access: to })
          }}
        />
      </span>
      <span className={s.descCell} role="cell">
        <InlineEdit
          value={space.description ?? ''}
          label={`Description of ${space.name}`}
          placeholder="What belongs here"
          maxLength={500}
          onCommit={(description) => {
            void useSpaces.getState().patch(space.id, { description })
          }}
        />
      </span>
      <MoreCell space={space} onDelete={onDelete} />
    </div>
  )
}

function NewRow({ onDone }: { onDone: () => void }): ReactElement {
  const [name, setName] = useState('')
  const [busy, setBusy] = useState(false)
  const failed = useSpaces((st) => st.rowError['new'] ?? '')
  const field = useRef<HTMLInputElement>(null)
  useEffect(() => {
    field.current?.focus()
    return () => {
      useSpaces.getState().clearError('new')
    }
  }, [])
  const make = (): void => {
    if (name.trim() === '' || busy) return
    setBusy(true)
    void useSpaces
      .getState()
      .create(name)
      .then((ok) => {
        setBusy(false)
        if (ok) onDone()
      })
  }
  return (
    <div className={`${s.row} ${s.newRow}`} role="row">
      <span />
      <i className={`${s.dot} ${s.dotHollow}`} />
      <span className={s.nameCell}>
        <input
          ref={field}
          className={`${s.edit} ${s.editOpen}`}
          aria-label="Name of the new space"
          placeholder="Name"
          maxLength={60}
          spellCheck={false}
          value={name}
          onChange={(e) => {
            setName(e.target.value)
          }}
          onKeyDown={(e) => {
            if (e.key === 'Enter') make()
            else if (e.key === 'Escape') {
              e.stopPropagation()
              onDone()
            }
          }}
        />
        {failed !== '' ? (
          <em className={s.failed} role="alert">
            {failed}
          </em>
        ) : null}
      </span>
      <span className={s.newActions}>
        <button type="button" className={page.ghost} disabled={busy || name.trim() === ''} onClick={make}>
          Add
        </button>
        <button type="button" className={page.ghost} onClick={onDone}>
          Cancel
        </button>
      </span>
    </div>
  )
}

export function SpacesPage(): ReactElement {
  const data = useSpaces((st) => st.data)
  const loading = useSpaces((st) => st.loading)
  const error = useSpaces((st) => st.error)
  const asking = useSpaces((st) => st.asking)
  // #new (tests, screenshots): the row for a new space stands open
  const [adding, setAdding] = useState(() => new URLSearchParams(window.location.hash.slice(1)).has('new'))
  const [deleting, setDeleting] = useState<string | null>(null)
  const [drag, setDrag] = useState<{ from: number; over: number } | null>(null)

  useEffect(() => {
    void useSpaces.getState().load()
  }, [])

  useEffect(() => {
    const guard = (e: globalThis.KeyboardEvent): void => {
      if (e.metaKey || e.ctrlKey) return
      if (CANVAS_KEYS.has(e.key) || (e.altKey && /^Digit[1-6]$/.test(e.code))) e.stopPropagation()
    }
    document.addEventListener('keydown', guard)
    return () => {
      document.removeEventListener('keydown', guard)
    }
  }, [])

  const spaces = data?.spaces ?? []
  const ids = spaces.map((x) => x.id)
  const asked = spaces.find((x) => x.id === asking) ?? null
  const doomed = spaces.find((x) => x.id === deleting) ?? null
  const empty = data !== null && spaces.length === 0 && !adding

  return (
    <section className={page.page} aria-label="Navigator, Spaces" data-page="navigator" data-tab="spaces">
      <header className={page.head}>
        <div className={page.headText}>
          <div className="label">Navigator / Spaces</div>
          <h1 className={page.title}>Spaces</h1>
        </div>
        <div className={page.actions}>
          <button
            type="button"
            className={page.button}
            disabled={data === null}
            onClick={() => {
              setAdding(true)
            }}
          >
            New space
          </button>
        </div>
      </header>
      <NavigatorTabs />
      <div className={s.body}>
        <div className={s.table} role="table" aria-label="Spaces" aria-busy={loading}>
          <div className={`${s.thead} label`} role="row">
            <span />
            <span />
            <span role="columnheader">Name</span>
            <span role="columnheader" className={s.num}>
              Notes
            </span>
            <span role="columnheader" className={s.num}>
              Records
            </span>
            <span role="columnheader">AI access</span>
            <span role="columnheader" className={s.descCell}>
              Description
            </span>
            <span />
          </div>
          {data === null && error === null ? <div className={page.loadingText}>Loading…</div> : null}
          {data === null && error !== null ? (
            <div className={page.notice} role="alert">
              Could not load. {error}
              <button
                type="button"
                className={page.linkButton}
                onClick={() => {
                  void useSpaces.getState().load()
                }}
              >
                Retry
              </button>
            </div>
          ) : null}
          {empty ? (
            <div className={page.emptyState}>
              <p>No spaces yet. Spaces appear as your record grows, or make one now.</p>
              <button
                type="button"
                className={page.button}
                onClick={() => {
                  setAdding(true)
                }}
              >
                New space
              </button>
            </div>
          ) : null}
          {spaces.map((sp, i) => (
            <Row
              key={sp.id}
              space={sp}
              index={i}
              dropAt={
                drag !== null && drag.over !== drag.from && drag.over !== drag.from + 1 ? drag.over : null
              }
              onDrag={(from, over) => {
                setDrag((d) => {
                  if (from !== null && over !== null) return { from, over }
                  if (over === null || d === null) return null
                  return { from: d.from, over }
                })
              }}
              onDrop={() => {
                if (drag !== null && drag.over !== drag.from && drag.over !== drag.from + 1)
                  void useSpaces.getState().reorder(moved(ids, drag.from, drag.over))
                setDrag(null)
              }}
              onStep={(by) => {
                const to = i + by
                if (to < 0 || to >= ids.length) return
                void useSpaces.getState().reorder(moved(ids, i, by < 0 ? to : to + 1))
              }}
              onDelete={() => {
                setDeleting(sp.id)
              }}
            />
          ))}
          {drag !== null && drag.over === spaces.length && drag.from !== spaces.length - 1 ? (
            <i className={s.insertLine} />
          ) : null}
          {adding ? (
            <NewRow
              onDone={() => {
                setAdding(false)
              }}
            />
          ) : null}
          {data !== null && !empty ? (
            <div className={`${s.row} ${s.unsorted}`} role="row">
              <span />
              <i className={`${s.dot} ${s.dotHollow}`} />
              <span className={s.nameCell} role="cell">
                Not in a space
              </span>
              <span className={s.num} role="cell">
                {cell(data.unsorted.notes)}
              </span>
              <span className={s.num} role="cell">
                {cell(data.unsorted.records)}
              </span>
              <span />
              <span className={s.descCell} />
              <span />
            </div>
          ) : null}
        </div>
        {data !== null && error !== null ? (
          <p className={s.failed} role="alert">
            {error}
          </p>
        ) : null}
        <p className={s.hint}>
          AI access decides what may be sent to an AI for this space. None: never. Local only: only models on
          this Mac. All: any AI you set up.
        </p>
      </div>
      {asked !== null ? (
        <Modal
          title={`Let any AI read ${asked.name}?`}
          onClose={() => {
            useSpaces.getState().setAsking(null)
          }}
          actions={
            <>
              <button
                type="button"
                className={page.button}
                data-default
                onClick={() => {
                  useSpaces.getState().setAsking(null)
                }}
              >
                Cancel
              </button>
              <button
                type="button"
                className={page.button}
                onClick={() => {
                  void useSpaces.getState().patch(asked.id, { ai_access: 'all', confirm: true })
                }}
              >
                Allow
              </button>
            </>
          }
        >
          <p className={page.modalText}>{allowText(asked.name, [])}</p>
        </Modal>
      ) : null}
      {doomed !== null ? (
        <Modal
          title="Delete space"
          onClose={() => {
            setDeleting(null)
          }}
          actions={
            <>
              <button
                type="button"
                className={page.button}
                data-default
                onClick={() => {
                  setDeleting(null)
                }}
              >
                Cancel
              </button>
              <button
                type="button"
                className={`${page.button} ${s.dangerButton}`}
                onClick={() => {
                  setDeleting(null)
                  void useSpaces.getState().remove(doomed.id)
                }}
              >
                Delete space
              </button>
            </>
          }
        >
          <p className={page.modalText}>{deleteText(doomed)}</p>
        </Modal>
      ) : null}
    </section>
  )
}
