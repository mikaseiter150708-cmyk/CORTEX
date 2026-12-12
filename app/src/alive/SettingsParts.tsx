// Settings → Memory proxy (07 §6.7) and Settings → Memory (05 §15, §20): the apps that get memory
// through the local proxy, each with its switches and its address; the nightly consolidation and the
// evaluation runs. Every switch goes to the service; its answer is what is shown.
import { useEffect, useState, type ReactElement } from 'react'
import { z } from 'zod'
import { create } from 'zustand'
import { whenRecordOpen } from '../boot/flow'
import page from '../ledger/ledger.module.css'
import { ApiError, getJson, sendConfirmed, sendJson } from '../lib/api'
import { why } from './store'
import s from './alive.module.css'

const App = z.object({
  slug: z.string(),
  name: z.string(),
  upstream_kind: z.string(),
  upstream_base: z.string(),
  enabled: z.boolean(),
  inject: z.boolean(),
  store: z.boolean(),
  budget_tokens: z.number(),
  requests_today: z.number(),
  injected_today: z.number(),
})
const Apps = z.object({
  enabled: z.boolean(),
  listening: z.boolean().optional(),
  port: z.number(),
  apps: z.array(App),
})
type Apps = z.infer<typeof Apps>
const Added = z.object({ slug: z.string(), base_url: z.string(), note: z.string() })

/** "Cursor read from CORTEX 41 times today" (07 §6.7). */
export function readLine(name: string, n: number): string {
  if (n === 0) return `${name} has not read from CORTEX today`
  return `${name} read from CORTEX ${String(n)} ${n === 1 ? 'time' : 'times'} today`
}

interface ProxyState {
  data: Apps | null
  error: string | null
  load: () => Promise<void>
  set: (slug: string, body: Record<string, boolean>) => Promise<void>
  /** the proxy itself on or off, at once (no restart) */
  power: (on: boolean) => Promise<void>
}

const useProxy = create<ProxyState>((set, get) => ({
  data: null,
  error: null,
  load: async () => {
    await whenRecordOpen()
    try {
      set({ data: await getJson(Apps, '/api/proxy/apps'), error: null })
    } catch (e) {
      set({ error: why(e) })
    }
  },
  power: async (on) => {
    try {
      await sendJson(z.unknown(), '/api/proxy/switch', { on })
      await get().load()
    } catch (e) {
      set({ error: why(e) })
    }
  },
  set: async (slug, body) => {
    try {
      await sendConfirmed(z.unknown(), `/api/proxy/apps/${encodeURIComponent(slug)}`, body)
      await get().load()
    } catch (e) {
      set({ error: why(e) })
    }
  },
}))

export function ProxyPart(): ReactElement {
  const data = useProxy((st) => st.data)
  const error = useProxy((st) => st.error)
  const [name, setName] = useState('')
  const [kind, setKind] = useState('anthropic')
  const [base, setBase] = useState('')
  const [added, setAdded] = useState<z.infer<typeof Added> | null>(null)
  const load = useProxy((st) => st.load)
  const set = useProxy((st) => st.set)
  const setError = (e: string): void => {
    useProxy.setState({ error: e })
  }
  useEffect(() => {
    void useProxy.getState().load()
  }, [])
  return (
    <div>
      <h2 className="label">Memory proxy</h2>
      <p className={s.note}>
        A local address that gives any app with a changeable base URL your memory, without code. It is off by
        default; the provider still receives the conversation, and CORTEX adds passages from your record to
        it.
      </p>
      {error !== null ? (
        <p className={s.note} role="alert">
          {error}
        </p>
      ) : null}
      {data === null ? null : (
        <>
          <div className={s.proxySwitch}>
            <div className={page.seg} role="group" aria-label="Memory proxy on or off">
              {[false, true].map((on) => (
                <button
                  key={String(on)}
                  type="button"
                  aria-pressed={data.enabled === on}
                  onClick={() => {
                    if (data.enabled !== on) void useProxy.getState().power(on)
                  }}
                >
                  {on ? 'On' : 'Off'}
                </button>
              ))}
            </div>
            <span className={s.mono}>
              {data.enabled
                ? data.listening === false
                  ? `On, but 127.0.0.1:${String(data.port)} is taken by another program`
                  : `Listening on 127.0.0.1:${String(data.port)} · only this Mac can reach it`
                : 'Off · no app gets memory through it'}
            </span>
          </div>
          <ul className={s.rows}>
            {data.apps.map((a) => (
              <li key={a.slug} className={s.look}>
                <div className={s.lookHead}>
                  <span className={s.lookTopic}>{a.name}</span>
                  <span className={s.rowMeta}>
                    {a.upstream_kind} · {a.upstream_base}
                  </span>
                </div>
                <p className={s.note}>{readLine(a.name, a.injected_today)}</p>
                <div className={s.acts}>
                  {(['enabled', 'inject', 'store'] as const).map((k) => (
                    <button
                      key={k}
                      type="button"
                      className={page.button}
                      aria-pressed={a[k]}
                      onClick={() => {
                        void set(a.slug, { [k]: !a[k] })
                      }}
                    >
                      {k === 'enabled' ? 'On' : k === 'inject' ? 'Add memory' : 'Save turns'}:{' '}
                      {a[k] ? 'yes' : 'no'}
                    </button>
                  ))}
                </div>
              </li>
            ))}
          </ul>
        </>
      )}
      <form
        className={s.addApp}
        onSubmit={(e) => {
          e.preventDefault()
          setAdded(null)
          const body: Record<string, string> = { name, upstream_kind: kind }
          if (base.trim() !== '') body['upstream_base'] = base.trim()
          void sendConfirmed(Added, '/api/proxy/apps', body)
            .then(async (r) => {
              setAdded(r)
              setName('')
              setBase('')
              await load()
            })
            .catch((err: unknown) => {
              setError(err instanceof ApiError ? err.message : why(err))
            })
        }}
      >
        <input
          aria-label="App name"
          placeholder="App name, e.g. Cursor"
          value={name}
          onChange={(e) => {
            setName(e.target.value)
          }}
        />
        <select
          aria-label="Provider"
          value={kind}
          onChange={(e) => {
            setKind(e.target.value)
          }}
        >
          <option value="anthropic">Anthropic</option>
          <option value="openai">OpenAI</option>
          <option value="openai_compatible">OpenAI-compatible</option>
        </select>
        <input
          aria-label="Base URL of the provider"
          placeholder={kind === 'openai_compatible' ? 'http://127.0.0.1:11434/v1' : 'default'}
          value={base}
          onChange={(e) => {
            setBase(e.target.value)
          }}
        />
        <button type="submit" className={page.button} disabled={name.trim() === ''}>
          Add app
        </button>
      </form>
      {added === null ? null : (
        <div className={s.banner} role="status">
          <span className={s.mono}>{added.base_url}</span>
          <button
            type="button"
            className={page.ghost}
            onClick={() => {
              void navigator.clipboard.writeText(added.base_url)
            }}
          >
            Copy
          </button>
          <span className={s.note}>{added.note}</span>
        </div>
      )}
    </div>
  )
}

