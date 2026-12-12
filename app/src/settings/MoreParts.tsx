// Settings parts of phase 7 (08 §5.31, D-100): General, Ledger & Timestamps, Sources (with the Chrome
// extension's pairing), AI agents, Permissions, Budgets & costs, Vault folder, Encryption, Backup &
// export, Shortcuts, and the three parts this version does not have (AI providers & keys, Privacy,
// Sync), which say so. Every switch here is a setting of `/api/settings` or the route of the thing
// it switches; the service keeps it, so it is still set after a restart.
import { useEffect, useState, type ReactElement, type ReactNode } from 'react'
import { z } from 'zod'
import { Toggle } from '../design/Toggle'
import page from '../ledger/ledger.module.css'
import { ApiError, getJson, sendConfirmed, sendJson } from '../lib/api'
import { useNav } from '../lib/nav'
import { useStore } from '../lib/store'
import { useHub } from '../hub/store'
import s from './settings.module.css'
import x from './security.module.css'

const Any = z.unknown()
const Setting = z.object({ key: z.string(), value: z.unknown() }).loose()

const message = (e: unknown): string => (e instanceof ApiError ? e.message : 'Something went wrong.')

function Section({
  title,
  note,
  children,
}: {
  title: string
  note?: string
  children: ReactNode
}): ReactElement {
  return (
    <section className={s.section} aria-label={title}>
      <div className={s.sectionHead}>
        <h2 className="label">{title}</h2>
        {note === undefined ? null : <span className={s.note}>{note}</span>}
      </div>
      {children}
    </section>
  )
}

function Problem({ text }: { text: string | null }): ReactElement | null {
  if (text === null) return null
  return (
    <p className={s.quiet} role="alert">
      {text}
    </p>
  )
}

/** A setting of the registry, read once and saved on every change (`PUT /api/settings/{key}`). */
export function useSetting<T>(key: string, fallback: T): [T, (v: T) => Promise<void>, string | null] {
  const [value, setValue] = useState<T>(fallback)
  const [error, setError] = useState<string | null>(null)
  useEffect(() => {
    let live = true
    getJson(Setting, `/api/settings/${key}`)
      .then((r) => {
        if (live && r.value !== null && r.value !== undefined) setValue(r.value as T)
      })
      .catch(() => undefined)
    return () => {
      live = false
    }
  }, [key])
  const save = async (v: T): Promise<void> => {
    setError(null)
    try {
      const r = await sendConfirmed(Setting, `/api/settings/${key}`, { value: v }, 'PUT')
      setValue(r.value as T)
    } catch (e) {
      setError(message(e))
    }
  }
  return [value, save, error]
}

function SettingToggle({ k, label, hint }: { k: string; label: string; hint?: string }): ReactElement {
  const [on, save, error] = useSetting<boolean>(k, false)
  return (
    <>
      <Toggle
        label={label}
        checked={on}
        {...(hint === undefined ? {} : { hint })}
        onChange={(v) => {
          void save(v)
        }}
      />
      <Problem text={error} />
    </>
  )
}

// ---------------------------------------------------------------------------------------- General

export function GeneralPart(): ReactElement {
  const demo = useStore((st) => st.status?.demo === true)
  return (
    <>
      <Section title="General" note="kept by the service · app.* settings">
        <div className={x.rows}>
          <SettingToggle
            k="app.menubar_icon"
            label="Show the menu-bar item"
            hint="Record Live, Quick Capture, Request an Export, Open, Quit"
          />
          <SettingToggle
            k="app.start_at_login"
            label="Start at login"
            hint="Opens the menu-bar item when you log in, without a window"
          />
        </div>
        <dl className={x.facts}>
          <dt>Language</dt>
          <dd>English. German comes in a later version.</dd>
          <dt>Demo corpus</dt>
          <dd>
            {demo
              ? 'This record holds invented demo entries. Your own record starts empty with Set Up.'
              : 'None. This record holds only what you brought in.'}
          </dd>
        </dl>
      </Section>
    </>
  )
}

