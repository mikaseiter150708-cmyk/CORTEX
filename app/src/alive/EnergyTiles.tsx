// Pulse tiles ENERGY_EST, WATER_EST, CO2_EST (12 §2, §3): only honest estimates, every number marked
// "≈ estimate"; a click shows the formula, the factors and their sources; without a sourced factor
// the tile says "no reliable estimate" and shows no number. Built to sit in the Pulse grid.
import { useEffect, useState, type ReactElement } from 'react'
import { coverage, tileSpeech, tileValue, type Energy, type Tile } from './model'
import { useEnergy } from './store'
import s from './alive.module.css'

/** Plain titles (D-062), never the key: "Energy", not ENERGY_EST. */
const TITLE: Record<string, string> = { ENERGY_EST: 'Energy', WATER_EST: 'Water', CO2_EST: 'CO₂' }

function One({ t, month, onOpen }: { t: Tile; month: Tile; onOpen: () => void }): ReactElement {
  return (
    <button type="button" className={s.tile} aria-label={tileSpeech(t)} onClick={onOpen}>
      <span className={s.tileTitle}>{TITLE[t.tile] ?? t.tile}</span>
      <span className={t.status === 'estimate' ? s.tileValue : s.tileNone}>{tileValue(t)}</span>
      {t.status === 'estimate' ? <span className={s.tileMark}>≈ estimate</span> : null}
      {t.compare ? <span className={s.tileSub}>{t.compare}</span> : null}
      <span className={s.tileSub}>Month: {tileValue(month)}</span>
      {coverage(t) === '' ? null : <span className={s.tileSub}>{coverage(t)}</span>}
    </button>
  )
}

function Sources({ e }: { e: Energy }): ReactElement {
  return (
    <div className={s.sources} role="region" aria-label="How these estimates are made">
      <p>{e.formula}</p>
      <ul>
        {e.factors.map((f) => (
          <li key={f.class}>
            <span className={s.mono}>{f.class}</span>:{' '}
            {f.wh.value === null
              ? 'no reliable estimate (no source)'
              : `${String(f.wh.value)} Wh per request — ${f.wh.source ?? ''}, ${f.wh.date ?? ''}`}
          </li>
        ))}
      </ul>
    </div>
  )
}

export function EnergyTiles(): ReactElement {
  const data = useEnergy((st) => st.data)
  const error = useEnergy((st) => st.error)
  const [open, setOpen] = useState(false)
  useEffect(() => {
    void useEnergy.getState().load()
  }, [])
  if (error !== null) return <p className={s.note}>Could not load the estimates. {error}</p>
  if (data === null) return <div className={s.loadingLine} role="progressbar" aria-label="Loading" />
  const toggle = (): void => {
    setOpen(!open)
  }
  return (
    <div>
      <div className={s.tiles}>
        <One t={data.today.energy} month={data.month.energy} onOpen={toggle} />
        <One t={data.today.water} month={data.month.water} onOpen={toggle} />
        <One t={data.today.co2} month={data.month.co2} onOpen={toggle} />
      </div>
      {open ? <Sources e={data} /> : null}
    </div>
  )
}
