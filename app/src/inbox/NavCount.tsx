// The numbers next to "You" and "Review" in the sidebar (08 §4.3, §3.13): lessons not looked at
// yet and open Inbox cards. New things show in white with a small square; nothing shows no number.
import { useEffect, type ReactElement } from 'react'
import { compactCount } from '../lib/format'
import { useNav } from '../lib/nav'
import { useStore } from '../lib/store'
import shell from '../shell/shell.module.css'
import { useInbox } from './store'
import s from './inbox.module.css'

export function NavCount({ of }: { of: 'lessons' | 'inbox' }): ReactElement | null {
  const n = useInbox((st) => (of === 'lessons' ? st.counts?.lessons_new : st.counts?.inbox_open))
  const page = useNav((st) => st.page)
  // jobs that end may have learned a lesson or asked a question
  const jobs = useStore((st) => st.status?.jobs.length ?? 0)
  useEffect(() => {
    if (of === 'inbox') void useInbox.getState().loadCounts()
  }, [of, page, jobs])
  if (n === undefined || n === 0) return null
  return (
    <span
      className={`${shell.count} ${s.navNew}`}
      title={of === 'lessons' ? 'New lessons' : 'Open Inbox cards'}
    >
      {compactCount(n)}
    </span>
  )
}
