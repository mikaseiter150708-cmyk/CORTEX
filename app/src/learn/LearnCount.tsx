// The number next to "Learn" in the sidebar (08 §4.3 table: "fällige Karten"): cards due today.
// Nothing due shows no number.
import { useEffect, type ReactElement } from 'react'
import { compactCount } from '../lib/format'
import { useNav } from '../lib/nav'
import shell from '../shell/shell.module.css'
import { useCards } from './cardsStore'

export function LearnCount(): ReactElement | null {
  const n = useCards((st) => st.decks?.due ?? 0)
  const page = useNav((st) => st.page)
  useEffect(() => {
    void useCards.getState().load()
  }, [page])
  if (n === 0) return null
  return (
    <span className={shell.count} title="Cards due today">
      {compactCount(n)}
    </span>
  )
}
