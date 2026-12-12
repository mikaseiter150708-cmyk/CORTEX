// Numbers → table builder (08 §5.15) as a page of zone C (§4.6): the panel where the lens stands, the
// table drawn on the plane beside it. Deep link for screenshots and films:
// `#page=numbers&across=month&down=project&form=heatmap` (`down=none` for a single row).
import { useEffect, type ReactElement } from 'react'
import { fromHash } from './model'
import { Panel } from './Panel'
import { Stage } from './Stage'
import { useTables } from './store'
import { TutorialPanel } from '../learn/LearnPage'
import { useTutorial } from '../learn/store'
import s from './tables.module.css'

export function TablesPage(): ReactElement {
  const tutorial = useTutorial((st) => st.on)
  useEffect(() => {
    const st = useTables.getState()
    const want = fromHash(window.location.hash)
    if (want !== null) {
      if (want.form !== null) st.setForm(want.form)
      st.setConfig(want.config)
    } else void st.count()
    void st.loadSaved()
  }, [])
  return (
    <section
      className={s.page}
      aria-label="Numbers, table builder"
      data-page="numbers"
      data-tutorial={tutorial || undefined}
    >
      {/* the tutorial's step list stays beside the builder (08 §5.17 step 2) */}
      <TutorialPanel where="numbers" />
      <Panel />
      <Stage />
    </section>
  )
}
