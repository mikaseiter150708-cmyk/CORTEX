// Lab (08 §5.11) with the tabs of phase 6: Directions, Council (Constellation, Pipeline and the model
// router, 13 §2.1–2.2, §1.3: `Council.tsx`) and Code (Code Swarm and Agent Ops, 14 §1–2: `Code.tsx`).
// The views are drawn in SVG and DOM from the service's numbers; Motion Off draws them still (13
// test 20).
import type { ReactElement } from 'react'
import { DirectionsPage } from '../directions/DirectionsPage'
import page from '../ledger/ledger.module.css'
import { CodeTab } from './Code'
import { CouncilTab } from './Council'
import { LabTabs } from './LabTabs'
import { useLab } from './store'

/** Zone C for the Lab. */
export function LabPage(): ReactElement {
  const tab = useLab((st) => st.tab)
  if (tab === 'Directions') return <DirectionsPage />
  return (
    <section className={page.page} aria-label={`Lab, ${tab}`} data-page="lab" data-tab={tab.toLowerCase()}>
      <header className={page.head}>
        <div className={page.headText}>
          <div className="label">Lab / {tab}</div>
          <h1 className={page.title}>{tab === 'Council' ? 'Council' : 'Code Swarm and Agent Ops'}</h1>
        </div>
      </header>
      <LabTabs />
      {tab === 'Council' ? <CouncilTab /> : <CodeTab />}
    </section>
  )
}
