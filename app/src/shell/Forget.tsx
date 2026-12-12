// "Forget…" at the end of the inspector (08 §3.x destructive action, 06 §6.14): the list of what goes
// first (a dry run, nothing changes), then "Forget with Touch ID". The service destroys the entry and
// all its versions; the ledger keeps a tombstone and stays verifiable. Touch ID is asked by the app's
// shell (`sendConfirmed`): the service names the sentence.
import { useState, type ReactElement } from 'react'
import { z } from 'zod'
import { ApiError, sendConfirmed, sendJson } from '../lib/api'
import { useStore } from '../lib/store'
import s from './shell.module.css'

const Effects = z
  .object({
    record: z.string(),
    versions: z.array(z.tuple([z.string(), z.number()])),
    chunks: z.number(),
    embeddings: z.number(),
    notes: z.number(),
    derived_only_evidence: z.number(),
    derived_citing: z.number(),
    files: z.number(),
  })
  .loose()
const Answer = z.object({ forgotten: z.boolean(), effects: Effects }).loose()
type Effects = z.infer<typeof Effects>

/** The lines of the effects list (the person reads them before deciding). */
export function effectLines(e: Effects): string[] {
  const n = (k: number, one: string, many: string): string => `${String(k)} ${k === 1 ? one : many}`
  const out = [
    `${n(e.versions.length, 'version', 'versions')} of this entry`,
    `${n(e.chunks, 'chunk', 'chunks')} and ${n(e.embeddings, 'vector', 'vectors')}`,
  ]
  if (e.notes > 0) out.push(`${n(e.notes, 'note is', 'notes are')} written again without it`)
  if (e.derived_only_evidence > 0)
    out.push(
      `${n(e.derived_only_evidence, 'lesson or fact loses', 'lessons and facts lose')} its only evidence`,
    )
  if (e.files > 0) out.push(n(e.files, 'kept file', 'kept files'))
  return out
}

export function ForgetEntry({ id }: { id: string }): ReactElement {
  const [effects, setEffects] = useState<Effects | null>(null)
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState<string | null>(null)
  const ask = async (): Promise<void> => {
    setBusy(true)
    setError(null)
    try {
      setEffects((await sendJson(Answer, '/api/forget', { id })).effects)
    } catch (e) {
      setError(e instanceof ApiError ? e.message : 'The effects could not be listed.')
    }
    setBusy(false)
  }
  const forget = async (): Promise<void> => {
    setBusy(true)
    setError(null)
    try {
      await sendConfirmed(Answer, '/api/forget', { id, confirm: true })
      void useStore.getState().select(null)
    } catch (e) {
      setError(e instanceof ApiError ? e.message : 'The entry was not forgotten.')
    }
    setBusy(false)
  }
  if (effects === null) {
    return (
      <div className={s.forget}>
        <button className={s.forgetButton} disabled={busy} onClick={() => void ask()}>
          Forget…
        </button>
        {error !== null ? <p className={s.forgetError}>{error}</p> : null}
      </div>
    )
  }
  return (
    <div className={s.forget} role="group" aria-label="Forget this entry">
      <p className={s.proofHelp}>Forgetting removes for good:</p>
      <ul className={s.forgetList}>
        {effectLines(effects).map((l) => (
          <li key={l}>{l}</li>
        ))}
      </ul>
      <p className={s.proofHelp}>
        The ledger keeps a dated tombstone, so the chain stays verifiable. This cannot be undone.
      </p>
      <div className={s.forgetRow}>
        <button
          className={s.ghost}
          disabled={busy}
          onClick={() => {
            setEffects(null)
          }}
        >
          Cancel
        </button>
        <button className={s.forgetButton} disabled={busy} onClick={() => void forget()}>
          Forget with Touch ID
        </button>
      </div>
      {error !== null ? <p className={s.forgetError}>{error}</p> : null}
    </div>
  )
}