// ---------------------------------------------------------------------- Ledger & Timestamps

const Stamping = z.object({
  enabled: z.boolean(),
  rfc3161: z.array(z.string()),
  opentimestamps: z.boolean(),
})
const Verify = z.object({ result: z.string().optional(), days: z.number().optional() }).loose()

export function LedgerPart(): ReactElement {
  const [st, setSt] = useState<z.infer<typeof Stamping> | null>(null)
  const [error, setError] = useState<string | null>(null)
  const [verified, setVerified] = useState<string | null>(null)
  const status = useStore((x2) => x2.status)
  const load = (): void => {
    getJson(Stamping, '/api/stamping')
      .then(setSt)
      .catch((e: unknown) => {
        setError(message(e))
      })
  }
  useEffect(load, [])
  return (
    <>
      <Section title="Seal" note="every day, sealed in the ledger">
        <p className={s.quiet}>
          Each day is sealed after midnight in your time zone: its entries get one fingerprint, chained to the
          day before. Nothing can be changed afterwards without the chain showing it.
        </p>
        <div className={x.actions}>
          <button
            type="button"
            className={page.button}
            onClick={() => {
              setVerified('Checking…')
              sendJson(Verify, '/api/verify', {})
                .then((r) => {
                  setVerified(
                    r.result === 'ok' || r.result === undefined
                      ? 'Ledger verified · all green'
                      : `Ledger: ${r.result}`,
                  )
                })
                .catch((e: unknown) => {
                  setVerified(message(e))
                })
            }}
          >
            Verify ledger
          </button>
          {verified !== null ? <span className={s.note}>{verified}</span> : null}
        </div>
        {status?.last_verify ? (
          <p className={s.quiet}>
            Last check: {status.last_verify.result} · {status.last_verify.at}
          </p>
        ) : null}
      </Section>
      <Section title="Public time stamps" note="a way out · off until you turn it on">
        {st === null ? (
          <Problem text={error} />
        ) : (
          <div className={x.rows}>
            <Toggle
              label="Stamp each sealed day publicly"
              checked={st.enabled}
              hint="Only the day's fingerprint leaves (32 bytes). Turning it on asks for Touch ID."
              onChange={(v) => {
                setError(null)
                sendConfirmed(Any, '/api/stamping', { enabled: v })
                  .then(load)
                  .catch((e: unknown) => {
                    setError(message(e))
                  })
              }}
            />
            <dl className={x.facts}>
              <dt>OpenTimestamps</dt>
              <dd>{st.opentimestamps ? 'chosen' : 'not chosen'}</dd>
              <dt>RFC 3161</dt>
              <dd>{st.rfc3161.length === 0 ? 'no service' : st.rfc3161.join(', ')}</dd>
            </dl>
            <Problem text={error} />
          </div>
        )}
      </Section>
    </>
  )
}

// ------------------------------------------------------------------- Sources and the extension

const Extension = z.object({
  paired: z.array(z.object({ extension_id: z.string(), paired_at: z.number() })),
  code_until: z.number().nullable(),
  port: z.number(),
})
const Code = z.object({ code: z.string(), until: z.number(), port: z.number() })

