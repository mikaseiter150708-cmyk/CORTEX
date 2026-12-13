// Files → Sources: the Bring-in hub (08 §5.33, §5.39; 04 §13–§14). Three parts: what was found on
// this Mac, export requests for services without local data, and a path the person adds.
import { ActivitySources } from '../alive/LiveParts'
import { useEffect, useState, type ReactElement } from 'react'
import { subscribe } from '../lib/api'
import { claimedLabel } from '../ledger/model'
import page from '../ledger/ledger.module.css'
import {
  GROUPS,
  actionLabel,
  amount,
  buttons,
  kindLabel,
  rowsOf,
  shortPath,
  statusWord,
  waiting,
} from './model'
import type { ExportRequest, Service, Source } from './model'
import { useHub } from './store'
import s from './hub.module.css'

const WHOSE: readonly (readonly [string, string])[] = [
  ['mine', 'Mine'],
  ['mixed', 'Mixed'],
  ['others', 'Others’'],
]

/** "Locate…" (04 §13.2, a source whose place is gone): the new place of the same source; its
 *  entries stay. */
function Locate({ src, busy }: { src: Source; busy: boolean }): ReactElement {
  const [open, setOpen] = useState(false)
  const [path, setPath] = useState('')
  if (!open)
    return (
      <button
        type="button"
        className={page.button}
        disabled={busy}
        onClick={() => {
          setOpen(true)
        }}
      >
        Locate…
      </button>
    )
  return (
    <form
      className={s.add}
      onSubmit={(e) => {
        e.preventDefault()
        const p = path.trim()
        if (p === '') return
        void useHub
          .getState()
          .act(src.id, 'locate', { path: p })
          .then(() => {
            setOpen(false)
          })
      }}
    >
      <input
        className={s.path}
        aria-label={`New place of ${src.label}`}
        placeholder="/the/new/place"
        spellCheck={false}
        value={path}
        onChange={(e) => {
          setPath(e.target.value)
        }}
      />
      <button type="submit" className={page.button} disabled={busy || path.trim() === ''}>
        Use this place
      </button>
    </form>
  )
}

function Row({ src }: { src: Source }): ReactElement {
  const busy = useHub((st) => st.busy[src.id] === true)
  const failed = useHub((st) => st.rowError[src.id] ?? '')
  const { word, tone } = statusWord(src)
  const note = failed !== '' ? failed : (src.error ?? '')
  const acts = buttons(src)
  return (
    <li className={s.row} data-status={src.status}>
      <div className={s.name}>
        <span className={s.label}>{src.label}</span>
        <span className={`${s.state} ${s[tone]}`}>{word}</span>
      </div>
      <div className={s.facts}>
        <div className={s.amount}>{note !== '' ? <span className={s.danger}>{note}</span> : amount(src)}</div>
        <div className={s.where} title={src.path ?? undefined}>
          {shortPath(src.path, 96)}
        </div>
      </div>
      <div className={s.acts}>
        {src.actions.includes('whose') ? (
          <div className={s.whose} role="group" aria-label={`Whose words are in ${src.label}?`}>
            <span className={s.ask}>Whose words?</span>
            <div className={page.seg}>
              {WHOSE.map(([value, text]) => (
                <button
                  key={value}
                  type="button"
                  disabled={busy}
                  onClick={() => {
                    void useHub.getState().act(src.id, 'whose', { whose: value })
                  }}
                >
                  {text}
                </button>
              ))}
            </div>
          </div>
        ) : null}
        {src.actions.includes('locate') ? <Locate src={src} busy={busy} /> : null}
        {acts.map((a, i) => (
          <button
            key={a}
            type="button"
            className={i === 0 ? page.button : page.ghost}
            disabled={busy}
            onClick={() => {
              void useHub.getState().act(src.id, a)
            }}
          >
            {actionLabel(a, src.status)}
          </button>
        ))}
      </div>
    </li>
  )
}

function Found(): ReactElement {
  const data = useHub((st) => st.data)
  const loading = useHub((st) => st.loading)
  const error = useHub((st) => st.error)
  if (data === null)
    return (
      <p className={s.empty} role={error === null ? undefined : 'alert'}>
        {loading ? 'Loading…' : (error ?? '')}
        {error !== null ? (
          <button
            type="button"
            className={page.ghost}
            onClick={() => {
              void useHub.getState().load()
            }}
          >
            Retry
          </button>
        ) : null}
      </p>
    )
  const groups = GROUPS.map(([key, title]) => [title, rowsOf(data.sources, key)] as const).filter(
    ([, rows]) => rows.length > 0,
  )
  if (groups.length === 0)
    return <p className={s.empty}>No sources found. Drop a file or folder here, or add one below.</p>
  return (
    <>
      {groups.map(([title, rows]) => (
        <div key={title} className={s.group}>
          <div className={`label ${s.groupName}`}>{title}</div>
          <ul className={s.rows}>
            {rows.map((r) => (
              <Row key={r.id} src={r} />
            ))}
          </ul>
        </div>
      ))}
    </>
  )
}

