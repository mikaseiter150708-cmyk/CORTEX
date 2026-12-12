// SAVED TABLES (08 §5.1 item 9, §5.15): "None saved yet · export" when empty, "Name this table" + Save,
// saved views as rows (name, date, ⋯: Open, Rename, Duplicate, Delete). In the table builder a saved
// table holds the builder; in the lens it holds the view (form and its settings). Both lists are the
// same table `saved_tables`: opening a builder table from the lens goes to Numbers.
import { useEffect, useRef, useState, type ReactElement } from 'react'
import { day } from '../lib/format'
import { readView, type Saved, type ViewConfig } from './model'
import { useTables } from './store'
import shell from '../shell/shell.module.css'
import s from './tables.module.css'

function Row({ t, open, isOpen }: { t: Saved; open: (t: Saved) => void; isOpen: boolean }): ReactElement {
  const rename = useTables((st) => st.rename)
  const duplicate = useTables((st) => st.duplicate)
  const remove = useTables((st) => st.remove)
  const [menu, setMenu] = useState(false)
  const [editing, setEditing] = useState<string | null>(null)
  const ref = useRef<HTMLDivElement>(null)
  useEffect(() => {
    if (!menu) return undefined
    const close = (e: MouseEvent): void => {
      if (ref.current !== null && !ref.current.contains(e.target as Node)) setMenu(false)
    }
    window.addEventListener('mousedown', close)
    return () => {
      window.removeEventListener('mousedown', close)
    }
  }, [menu])
  const kind = readView(t.view_config)?.kind
  return (
    <div className={s.saved} ref={ref} data-open={isOpen ? '' : undefined}>
      {editing !== null ? (
        <input
          className={s.rename}
          aria-label={`New name for ${t.name}`}
          value={editing}
          maxLength={80}
          // the person asked to rename: the field is theirs at once
          // eslint-disable-next-line jsx-a11y/no-autofocus
          autoFocus
          onChange={(e) => {
            setEditing(e.target.value)
          }}
          onKeyDown={(e) => {
            if (e.key === 'Enter') e.currentTarget.blur()
            if (e.key === 'Escape') {
              e.stopPropagation()
              setEditing(null)
            }
          }}
          onBlur={() => {
            const n = editing.trim()
            setEditing(null)
            if (n !== '' && n !== t.name) void rename(t.id, n)
          }}
        />
      ) : (
        <button
          className={s.savedName}
          title={kind === 'view' ? `${t.name} (a view of the lens)` : t.name}
          onClick={() => {
            open(t)
          }}
        >
          {t.name}
        </button>
      )}
      <span className={s.savedDate}>{day(t.updated_at)}</span>
      <button
        className={s.more}
        aria-label={`More for ${t.name}`}
        aria-haspopup="menu"
        aria-expanded={menu}
        onClick={() => {
          setMenu(!menu)
        }}
      >
        ⋯
      </button>
      {menu ? (
        <div className={s.menu} role="menu">
          {(
            [
              [
                'Open',
                () => {
                  open(t)
                },
              ],
              [
                'Rename',
                () => {
                  setEditing(t.name)
                },
              ],
              [
                'Duplicate',
                () => {
                  void duplicate(t.id)
                },
              ],
              ['Delete', () => void remove(t.id)],
            ] as const
          ).map(([label, act]) => (
            <button
              key={label}
              role="menuitem"
              onClick={() => {
                setMenu(false)
                act()
              }}
            >
              {label}
            </button>
          ))}
        </div>
      ) : null}
    </div>
  )
}

export function SavedTables({
  current,
  open,
  onExport,
}: {
  /** The view to save; undefined = the table builder's state. */
  current?: () => ViewConfig
  open: (t: Saved) => void
  /** "export" in the empty line opens the export choices. */
  onExport: () => void
}): ReactElement {
  const saved = useTables((st) => st.saved)
  const error = useTables((st) => st.savedError)
  const openId = useTables((st) => st.openId)
  const load = useTables((st) => st.loadSaved)
  const save = useTables((st) => st.save)
  const [name, setName] = useState('')
  useEffect(() => {
    void load()
  }, [load])
  const doSave = (): void => {
    const n = name.trim()
    if (n === '') return
    void save(n, current?.()).then((ok) => {
      if (ok) setName('')
    })
  }
  return (
    <>
      {saved.length === 0 ? (
        <div className={shell.lensHint}>
          None saved yet ·{' '}
          <button className={shell.ghost} onClick={onExport}>
            export
          </button>
        </div>
      ) : null}
      <div className={shell.savedRow}>
        <input
          className={shell.savedInput}
          placeholder="Table name"
          aria-label="Name for this table"
          value={name}
          maxLength={80}
          onChange={(e) => {
            setName(e.target.value)
          }}
          onKeyDown={(e) => {
            if (e.key === 'Enter') doSave()
          }}
        />
        <button className={shell.savedButton} onClick={doSave} disabled={name.trim() === ''}>
          Save
        </button>
      </div>
      {error !== null ? <div className={shell.savedError}>{error}</div> : null}
      {saved.map((t) => (
        <Row key={t.id} t={t} open={open} isOpen={t.id === openId} />
      ))}
    </>
  )
}