function ExtensionPairing(): ReactElement {
  const [ext, setExt] = useState<z.infer<typeof Extension> | null>(null)
  const [code, setCode] = useState<z.infer<typeof Code> | null>(null)
  const [error, setError] = useState<string | null>(null)
  const load = (): void => {
    getJson(Extension, '/api/extension')
      .then(setExt)
      .catch((e: unknown) => {
        setError(message(e))
      })
  }
  useEffect(load, [])
  const paired = ext?.paired ?? []
  return (
    <Section title="Chrome extension" note="talks only to this Mac (127.0.0.1)">
      <p className={s.quiet}>
        Save the page you see, and keep your chats on claude.ai as you write them. Install it once: copy the
        “Chrome extension” folder from the CORTEX disk image to your Documents, open chrome://extensions in
        Chrome, turn on Developer mode, click Load unpacked and choose that folder. Then click the extension’s
        icon and type the code and port shown below.
      </p>
      <dl className={x.facts}>
        <dt>Paired</dt>
        <dd>
          {paired.length === 0
            ? 'no extension yet'
            : paired
                .map(
                  (p) =>
                    `${p.extension_id.slice(0, 8)}… since ${new Date(p.paired_at).toLocaleDateString('en-GB', { day: 'numeric', month: 'short', year: 'numeric' })}`,
                )
                .join(', ')}
        </dd>
        <dt>Port</dt>
        <dd className={x.mono}>{ext === null ? '…' : String(ext.port)}</dd>
      </dl>
      {code !== null ? (
        <p className={x.mono} aria-label="Pairing code">
          Pairing code {code.code} · port {String(code.port)} · valid for 2 minutes
        </p>
      ) : null}
      <div className={x.actions}>
        <button
          type="button"
          className={page.button}
          onClick={() => {
            setError(null)
            sendJson(Code, '/api/extension/code', {})
              .then((c) => {
                setCode(c)
                load()
              })
              .catch((e: unknown) => {
                setError(message(e))
              })
          }}
        >
          Show a pairing code
        </button>
        {paired.length > 0 ? (
          <button
            type="button"
            className={page.ghost}
            onClick={() => {
              sendJson(Any, '/api/extension/revoke', {})
                .then(() => {
                  setCode(null)
                  load()
                })
                .catch((e: unknown) => {
                  setError(message(e))
                })
            }}
          >
            Unpair
          </button>
        ) : null}
      </div>
      <Problem text={error} />
    </Section>
  )
}