function ServiceRow({ svc, open }: { svc: Service; open: ExportRequest | undefined }): ReactElement {
  const [steps, setSteps] = useState(false)
  return (
    <li className={s.row}>
      <div className={s.name}>
        <span className={s.label}>{svc.label}</span>
        {open !== undefined ? <span className={s.state}>WATCHING DOWNLOADS…</span> : null}
      </div>
      <div className={s.facts}>
        <div className={s.amount}>
          {open !== undefined
            ? `asked ${claimedLabel(open.requested_at)} · usually ${svc.typical_wait}`
            : `usually ${svc.typical_wait}`}
        </div>
        <div className={s.where}>{svc.file}</div>
      </div>
      <div className={s.acts}>
        <button
          type="button"
          className={page.ghost}
          aria-expanded={steps}
          onClick={() => {
            setSteps(!steps)
          }}
        >
          {steps ? 'Hide steps' : 'How it works'}
        </button>
        <a
          className={`${page.button} ${s.link}`}
          href={svc.url}
          target="_blank"
          rel="noreferrer"
          onClick={() => {
            if (open === undefined) void useHub.getState().request(svc.service)
          }}
        >
          Open export page
        </a>
        {open !== undefined ? (
          <button
            type="button"
            className={page.ghost}
            onClick={() => {
              void useHub.getState().cancelRequest(open.id)
            }}
          >
            Cancel request
          </button>
        ) : null}
      </div>
      {steps ? (
        <ol className={s.steps}>
          {svc.steps.map((t) => (
            <li key={t}>{t}</li>
          ))}
          <li>Leave the file in Downloads. CORTEX brings it in and tells you.</li>
        </ol>
      ) : null}
    </li>
  )
}

function Add(): ReactElement {
  const [path, setPath] = useState('')
  const busy = useHub((st) => st.addBusy)
  const error = useHub((st) => st.addError)
  const candidates = useHub((st) => st.candidates)
  const go = (kind?: string): void => {
    const p = path.trim()
    if (p === '') return
    void useHub
      .getState()
      .add(p, kind)
      .then((ok) => {
        if (ok) setPath('')
      })
  }
  return (
    <div className={s.add}>
      <input
        className={s.path}
        aria-label="Path of a file or folder"
        aria-invalid={error !== null}
        placeholder="/path/to/a file, a ZIP or a folder"
        spellCheck={false}
        value={path}
        onChange={(e) => {
          setPath(e.target.value)
          if (error !== null) useHub.getState().clearAdd()
        }}
        onKeyDown={(e) => {
          if (e.key === 'Enter') go()
        }}
      />
      <button
        type="button"
        className={page.button}
        disabled={busy || path.trim() === ''}
        onClick={() => {
          go()
        }}
      >
        Add
      </button>
      {error !== null ? (
        <p className={s.addNote} role="alert">
          {error}
          {candidates.map((k) => (
            <button
              key={k}
              type="button"
              className={page.ghost}
              onClick={() => {
                go(k)
              }}
            >
              {kindLabel(k)}
            </button>
          ))}
        </p>
      ) : (
        <p className={s.addNote}>Nothing is read until you say “Bring it in”.</p>
      )}
    </div>
  )
}

export function SourcesHead(): ReactElement {
  const data = useHub((st) => st.data)
  const scanning = useHub((st) => st.scanning)
  const live = data?.record_live
  return (
    <>
      <span className={page.lastVerify}>
        {data === null ? '' : waiting(data.sources)}
        {/* a development service's invented home is named in development builds only: the release
            window never shows a "demo places" tag (D-119) */}
        {import.meta.env.DEV && data?.places.invented === true ? ' · demo places' : ''}
      </span>
      <div className={page.actions}>
        <div className={s.liveSwitch} role="group" aria-label="Record live">
          <span className={s.ask}>Record live</span>
          <div className={page.seg}>
            {[false, true].map((on) => (
              <button
                key={String(on)}
                type="button"
                aria-pressed={live?.on === on}
                data-on={live?.on === on}
                disabled={live === undefined}
                onClick={() => {
                  if (live?.on !== on) void useHub.getState().setLive(on)
                }}
              >
                {on ? 'On' : 'Off'}
              </button>
            ))}
          </div>
        </div>
        <button
          type="button"
          className={page.button}
          disabled={scanning || data?.places.known === false}
          title={data?.places.known === false ? 'This service has no places to look at' : undefined}
          onClick={() => {
            void useHub.getState().scan()
          }}
        >
          {scanning ? 'Scanning…' : 'Scan again'}
        </button>
      </div>
    </>
  )
}

export function SourcesBody(): ReactElement {
  const services = useHub((st) => st.services)
  const requests = useHub((st) => st.requests)
  useEffect(() => {
    void useHub.getState().load()
    // the list follows the service: states, job ends, arriving exports
    let timer = 0
    const stop = subscribe((kind) => {
      if (kind === 'records.added' || kind === 'seal.block' || kind === 'stamp.confirmed') return
      window.clearTimeout(timer)
      timer = window.setTimeout(() => void useHub.getState().load(), kind === 'job.progress' ? 400 : 60)
    })
    return () => {
      window.clearTimeout(timer)
      stop()
    }
  }, [])
  return (
    <div className={s.body}>
      <section aria-label="Found on this Mac">
        <h2 className={`label ${s.section}`}>Found on this Mac</h2>
        <Found />
      </section>
      <section aria-label="Request an export">
        <h2 className={`label ${s.section}`}>Request an export</h2>
        <ul className={s.rows}>
          {services.map((svc) => (
            <ServiceRow
              key={svc.service}
              svc={svc}
              open={requests.find((r) => r.service === svc.service && r.status === 'waiting')}
            />
          ))}
        </ul>
      </section>
      <section aria-label="Activity">
        <h2 className={`label ${s.section}`}>Activity</h2>
        <ActivitySources />
      </section>
      <section aria-label="Add anything">
        <h2 className={`label ${s.section}`}>Add anything</h2>
        <Add />
      </section>
    </div>
  )
}