const Status = z.object({
  last_day: z.string().nullable(),
  last_at: z.number().nullable(),
  due: z.boolean(),
})
const Runs = z.object({
  runs: z.array(
    z.object({
      id: z.string(),
      kind: z.string(),
      status: z.string().nullable(),
      metrics: z.unknown(),
      started_at: z.number().nullable(),
    }),
  ),
})

interface MemState {
  status: z.infer<typeof Status> | null
  runs: z.infer<typeof Runs>['runs']
  msg: string | null
  load: () => Promise<void>
}

const useMem = create<MemState>((set) => ({
  status: null,
  runs: [],
  msg: null,
  load: async () => {
    await whenRecordOpen()
    try {
      set({
        status: await getJson(Status, '/api/sleep/status'),
        runs: (await getJson(Runs, '/api/eval/runs')).runs,
      })
    } catch (e) {
      set({ msg: why(e) })
    }
  },
}))

export function MemoryPart(): ReactElement {
  const status = useMem((st) => st.status)
  const runs = useMem((st) => st.runs)
  const msg = useMem((st) => st.msg)
  const load = useMem((st) => st.load)
  const setMsg = (m: string): void => {
    useMem.setState({ msg: m })
  }
  const [busy, setBusy] = useState(false)
  useEffect(() => {
    void useMem.getState().load()
  }, [])
  return (
    <div>
      <h2 className="label">Consolidation</h2>
      <p className={s.note}>
        Each night at 03:00 (or when the Mac is idle after 18:00) CORTEX tidies the memory: duplicates, stale
        facts, hubs, weak rules, strength, folders, bridges between distant thoughts, and the morning brief.
      </p>
      <p className={s.mono}>{status?.last_day ? `Last run · ${status.last_day}` : 'Not run yet'}</p>
      <button
        type="button"
        className={page.button}
        disabled={busy}
        onClick={() => {
          setBusy(true)
          void sendJson(z.unknown(), '/api/sleep/run', {})
            .then(load)
            .catch((e: unknown) => {
              setMsg(why(e))
            })
            .finally(() => {
              setBusy(false)
            })
        }}
      >
        Run now
      </button>
      <h2 className="label">Evaluation</h2>
      <button
        type="button"
        className={page.button}
        onClick={() => {
          void sendJson(z.unknown(), '/api/eval/replay', {}).catch((e: unknown) => {
            setMsg(why(e))
          })
        }}
      >
        Run the replay benchmark
      </button>
      {msg === null ? null : (
        <p className={s.note} role="status">
          {msg}
        </p>
      )}
      <ul className={s.rows}>
        {runs.map((r) => (
          <li key={r.id} className={s.row}>
            <span className={s.rowText}>{r.kind}</span>
            <span className={s.rowMeta}>{r.status ?? ''}</span>
          </li>
        ))}
      </ul>
    </div>
  )
}
