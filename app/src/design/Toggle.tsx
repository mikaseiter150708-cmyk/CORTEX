// Square toggle (08 §3.3): box 20 × 10 with a 6 × 6 knob; the whole row is clickable; role="switch".
import type { ReactElement } from 'react'
import s from './toggle.module.css'

export function Toggle({
  label,
  checked,
  onChange,
  disabled,
  hint,
  bare,
}: {
  label: string
  checked: boolean
  onChange: (v: boolean) => void
  disabled?: boolean
  hint?: string
  /** only the switch: the label is its accessible name, not a word beside it (a row that names the
   *  thing already, e.g. an agent on the Set-Up screen) */
  bare?: boolean
}): ReactElement {
  return (
    <button
      type="button"
      role="switch"
      aria-checked={checked}
      aria-label={bare === true ? label : undefined}
      disabled={disabled}
      title={hint}
      className={`${s.row} ${bare === true ? s.bare : ''}`}
      onClick={() => {
        onChange(!checked)
      }}
    >
      {bare === true ? null : <span className={s.label}>{label}</span>}
      <span className={`${s.box} ${checked ? s.on : ''}`} aria-hidden="true">
        <i className={s.knob} />
      </span>
    </button>
  )
}
