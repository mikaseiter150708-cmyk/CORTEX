// The tab bar of the Navigator (08 §5.3): Folders · Spaces · Collections · Canvases. Folders arrive
// in a later phase; Spaces (08 §5.6), Collections (02 §4, 08 §5.21) and Canvases (02 §3, 08 §5.20)
// are built. Shared by the three pages so the bar stays in one place.
import type { ReactElement } from 'react'
import page from '../ledger/ledger.module.css'
import { useNav, type NavTab } from '../lib/nav'

const TABS: readonly { label: string; tab: NavTab | null }[] = [
  { label: 'Folders', tab: null },
  { label: 'Spaces', tab: 'spaces' },
  { label: 'Collections', tab: 'collections' },
  { label: 'Canvases', tab: 'canvases' },
]

export function NavigatorTabs(): ReactElement {
  const navTab = useNav((st) => st.navTab)
  return (
    <div className={page.tabs}>
      <div className={page.seg} role="tablist" aria-label="Navigator">
        {TABS.map((t) => (
          <button
            key={t.label}
            type="button"
            role="tab"
            aria-selected={t.tab === navTab}
            disabled={t.tab === null}
            title={t.tab === null ? `${t.label} arrive in a later phase` : undefined}
            onClick={() => {
              if (t.tab !== null) useNav.getState().setNavTab(t.tab)
            }}
          >
            {t.label}
          </button>
        ))}
      </div>
    </div>
  )
}
