// The tab bar of the Lab (08 §5.11): Directions, the views of phase 6 — Council (13 §2) and Code
// (14 §1–2) — Notebooks (15 B), Studio (02 §6, 08 §5.22) and Research (02 §7, 08 §5.23), each of the
// last three its own page. Shared by every tab so the bar stays in one place.
import type { ReactElement } from 'react'
import page from '../ledger/ledger.module.css'
import { useNav, type Page } from '../lib/nav'
import { useLab, type LabTab } from './store'

type Tab = LabTab | 'Notebooks' | 'Studio' | 'Research'
const TABS: readonly Tab[] = ['Directions', 'Council', 'Code', 'Notebooks', 'Studio', 'Research']
const OWN: Partial<Record<Tab, Page>> = { Notebooks: 'notebooks', Studio: 'studio', Research: 'research' }

/** The tab bar of the Lab, shared by every tab and by the Notebooks, Studio and Research pages. */
export function LabTabs(): ReactElement {
  const tab = useLab((st) => st.tab)
  const current = useNav((st) => st.page)
  const onOwn = Object.values(OWN).includes(current)
  return (
    <div className={page.tabs}>
      <div className={page.seg} role="tablist" aria-label="Lab">
        {TABS.map((t) => {
          const own = OWN[t]
          return (
            <button
              key={t}
              type="button"
              role="tab"
              aria-selected={own !== undefined ? current === own : !onOwn && t === tab}
              onClick={() => {
                if (own !== undefined) {
                  useNav.getState().setPage(own)
                  return
                }
                useLab.getState().setTab(t as LabTab)
                useNav.getState().setPage('lab')
              }}
            >
              {t}
            </button>
          )
        })}
      </div>
    </div>
  )
}
