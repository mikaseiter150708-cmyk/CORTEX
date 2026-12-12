// Settings → Models → Local engine (spec 22 §1): the segment `Built-in · Ollama`; under Built-in the
// model with its size, licence, version and measured speed, "Change model" (the catalogue's models
// this Mac may run), "Remove model" (asks first) and the quality line per task. Settings → About →
// Licenses shows the model's and the runtime's license (spec 22 test 16).
import { useCallback, useEffect, useState, type ReactElement } from 'react'
import { z } from 'zod'
import page from '../ledger/ledger.module.css'
import { ApiError, getJson, sendConfirmed, sendJson } from '../lib/api'
import {
  Builtin,
  NOT_APPLE_SILICON,
  TIER_MACS,
  TIER_UP,
  catalogueRows,
  downloadText,
  licenseRows,
  qualityRows,
  speedText,
  type Entry,
} from './builtin'
import s from './settings.module.css'
import x from './security.module.css'

const Ok = z.unknown()
const message = (e: unknown): string => (e instanceof ApiError ? e.message : 'Something went wrong.')

/** `GET /api/builtin`, again every 2 s while a download runs. */
export function useBuiltin(): { b: Builtin | null; error: string | null; reload: () => void } {
  const [b, setB] = useState<Builtin | null>(null)
  const [error, setError] = useState<string | null>(null)
  const [tick, setTick] = useState(0)
  const reload = useCallback(() => {
    setTick((t) => t + 1)
  }, [])
  useEffect(() => {
    let live = true
    getJson(Builtin, '/api/builtin')
      .then((v) => {
        if (live) {
          setB(v)
          setError(null)
        }
      })
      .catch((e: unknown) => {
        if (live) setError(message(e))
      })
    return () => {
      live = false
    }
  }, [tick])
  const running =
    b?.download !== null &&
    b?.download !== undefined &&
    ['queued', 'running', 'retry_wait'].includes(b.download.status)
  useEffect(() => {
    if (!running) return
    const t = window.setInterval(reload, 2000)
    return () => {
      window.clearInterval(t)
    }
  }, [running, reload])
  return { b, error, reload }
}

function ModelRow({
  e,
  tier,
  chosen,
  allowed,
  onDone,
}: {
  e: Entry
  tier: string
  chosen: boolean
  allowed: boolean
  onDone: (m: string | null) => void
}): ReactElement {
  const [busy, setBusy] = useState(false)
  const act = (f: () => Promise<unknown>): void => {
    setBusy(true)
    f()
      .then(() => {
        onDone(null)
      })
      .catch((x: unknown) => {
        onDone(message(x))
      })
      .finally(() => {
        setBusy(false)
      })
  }
  return (
    <tr data-state={chosen ? 'on' : allowed ? undefined : 'off'}>
      <td>
        {e.display} <span className={s.dim}>version {e.version}</span>
        {!allowed ? <span className={s.rowWhy}>Needs more memory than this Mac has.</span> : null}
      </td>
      <td>{tier}</td>
      <td>{e.size}</td>
      <td>
        <a className={s.link} href={e.license_url} target="_blank" rel="noreferrer">
          {e.license}
        </a>
      </td>
      <td className={s.state}>
        {chosen && e.installed ? (
          'in use'
        ) : !allowed ? (
          'too large'
        ) : e.installed ? (
          <button
            type="button"
            className={page.button}
            disabled={busy}
            onClick={() => {
              act(() => sendJson(Ok, '/api/builtin/model', { model: e.name }))
            }}
          >
            Use
          </button>
        ) : (
          <button
            type="button"
            className={page.button}
            disabled={busy}
            onClick={() => {
              act(() => sendConfirmed(Ok, '/api/builtin/download', { model: e.name }))
            }}
          >
            {e.partial_bytes > 0 ? 'Continue download' : 'Download'}
          </button>
        )}
      </td>
    </tr>
  )
}