export function SourcesPart(): ReactElement {
  const data = useHub((st) => st.data)
  const error = useHub((st) => st.error)
  useEffect(() => {
    void useHub.getState().load()
  }, [])
  const sources = (data?.sources ?? []).filter((x2) => x2.status !== 'kept_out')
  return (
    <>
      <Section title="Sources" note={data === null ? 'reading…' : `${String(sources.length)} sources`}>
        {error !== null ? <Problem text={error} /> : null}
        {sources.length === 0 ? (
          <p className={s.quiet}>No sources yet. Files → Sources → Bring in… finds them.</p>
        ) : (
          <table className={`${s.table} ${s.wrapTable}`} aria-label="Sources">
            <thead>
              <tr>
                <th scope="col">Name</th>
                <th scope="col">Entries</th>
                <th scope="col">Watch</th>
              </tr>
            </thead>
            <tbody>
              {sources.map((src) => (
                <tr key={src.id}>
                  <td>
                    {src.label}
                    <div className={s.quiet}>{src.status.replace(/_/g, ' ')}</div>
                  </td>
                  <td className={s.num}>{src.records.toLocaleString('en-US')}</td>
                  <td>
                    {src.live_capable ? (
                      <Toggle
                        label={`Watch ${src.label}`}
                        bare
                        checked={src.watch}
                        onChange={(v) => {
                          void useHub.getState().act(src.id, v ? 'watch' : 'stop-watching')
                        }}
                      />
                    ) : (
                      <span className={s.quiet}>import only</span>
                    )}
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        )}
        <div className={x.rows}>
          <SettingToggle
            k="watch_downloads"
            label="Watch Downloads for the exports you requested"
            hint="Only files named like the export you asked for are brought in"
          />
        </div>
        <div className={x.actions}>
          <button
            type="button"
            className={page.ghost}
            onClick={() => {
              useNav.getState().setPage('files')
            }}
          >
            Open Files → Sources (exclusion rules, Bring in…)
          </button>
        </div>
      </Section>
      <ExtensionPairing />
    </>
  )
}

// ------------------------------------------------------------------ AI agents and Permissions

const Perms = z.object({
  spaces: z.array(z.object({ key: z.string(), name: z.string(), ai_access: z.string() })),
  clients: z.array(
    z.object({
      client: z.string(),
      name: z.string(),
      approval: z.string(),
      last_seen: z.number().nullable(),
      last_read_at: z.number().nullable(),
      access: z.record(z.string(), z.string()),
    }),
  ),
})
type Perms = z.infer<typeof Perms>

function usePerms(): [Perms | null, () => void, string | null] {
  const [p, setP] = useState<Perms | null>(null)
  const [error, setError] = useState<string | null>(null)
  const load = (): void => {
    getJson(Perms, '/api/permissions')
      .then(setP)
      .catch((e: unknown) => {
        setError(message(e))
      })
  }
  useEffect(load, [])
  return [p, load, error]
}

const day = (ms: number | null): string =>
  ms === null
    ? 'never'
    : new Date(ms).toLocaleDateString('en-GB', { day: 'numeric', month: 'short', year: 'numeric' })

const APPROVAL: Record<string, string> = {
  approved: 'allowed',
  pending: 'waits for your yes',
  denied: 'not allowed',
  revoked: 'taken back',
  unknown: 'not asked yet',
}

export function AgentsPart(): ReactElement {
  const [p, , error] = usePerms()
  const go = (part: string): void => {
    useNav.getState().openSettings(part)
  }
  return (
    <Section title="AI agents" note="MCP, hooks and the memory proxy">
      <Problem text={error} />
      {p === null ? null : p.clients.length === 0 ? (
        <p className={s.quiet}>No AI agent has asked yet. Set Up connects the ones on this Mac.</p>
      ) : (
        <table className={`${s.table} ${s.wrapTable}`} aria-label="AI agents">
          <thead>
            <tr>
              <th scope="col">Agent</th>
              <th scope="col">Allowed</th>
              <th scope="col">Last seen</th>
              <th scope="col">Last read</th>
            </tr>
          </thead>
          <tbody>
            {p.clients.map((c) => (
              <tr key={c.client}>
                <td>{c.name}</td>
                <td>{APPROVAL[c.approval] ?? c.approval}</td>
                <td>{day(c.last_seen)}</td>
                <td>{day(c.last_read_at)}</td>
              </tr>
            ))}
          </tbody>
        </table>
      )}
      <div className={x.actions}>
        <button
          type="button"
          className={page.button}
          onClick={() => {
            useNav.getState().setPage('setup')
          }}
        >
          Set Up and Copy Config…
        </button>
        <button
          type="button"
          className={page.ghost}
          onClick={() => {
            go('memory proxy')
          }}
        >
          Memory proxy
        </button>
        <button
          type="button"
          className={page.ghost}
          onClick={() => {
            go('permissions')
          }}
        >
          Permissions
        </button>
      </div>
    </Section>
  )
}

const ACCESS = ['read', 'write', 'none'] as const

export function PermissionsPart(): ReactElement {
  const [p, load, readError] = usePerms()
  const [error, setError] = useState<string | null>(null)
  const clients = (p?.clients ?? []).filter((c) => c.approval === 'approved' || c.approval === 'pending')
  return (
    <Section title="Permissions" note="agent × space · Read | Write | None">
      <p className={s.quiet}>
        Without a row an agent reads where the space lets AIs read. A sealed space takes no right. Giving a
        right asks for Touch ID.
      </p>
      <Problem text={readError ?? error} />
      {p === null ? null : clients.length === 0 ? (
        <p className={s.quiet}>No agent is allowed yet.</p>
      ) : (
        <table className={`${s.table} ${s.wrapTable}`} aria-label="Permissions">
          <thead>
            <tr>
              <th scope="col">Agent</th>
              {p.spaces.map((sp) => (
                <th key={sp.key} scope="col">
                  {sp.name}
                </th>
              ))}
            </tr>
          </thead>
          <tbody>
            {clients.map((c) => (
              <tr key={c.client}>
                <td>{c.name}</td>
                {p.spaces.map((sp) => {
                  const sealed = sp.ai_access === 'none'
                  const now = c.access[sp.key] ?? (sealed ? 'none' : 'read')
                  return (
                    <td key={sp.key}>
                      <select
                        className={x.select}
                        aria-label={`${c.name} in ${sp.name}`}
                        value={now}
                        disabled={sealed}
                        onChange={(e) => {
                          setError(null)
                          sendConfirmed(
                            Any,
                            '/api/permissions',
                            { client: c.client, space: sp.key, access: e.target.value },
                            'PUT',
                          )
                            .then(load)
                            .catch((err: unknown) => {
                              setError(message(err))
                            })
                        }}
                      >
                        {ACCESS.map((a) => (
                          <option key={a} value={a}>
                            {a[0]?.toUpperCase()}
                            {a.slice(1)}
                          </option>
                        ))}
                      </select>
                    </td>
                  )
                })}
              </tr>
            ))}
          </tbody>
        </table>
      )}
    </Section>
  )
}

// --------------------------------------------------------------------------- Budgets & costs

const Budget = z.object({
  month: z.string(),
  accounts: z.array(
    z.object({
      id: z.string(),
      provider: z.string(),
      billing: z.string(),
      monthly_cap: z.number().nullable(),
      currency: z.string(),
      spent: z.number(),
    }),
  ),
  history: z.array(z.object({ month: z.string(), cost_usd: z.number(), calls: z.number() })),
})

export function BudgetsPart(): ReactElement {
  const [b, setB] = useState<z.infer<typeof Budget> | null>(null)
  const [error, setError] = useState<string | null>(null)
  const [cap, saveCap, capError] = useSetting<number>('council.max_cost_usd', 0.5)
  const [draft, setDraft] = useState<string | null>(null)
  useEffect(() => {
    getJson(Budget, '/api/budget')
      .then(setB)
      .catch((e: unknown) => {
        setError(message(e))
      })
  }, [])
  return (
    <>
      <Section title="Budgets & costs" note={b === null ? 'reading…' : `this month: ${b.month}`}>
        <Problem text={error} />
        {b === null ? null : b.accounts.length === 0 ? (
          <p className={s.quiet}>
            No paid AI account: nothing is spent. CORTEX runs No AI or the built-in AI on this Mac.
          </p>
        ) : (
          <table className={s.table} aria-label="AI accounts">
            <thead>
              <tr>
                <th scope="col">Account</th>
                <th scope="col">This month</th>
                <th scope="col">Cap</th>
              </tr>
            </thead>
            <tbody>
              {b.accounts.map((a) => (
                <tr key={a.id}>
                  <td>
                    {a.provider} · {a.billing}
                  </td>
                  <td className={s.num}>{a.spent.toFixed(2)}</td>
                  <td className={s.num}>
                    {a.monthly_cap === null ? 'none' : `${a.monthly_cap.toFixed(2)} ${a.currency}`}
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        )}
        {b !== null && b.history.length > 0 ? (
          <p className={s.quiet}>
            Before: {b.history.map((h) => `${h.month} ${h.cost_usd.toFixed(2)} USD`).join(' · ')}
          </p>
        ) : null}
      </Section>
      <Section title="Council" note="council.max_cost_usd">
        <form
          className={x.nameForm}
          onSubmit={(e) => {
            e.preventDefault()
            const n = Number((draft ?? String(cap)).replace(',', '.'))
            if (Number.isFinite(n) && n > 0)
              void saveCap(n).then(() => {
                setDraft(null)
              })
          }}
        >
          <label className={x.label} htmlFor="council-cap">
            Most one Council run may cost (USD)
          </label>
          <div className={x.nameRow}>
            <input
              id="council-cap"
              className={x.input}
              inputMode="decimal"
              value={draft ?? String(cap)}
              onChange={(e) => {
                setDraft(e.target.value)
              }}
            />
            <button type="submit" className={page.button}>
              Save
            </button>
          </div>
        </form>
        <Problem text={capError} />
      </Section>
    </>
  )
}

// ---------------------------------------------------------------------- Vault and Encryption

export function VaultPart(): ReactElement {
  const [path, savePath, error] = useSetting<string | null>('vault.path', null)
  const [draft, setDraft] = useState<string | null>(null)
  return (
    <Section title="Vault folder" note="vault.path · your notes as Markdown">
      <p className={s.quiet}>
        Notes are written as Markdown files with frontmatter into this folder (Obsidian can open it). Empty:
        the folder vault/ inside your record.
      </p>
      <form
        className={x.nameForm}
        onSubmit={(e) => {
          e.preventDefault()
          const v = (draft ?? path ?? '').trim()
          void savePath(v === '' ? null : v).then(() => {
            setDraft(null)
          })
        }}
      >
        <label className={x.label} htmlFor="vault-path">
          Folder (an absolute path)
        </label>
        <div className={x.nameRow}>
          <input
            id="vault-path"
            className={x.input}
            value={draft ?? path ?? ''}
            placeholder="vault/ in the record"
            onChange={(e) => {
              setDraft(e.target.value)
            }}
          />
          <button type="submit" className={page.button}>
            Save
          </button>
        </div>
      </form>
      <Problem text={error} />
    </Section>
  )
}

export function EncryptionPart(): ReactElement {
  return (
    <Section title="Encryption" note="always on">
      <dl className={x.facts}>
        <dt>Database</dt>
        <dd>SQLCipher, AES-256: the whole record is encrypted on the disk.</dd>
        <dt>Key</dt>
        <dd>In the macOS keychain of this Mac, opened by your sign-in.</dd>
        <dt>Backups</dt>
        <dd>Encrypted again with the passphrase you give (Backup &amp; export).</dd>
      </dl>
      <div className={x.actions}>
        <button
          type="button"
          className={page.ghost}
          onClick={() => {
            useNav.getState().openSettings('security')
          }}
        >
          Sign-in and password
        </button>
      </div>
    </Section>
  )
}

// ---------------------------------------------------------------------------- Backup & export

const FORMATS = [
  ['zip', 'Everything as ZIP (Preservation Package)'],
  ['markdown', 'Notes as Markdown'],
  ['json', 'Entries as JSON Lines'],
  ['csv', 'Counts as CSV'],
] as const
const Exported = z.object({ path: z.string(), bytes: z.number(), records: z.number() }).loose()
const BackedUp = z.object({ bytes: z.number(), files: z.number() }).loose()

export function BackupPart(): ReactElement {
  const [format, setFormat] = useState<string>('zip')
  const [folder, setFolder] = useState('')
  const [pass, setPass] = useState('')
  const [said, setSaid] = useState<string | null>(null)
  return (
    <>
      <Section title="Export" note="open formats · checks without CORTEX">
        <div className={x.segRow}>
          <span>Format</span>
          <select
            aria-label="Export format"
            value={format}
            onChange={(e) => {
              setFormat(e.target.value)
            }}
          >
            {FORMATS.map(([k, label]) => (
              <option key={k} value={k}>
                {label}
              </option>
            ))}
          </select>
        </div>
        <div className={x.actions}>
          <button
            type="button"
            className={page.button}
            onClick={() => {
              setSaid('Exporting…')
              sendConfirmed(Exported, '/api/export', { format })
                .then((r) => {
                  setSaid(`Export finished · ${r.records.toLocaleString('en-US')} entries · ${r.path}`)
                })
                .catch((e: unknown) => {
                  setSaid(message(e))
                })
            }}
          >
            Export…
          </button>
        </div>
      </Section>
      <Section title="Backup" note="encrypted · to a folder you choose">
        <form
          className={x.nameForm}
          onSubmit={(e) => {
            e.preventDefault()
            setSaid('Backing up…')
            sendConfirmed(BackedUp, '/api/backup', { to: folder.trim(), passphrase: pass })
              .then((r) => {
                setPass('')
                setSaid(`Backup written · ${String(r.files)} files · ${(r.bytes / 1e6).toFixed(1)} MB`)
              })
              .catch((err: unknown) => {
                setSaid(message(err))
              })
          }}
        >
          <label className={x.label} htmlFor="backup-to">
            Folder (an absolute path)
          </label>
          <input
            id="backup-to"
            className={x.input}
            value={folder}
            onChange={(e) => {
              setFolder(e.target.value)
            }}
          />
          <label className={x.label} htmlFor="backup-pass">
            Passphrase (at least 8 characters, never stored)
          </label>
          <div className={x.nameRow}>
            <input
              id="backup-pass"
              type="password"
              className={x.input}
              value={pass}
              onChange={(e) => {
                setPass(e.target.value)
              }}
            />
            <button type="submit" className={page.button} disabled={folder.trim() === '' || pass.length < 8}>
              Back up now
            </button>
          </div>
        </form>
        <p className={s.quiet}>Restore with cortex restore &lt;file&gt; on any Mac with CORTEX.</p>
      </Section>
      {said !== null ? (
        <p className={s.quiet} role="status">
          {said}
        </p>
      ) : null}
    </>
  )
}

// ---------------------------------------------------------------------------------- Shortcuts

/** 08 §7, the keys that work everywhere in the window. */
export const SHORTCUTS: readonly (readonly [string, string])[] = [
  ['⌘K', 'Ask or search'],
  ['⌘J', 'Your AI ↔ Inspector'],
  ['⌥⌘K', 'Quick Capture'],
  ['⌥Space', 'Launcher'],
  ['⌘1 – ⌘9', 'Brain … Learn'],
  ['⌘5', 'Pulse'],
  ['⌘0', 'You'],
  ['⌘,', 'Settings'],
  ['⌘⇧L', 'Lock CORTEX'],
  ['⌥⌘R', 'Record Live (menu bar)'],
  ['⇧2 / ⇧3', '2D / 3D'],
  ['1 – 7', 'Forms (canvas)'],
  ['F', 'Focus on selection'],
  ['L', 'Lessons overlay'],
  ['⌘Z / ⇧⌘Z', 'Undo / Redo, AI actions too'],
  ['Esc', 'Back, clear, close'],
]

export function ShortcutsPart(): ReactElement {
  return (
    <Section title="Shortcuts" note="08 §7">
      <table className={s.table} aria-label="Shortcuts">
        <tbody>
          {SHORTCUTS.map(([k, what]) => (
            <tr key={k}>
              <td className={x.mono}>{k}</td>
              <td>{what}</td>
            </tr>
          ))}
        </tbody>
      </table>
      <p className={s.quiet}>Changing a shortcut comes in a later version.</p>
    </Section>
  )
}

// ------------------------------------------------------------------ not in this version

export const NOT_IN_THIS_VERSION: Record<string, string> = {
  'AI providers & keys':
    'CORTEX runs No AI or the built-in AI on this Mac. Keys for an AI account come in a later version; nothing asks for one today.',
  Privacy:
    'Screen Memory is not in this version. Nothing on your screen is captured, and nothing can be switched on here.',
  Sync: 'Sync between your Macs is not in this version. Your record stays on this Mac; a backup moves it.',
}

export function LaterPart({ part }: { part: string }): ReactElement {
  return (
    <Section title={part} note="not in this version">
      <p className={s.quiet}>{NOT_IN_THIS_VERSION[part] ?? ''}</p>
    </Section>
  )
}
