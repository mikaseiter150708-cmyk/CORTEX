// The card a click on a region or a nerve of the anatomy pins (16 §2.5): which folder or source "flows"
// through it, with its count, under the anatomical name. It stays until the next click or Esc.
import { useEffect, type ReactElement } from 'react'
import { useViz } from '../vizStore'
import { useAnat, type RegionCard } from './anatStore'
import s from '../canvas.module.css'

/** The card's three lines (shared with the hover tooltip). */
export function RegionLines({ c }: { c: RegionCard }): ReactElement {
  return (
    <div className={s.tipRegion}>
      {c.anat !== '' ? <span className={s.tipAnat}>{c.anat}</span> : null}
      <strong className={s.tipFolder}>{c.label}</strong>
      <span className={s.tipCount}>
        {c.count.toLocaleString('en-US')} {c.unit}
      </span>
    </div>
  )
}

export function RegionPin(): ReactElement | null {
  const card = useAnat((st) => st.pinned)
  const form = useViz((st) => st.form)
  useEffect(() => {
    const onKey = (e: KeyboardEvent): void => {
      if (e.key === 'Escape') useAnat.getState().pin(null)
    }
    window.addEventListener('keydown', onKey)
    return () => {
      window.removeEventListener('keydown', onKey)
    }
  }, [])
  if (card === null || form !== 'anatomy') return null
  return (
    <div className={s.regionPin} role="status" aria-label="Region">
      <RegionLines c={card} />
      <button
        type="button"
        className={s.regionClose}
        aria-label="Close"
        onClick={() => {
          useAnat.getState().pin(null)
        }}
      >
        ×
      </button>
    </div>
  )
}
