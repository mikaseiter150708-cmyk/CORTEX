// The lens' SAVED TABLES and Export (08 §5.1 items 9–10), built on the table builder's parts: a saved
// view of the lens holds the form and its settings; a saved builder table opens Numbers. Exports go
// through the service into the record's `exports/` folder like the builder's.
import type { ReactElement } from 'react'
import { vizIndex } from '../canvas/vizIndex'
import { useViz } from '../canvas/vizStore'
import type { FormName } from '../canvas/workers/viz.worker'
import { useNav } from '../lib/nav'
import { Exports } from './Exports'
import { readView, type Saved, type ViewConfig } from './model'
import { SavedTables } from './SavedTables'
import { exportPicture, exportRows, useTables } from './store'

/** Open a saved table from the lens: a view in place, a builder table in Numbers. */
export function openFromLens(t: Saved): void {
  const v = readView(t.view_config)
  if (v === null) return
  if (v.kind === 'table') {
    useNav.getState().setPage('numbers')
    useTables.getState().open(t)
    return
  }
  const viz = useViz.getState()
  viz.setForm(v.form as FormName)
  if (v.spec !== undefined) viz.setSpec(v.spec)
  useTables.setState({ openId: t.id })
}

function currentView(): ViewConfig {
  const st = useViz.getState()
  return { kind: 'view', form: st.form, spec: { ...st.spec } }
}

export function LensSavedTables({ onExport }: { onExport: () => void }): ReactElement {
  return <SavedTables current={currentView} open={openFromLens} onExport={onExport} />
}

/** "Export counts" (the groups the form shows, as CSV) and "Export picture" (the canvas as PNG). */
export function LensExports({
  name,
  rows,
  menuSignal,
}: {
  name: string
  rows: () => string[][]
  menuSignal?: number
}): ReactElement {
  return (
    <Exports
      where="lens"
      menuSignal={menuSignal}
      counts={() => exportRows(name, rows())}
      picture={async () => {
        const b = await vizIndex.engine?.snapshot()
        if (b === null || b === undefined) throw new Error('The picture is not ready yet.')
        return exportPicture(name, 'png', b)
      }}
      kinds={['png']}
    />
  )
}
