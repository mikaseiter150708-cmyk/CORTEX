// Settings → Plugins (02 §10.1): install from a folder, read what a plugin asks for in plain words,
// say yes with Touch ID (the service asks the shell for it, D-069), switch it on and off, remove
// it (its storage goes, what it wrote stays), run its commands and see its views.
import { useCallback, useEffect, useState, type ReactElement } from 'react'
import { z } from 'zod'
import { ApiError, getJson, sendConfirmed, sendJson } from '../lib/api'
import page from '../ledger/ledger.module.css'
import set from '../settings/settings.module.css'
import { PluginList, stateLine, type Plugin } from './model'
import { PluginView } from './PluginView'
import s from './plugins.module.css'

const Any = z.unknown()
const RunDone = z.object({ result: z.object({ ok: z.boolean(), message: z.string().optional() }).loose() })

function message(e: unknown): string {
  return e instanceof ApiError ? e.message : 'That did not work.'
}

function PluginBlock({ p, changed }: { p: Plugin; changed: (note?: string) => void }): ReactElement {
  const id = encodeURIComponent(p.key)
  const act = (path: string, method = 'POST'): void => {
    void sendJson(Any, path, {}, method)
      .then(() => {
        changed()
      })
      .catch((e: unknown) => {
        changed(message(e))
      })
  }
  const reg = p.registered ?? null
  return (
    <div className={s.plugin} data-plugin={p.key}>
      <div className={s.head}>
        <span className={s.name}>{p.manifest.name}</span>
        <span className={s.meta}>
          {p.manifest.version} · {p.manifest.author ?? 'author not given'} · {p.key}
        </span>
        <span className={s.state} data-state={p.state}>
          {stateLine(p)}
        </span>
      </div>
      {p.manifest.description !== undefined && p.manifest.description !== null ? (
        <div className={set.quiet}>{p.manifest.description}</div>
      ) : null}
      <ul className={s.rights} aria-label={`Rights of ${p.manifest.name}`}>
        {p.rights.length === 0 ? <li>No rights: it can only show messages.</li> : null}
        {p.rights.map((r) => (
          <li key={r}>{r}</li>
        ))}
      </ul>
      <div className={s.actions}>
        {p.state === 'installed' ? (
          <button
            type="button"
            className={page.button}
            onClick={() => {
              // the yes to exactly these files; the service asks for Touch ID in the app
              void sendConfirmed(Any, `/api/plugins/${id}/grant`, { files_hash: p.files_hash })
                .then(() => {
                  changed()
                })
                .catch((e: unknown) => {
                  changed(message(e))
                })
            }}
          >
            Allow and switch on…
          </button>
        ) : p.state === 'enabled' ? (
          <button
            type="button"
            className={page.button}
            onClick={() => {
              act(`/api/plugins/${id}/disable`)
            }}
          >
            Switch off
          </button>
        ) : (
          <button
            type="button"
            className={page.button}
            onClick={() => {
              act(`/api/plugins/${id}/enable`)
            }}
          >
            Switch on
          </button>
        )}
        {(reg?.commands ?? []).map((c) => (
          <button
            key={c.id}
            type="button"
            className={page.button}
            onClick={() => {
              void sendJson(RunDone, `/api/plugins/${id}/commands/${encodeURIComponent(c.id)}`, {})
                .then((r) => {
                  changed(
                    r.result.ok ? `${c.title}: done` : (r.result.message ?? 'The plugin did not finish.'),
                  )
                })
                .catch((e: unknown) => {
                  changed(message(e))
                })
            }}
          >
            {c.title}
          </button>
        ))}
        <button
          type="button"
          className={page.button}
          onClick={() => {
            act(`/api/plugins/${id}`, 'DELETE')
          }}
        >
          Remove
        </button>
      </div>
      {(reg?.views ?? []).map((v) => (
        <PluginView key={v.id} title={`${p.manifest.name}: ${v.title}`} html={v.html} />
      ))}
      {(reg?.notices ?? []).length > 0 ? (
        <div className={s.notices}>
          {(reg?.notices ?? [])
            .slice(-3)
            .map((n) => (typeof n.text === 'string' ? n.text : ''))
            .filter((t) => t !== '')
            .join(' · ')}
        </div>
      ) : null}
    </div>
  )
}

export function PluginsPart(): ReactElement {
  const [list, setList] = useState<Plugin[] | null>(null)
  const [path, setPath] = useState('')
  const [note, setNote] = useState<string | null>(null)
  const load = useCallback((n?: string) => {
    setNote(n ?? null)
    void getJson(PluginList, '/api/plugins')
      .then((v) => {
        setList(v.plugins)
      })
      .catch((e: unknown) => {
        setNote(message(e))
        setList([])
      })
  }, [])
  useEffect(() => {
    let live = true
    void getJson(PluginList, '/api/plugins')
      .then((v) => {
        if (live) setList(v.plugins)
      })
      .catch((e: unknown) => {
        if (!live) return
        setNote(message(e))
        setList([])
      })
    return () => {
      live = false
    }
  }, [])
  return (
    <section className={set.section} aria-label="Plugins">
      <div className={set.sectionHead}>
        <h2 className="label">Plugins</h2>
        <span className={set.note}>
          {list === null ? 'reading…' : `${String(list.filter((p) => p.state === 'enabled').length)} on`}
        </span>
      </div>
      <p className={set.quiet}>
        Each plugin runs alone in a sandbox: no network and no files unless a right below allows it, at most
        64 MB. Everything it writes is dated and marked with its name. Nothing runs before your yes.
      </p>
      <div className={s.install}>
        <input
          className={s.path}
          value={path}
          placeholder="Folder with cortex-plugin.json"
          aria-label="Plugin folder"
          onChange={(e) => {
            setPath(e.target.value)
          }}
        />
        <button
          type="button"
          className={page.button}
          disabled={path.trim() === ''}
          onClick={() => {
            void sendJson(Any, '/api/plugins/install', { path: path.trim() })
              .then(() => {
                setPath('')
                load('Installed. Read what it asks for, then allow it.')
              })
              .catch((e: unknown) => {
                setNote(message(e))
              })
          }}
        >
          Install from folder
        </button>
      </div>
      {note !== null ? (
        <p className={set.quiet} role="status">
          {note}
        </p>
      ) : null}
      {list?.length === 0 ? <p className={set.quiet}>No plugins yet.</p> : null}
      {(list ?? []).map((p) => (
        <PluginBlock key={p.key} p={p} changed={load} />
      ))}
    </section>
  )
}
