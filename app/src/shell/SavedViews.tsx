// Saved views in the VIEW drawer (spec 16, test 22): the current camera under a name, per form; a click
// flies back to it, × deletes it.
import { useCallback, useEffect, useState, type ReactElement } from 'react'
import { deleteBookmark, listBookmarks, saveBookmark, type Bookmark } from '../lib/api'
import { useViz } from '../canvas/vizStore'
import { vizIndex } from '../canvas/vizIndex'
import { Icon } from '../design/icons'
import s from './shell.module.css'

export function SavedViews(): ReactElement {
  const form = useViz((st) => st.form)
  const [items, setItems] = useState<Bookmark[]>([])
  const [name, setName] = useState('')
  const [error, setError] = useState<string | null>(null)

  const reload = useCallback((): void => {
    listBookmarks(form)
      .then(setItems)
      .catch(() => {
        setItems([])
      })
  }, [form])
  useEffect(() => {
    reload()
  }, [reload])

  const save = (): void => {
    const e = vizIndex.engine
    const n = name.trim()
    if (e === null || n === '') return
    const c = e.camera.goalState
    saveBookmark(form, n, { ...c, roll: c.roll ?? 0 })
      .then(() => {
        setName('')
        setError(null)
        reload()
      })
      .catch(() => {
        setError('Could not save this view.')
      })
  }

  return (
    <div className={s.drawerSection}>
      <div className="label">Saved views</div>
      <div className={s.savedRow}>
        <input
          className={s.savedInput}
          placeholder="Name this view"
          aria-label="Name for the current view"
          value={name}
          maxLength={80}
          onChange={(ev) => {
            setName(ev.target.value)
          }}
          onKeyDown={(ev) => {
            if (ev.key === 'Enter') save()
          }}
        />
        <button className={s.savedButton} onClick={save} disabled={name.trim() === ''}>
          Save
        </button>
      </div>
      {error !== null ? <div className={s.savedError}>{error}</div> : null}
      {items.map((b) => (
        <div key={b.id} className={s.savedItem}>
          <button
            className={s.savedName}
            onClick={() => {
              vizIndex.engine?.camera.goTo({ ...b.camera, roll: b.camera.roll ?? 0 })
            }}
          >
            {b.name}
          </button>
          <button
            aria-label={`Delete view ${b.name}`}
            title="Delete"
            onClick={() => {
              void deleteBookmark(b.id).then(reload)
            }}
          >
            <Icon name="close" size={12} />
          </button>
        </div>
      ))}
    </div>
  )
}