export function BuiltinPart(): ReactElement {
  const { b, error, reload } = useBuiltin()
  const [problem, setProblem] = useState<string | null>(null)
  const [changing, setChanging] = useState(false)
  const [confirmRemove, setConfirmRemove] = useState(false)
  const engine = b?.engine ?? 'builtin'
  const chosen = b?.choices.find((e) => e.name === b.model) ?? null
  const done = (m: string | null): void => {
    setProblem(m)
    reload()
  }
  const setEngine = (v: 'builtin' | 'ollama'): void => {
    sendConfirmed(Ok, '/api/settings/memory.local_engine', { value: v }, 'PUT')
      .then(() => {
        done(null)
      })
      .catch((e: unknown) => {
        done(message(e))
      })
  }
  const call = (p: Promise<unknown>): void => {
    p.then(() => {
      done(null)
    }).catch((e: unknown) => {
      done(message(e))
    })
  }
  const dl = downloadText(b)
  const d = b?.download ?? null
  const tasks = qualityRows(b)
  const speed = speedText(b)
  const catalogue = catalogueRows(b)
  return (
    <section className={s.section} aria-label="Local engine">
      <div className={s.sectionHead}>
        <h2 className="label">Local engine</h2>
        <span className={s.note}>
          {b === null ? (error ?? 'reading…') : engine === 'builtin' ? 'Built-in' : 'Ollama'}
        </span>
      </div>
      {/* the house segment (08 §3.2): two halves of one control */}
      <div className={`${x.seg} ${s.engineSeg}`} role="radiogroup" aria-label="Local engine">
        {(['builtin', 'ollama'] as const).map((v) => (
          <button
            key={v}
            type="button"
            role="radio"
            aria-checked={engine === v}
            disabled={b === null || (v === 'builtin' && b.offer.offered === 'no')}
            onClick={() => {
              setEngine(v)
            }}
          >
            {v === 'builtin' ? 'Built-in' : 'Ollama'}
          </button>
        ))}
      </div>
      {b !== null && b.offer.offered === 'no' ? <p className={s.quiet}>{NOT_APPLE_SILICON}</p> : null}
      {b !== null && b.offer.offered === 'yes' && engine === 'builtin' ? (
        <div className={s.models}>
          {chosen !== null && chosen.installed ? (
            <dl className={s.props} aria-label="Built-in model">
              <dt>Model</dt>
              <dd>
                {chosen.display} <span className={s.dim}>version {chosen.version}</span>
              </dd>
              <dt>Size</dt>
              <dd>{chosen.size}</dd>
              <dt>License</dt>
              <dd>
                <a className={s.link} href={chosen.license_url} target="_blank" rel="noreferrer">
                  {chosen.license}
                </a>
              </dd>
              <dt>Speed</dt>
              <dd>{speed ?? 'not measured yet'}</dd>
            </dl>
          ) : (
            <p className={s.quiet}>
              No model on this Mac yet. Until one is downloaded, CORTEX sorts without AI.
            </p>
          )}
          {d !== null && dl !== null ? (
            <div className={s.download} aria-live="polite">
              <span className={s.downloadWord}>Download</span>
              <span
                className={s.track}
                role="progressbar"
                aria-valuemin={0}
                aria-valuemax={100}
                aria-valuenow={Math.round(d.progress * 100)}
                aria-label="Download of the built-in model"
              >
                <i className={s.fill} style={{ width: `${String(Math.round(d.progress * 1000) / 10)}%` }} />
              </span>
              <span className={s.downloadText}>{dl}</span>
              {d.status === 'running' || d.status === 'queued' || d.status === 'retry_wait' ? (
                <button
                  type="button"
                  className={page.button}
                  onClick={() => {
                    call(sendJson(Ok, '/api/builtin/download/pause', {}))
                  }}
                >
                  Pause
                </button>
              ) : d.status === 'paused' || d.status === 'failed' ? (
                <button
                  type="button"
                  className={page.button}
                  onClick={() => {
                    const name = b.model ?? (b.offer.offered === 'yes' ? b.offer.default : null)
                    if (name !== null) call(sendConfirmed(Ok, '/api/builtin/download', { model: name }))
                  }}
                >
                  {d.status === 'paused' ? 'Resume' : 'Try again'}
                </button>
              ) : null}
            </div>
          ) : null}
          {typeof tasks === 'string' ? (
            <p className={s.quiet}>{tasks}</p>
          ) : (
            <table className={`${s.table} ${s.wrapTable}`} aria-label="Quality per task">
              <colgroup>
                <col className={s.colWhat} />
                <col />
              </colgroup>
              <thead>
                <tr>
                  <th scope="col">Task</th>
                  <th scope="col">Runs on the built-in model</th>
                </tr>
              </thead>
              <tbody>
                {tasks.map((t) => (
                  <tr key={t.task} data-state={t.runs.startsWith('No-AI') ? 'off' : 'on'}>
                    <td>{t.task}</td>
                    <td>{t.runs}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          )}
          <div className={s.modelActions}>
            <button
              type="button"
              className={page.button}
              onClick={() => {
                setChanging((c) => !c)
              }}
            >
              Change model
            </button>
            {chosen !== null && chosen.installed ? (
              confirmRemove ? (
                <>
                  <span className={s.confirmText}>
                    Remove {chosen.display} and free {chosen.size}?
                  </span>
                  <button
                    type="button"
                    className={`${page.button} ${page.danger}`}
                    onClick={() => {
                      setConfirmRemove(false)
                      call(
                        sendJson(Ok, `/api/builtin/models/${encodeURIComponent(chosen.name)}`, {}, 'DELETE'),
                      )
                    }}
                  >
                    Remove
                  </button>
                  <button
                    type="button"
                    className={page.button}
                    onClick={() => {
                      setConfirmRemove(false)
                    }}
                  >
                    Keep
                  </button>
                </>
              ) : (
                <button
                  type="button"
                  className={page.button}
                  onClick={() => {
                    setConfirmRemove(true)
                  }}
                >
                  Remove model
                </button>
              )
            ) : null}
          </div>
          {changing ? (
            <>
              <table className={`${s.table} ${s.wrapTable}`} aria-label="The catalogue of built-in models">
                <colgroup>
                  <col />
                  <col className={s.colTier} />
                  <col className={s.colSize} />
                  <col className={s.colLicense} />
                  <col className={s.colAct} />
                </colgroup>
                <thead>
                  <tr>
                    <th scope="col">Model</th>
                    <th scope="col">For Macs with</th>
                    <th scope="col">Size</th>
                    <th scope="col">License</th>
                    <th scope="col" />
                  </tr>
                </thead>
                <tbody>
                  {catalogue.rows.map((r) =>
                    r.kind === 'model' ? (
                      <ModelRow
                        key={r.entry.name}
                        e={r.entry}
                        tier={TIER_UP[r.tier] ?? r.tier}
                        chosen={r.inUse}
                        allowed={r.allowed}
                        onDone={done}
                      />
                    ) : (
                      <tr
                        key={`${r.kind}-${r.tier}-${r.kind === 'not_offered' ? r.display : ''}`}
                        data-state="off"
                      >
                        <td>
                          {r.kind === 'not_offered' ? r.display : 'No model of its own'}
                          <span className={s.rowWhy}>{r.reason}</span>
                        </td>
                        <td>{TIER_MACS[r.tier] ?? r.tier}</td>
                        <td>–</td>
                        <td>–</td>
                        <td className={s.state}>{r.kind === 'not_offered' ? 'not offered' : 'none yet'}</td>
                      </tr>
                    ),
                  )}
                </tbody>
              </table>
              <p className={`${s.quiet} ${s.catalogueLine}`}>{catalogue.line}</p>
            </>
          ) : null}
        </div>
      ) : null}
      {problem !== null ? (
        <p className={s.failed} role="alert">
          {problem}
        </p>
      ) : null}
    </section>
  )
}

/** The built-in AI's licences alone (spec 22 test 16); Settings → About shows them with the app's own. */
export function BuiltinLicenses(): ReactElement {
  const { b, error } = useBuiltin()
  const rows = licenseRows(b)
  return (
    <section className={s.section} aria-label="Licenses">
      <div className={s.sectionHead}>
        <h2 className="label">Licenses</h2>
        <span className={s.note}>
          {b === null ? (error ?? 'reading…') : `${String(rows.length)} of the built-in AI`}
        </span>
      </div>
      <table className={`${s.table} ${s.wrapTable}`} aria-label="Licenses of the built-in AI">
        <colgroup>
          <col className={s.colWhat} />
          <col className={s.colState} />
          <col />
        </colgroup>
        <thead>
          <tr>
            <th scope="col">What</th>
            <th scope="col">License</th>
            <th scope="col">Notice</th>
          </tr>
        </thead>
        <tbody>
          {rows.map((r) => (
            <tr key={r.what}>
              <td>{r.what}</td>
              <td>
                <a className={s.link} href={r.url} target="_blank" rel="noreferrer">
                  {r.license}
                </a>
              </td>
              <td>{r.notice}</td>
            </tr>
          ))}
        </tbody>
      </table>
    </section>
  )
}
