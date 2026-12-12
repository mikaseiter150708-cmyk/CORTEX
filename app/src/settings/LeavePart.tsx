// Settings → What can leave this Mac (06 §6, 08 §5.31): one table, the service's own list
// (`GET /api/outbound`, D-100). The ways this page switches carry their switch in the row (turning
// one on asks for Touch ID in the app); the others name where they are switched.
import { useEffect, useState, type ReactElement } from 'react'
import { z } from 'zod'
import { ApiError, getJson, sendConfirmed } from '../lib/api'
import { headLine, lastText, Outbound, stateWord, type Way } from './leave'
import { Toggle } from '../design/Toggle'
import s from './settings.module.css'

/** Ways out switched right here: on/off settings of `/api/settings` (08 §5.31 "je mit Schalter"). */
const HERE = 'Settings → What can leave this Mac'
const SWITCH: Record<string, string> = {
  research_web: 'research.web',
  agent_fetch: 'reader.agent_fetch',
  studio_voice: 'studio.voice.external',
  carry_copy: 'carry.allow_copy',
}

function RowSwitch({ w, changed }: { w: Way; changed: () => void }): ReactElement | null {
  const [error, setError] = useState<string | null>(null)
  const key = SWITCH[w.id]
  if (key === undefined || w.where !== HERE) return null
  return (
    <div>
      <Toggle
        bare
        label={`${w.name}: ${w.state === 'on' ? 'on' : 'off'}`}
        checked={w.state === 'on'}
        hint="Turning it on asks for Touch ID"
        onChange={(v) => {
          setError(null)
          void sendConfirmed(z.unknown(), `/api/settings/${key}`, { value: v }, 'PUT')
            .then(changed)
            .catch((e: unknown) => {
              setError(e instanceof ApiError ? e.message : 'The setting could not be changed.')
            })
        }}
      />
      {error !== null ? (
        <p className={s.quiet} role="alert">
          {error}
        </p>
      ) : null}
    </div>
  )
}

export function LeavePart(): ReactElement {
  const [list, setList] = useState<Outbound | null>(null)
  const [failed, setFailed] = useState(false)
  const [round, setRound] = useState(0)
  useEffect(() => {
    let live = true
    getJson(Outbound, '/api/outbound')
      .then((o) => {
        if (live) {
          setList(o)
          setFailed(false)
        }
      })
      .catch(() => {
        if (live) setFailed(true)
      })
    return () => {
      live = false
    }
  }, [round])
  const again = (): void => {
    setRound((n) => n + 1)
  }
  return (
    <section className={s.section} aria-label="What can leave this Mac">
      <div className={s.sectionHead}>
        <h2 className="label">What can leave this Mac</h2>
        <span className={s.note}>{headLine(list)}</span>
      </div>
      <p className={s.quiet}>
        Every way out is off until you turn it on. Ollama counts as local only on 127.0.0.1. Sealed categories
        never leave, whatever is on.
      </p>
      {failed ? (
        <p className={s.quiet} role="alert">
          The list could not be read. Nothing is switched on by reading it.
        </p>
      ) : null}
      {list === null ? null : (
        <table className={`${s.table} ${s.wrapTable}`} aria-label="Ways out of this Mac">
          <colgroup>
            <col className={s.colWhat} />
            <col className={s.colState} />
            <col />
            <col className={s.colWhere} />
          </colgroup>
          <thead>
            <tr>
              <th scope="col">What</th>
              <th scope="col">State</th>
              <th scope="col">What goes, to whom</th>
              <th scope="col">Switched in</th>
            </tr>
          </thead>
          <tbody>
            {list.ways.map((w) => (
              <tr key={w.id} data-state={w.state} data-way={w.id}>
                <td>
                  {w.name}
                  <RowSwitch w={w} changed={again} />
                </td>
                <td className={s.mono}>{stateWord(w)}</td>
                <td>
                  <div>{w.sends}</div>
                  <div className={s.quiet}>→ {w.target}</div>
                </td>
                <td>
                  <div>{w.where}</div>
                  <div className={s.quiet}>{lastText(w)}</div>
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      )}
    </section>
  )
}
