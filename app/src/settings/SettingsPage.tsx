// Settings (08 §5.31, `⌘,`) as a page of zone C (§4.6): head, the sub-navigation on the left, the
// content beside it. Every part of 08 §5.31 is built (D-100); AI providers & keys, Privacy (Screen
// Memory) and Sync are not in this version and their parts say so in plain words.
import { useEffect, useState, type ReactElement } from 'react'
import { time } from '../lib/format'
import page from '../ledger/ledger.module.css'
import { MemoryPart, ProxyPart } from '../alive/SettingsParts'
import { AppearancePart } from './AppearancePart'
import { AboutPart } from './AboutPart'
import { BuiltinPart } from './BuiltinPart'
import { LeavePart } from './LeavePart'
import { PluginsPart } from '../plugins/PluginsPart'
import {
  AgentsPart,
  BackupPart,
  BudgetsPart,
  EncryptionPart,
  GeneralPart,
  LaterPart,
  LedgerPart,
  NOT_IN_THIS_VERSION,
  PermissionsPart,
  ShortcutsPart,
  SourcesPart,
  VaultPart,
} from './MoreParts'
import { lineText, mb, verdict, type MemoryView } from './model'
import { ProfilePart, SecurityPart } from './SecurityParts'
import { useMemory, watchMemory, type MemoryError } from './store'
import { useNav } from '../lib/nav'
import s from './settings.module.css'

const PARTS = [
  'General',
  'Profile',
  'Security',
  'Appearance',
  'What can leave this Mac',
  'Ledger & Timestamps',
  'Sources',
  'AI providers & keys',
  'Models',
  'Budgets & costs',
  'AI agents',
  'Memory',
  'Memory proxy',
  'Permissions',
  'Vault folder',
  'Encryption',
  'Backup & export',
  'Shortcuts',
  'Privacy',
  'Sync',
  'Plugins',
  'Advanced',
  'About',
] as const
type Part = (typeof PARTS)[number]
/** The parts this version does not have; they open and say so. */
const LATER: ReadonlySet<Part> = new Set<Part>(
  PARTS.filter((p) => Object.prototype.hasOwnProperty.call(NOT_IN_THIS_VERSION, p)),
)

/** `#page=settings&part=security` (or `memory proxy`) opens a part directly (tests, screenshots); General otherwise. */
function firstPart(): Part {
  // a text that sends the person here names the part (Your AI's "Set up an AI" → Models)
  const asked = useNav.getState().settingsPart
  const want = asked ?? new URLSearchParams(window.location.hash.slice(1)).get('part')
  return PARTS.find((p) => p.toLowerCase() === want) ?? 'General'
}

// keys the particle canvas behind a page listens for on the window (as on the Files page): while a
// page is open they must not move a canvas nobody sees
const CANVAS_KEYS = new Set(['ArrowLeft', 'ArrowRight', 'ArrowUp', 'ArrowDown', '0', 'f', 'F', 't', 'T'])

const STATE_WORDS: Record<string, string> = {
  idle: 'window open, at rest',
  load: 'window open, full load',
  hidden: 'window minimised or covered',
  background: 'background, window closed',
}

function Failed({ error }: { error: MemoryError }): ReactElement {
  return (
    <div className={s.failed} role="alert">
      Memory could not be read. {error.text}
      <button
        type="button"
        className={page.button}
        onClick={() => {
          void useMemory.getState().load()
        }}
      >
        Retry
      </button>
      <details className={s.details}>
        <summary>Details</summary>
        <code>
          GET /api/memory · {error.code} · {time(error.at)}
        </code>
      </details>
    </div>
  )
}

function Total({ v }: { v: MemoryView }): ReactElement {
  const over = v.over > 0
  // read from outside the window the service's state ("window closed") is not this page's (D-120)
  const state = v.outside
    ? 'read from outside the app'
    : v.state === null
      ? ''
      : (STATE_WORDS[v.state] ?? v.state)
  const share = v.limit === null || v.limit <= 0 ? 0 : Math.min(100, (v.total / v.limit) * 100)
  return (
    <>
      <div className={s.now}>
        <p className={s.total} aria-label={`CORTEX in total: ${mb(v.total)}`}>
          {mb(v.total)}
        </p>
        <div className={s.nowText}>
          <div>{['CORTEX in total', state, lineText(v)].filter((t) => t !== '').join(' · ')}</div>
          <div className={over ? s.over : s.verdict} data-over={over}>
            {verdict(v)}
          </div>
        </div>
      </div>
      <div className={`${s.meter} ${over ? s.meterOver : ''}`} aria-hidden="true">
        <div style={{ width: `${share.toFixed(1)}%` }} />
      </div>
    </>
  )
}

function Processes({ v }: { v: MemoryView }): ReactElement {
  return (
    <div className={s.part}>
      <table className={s.table} aria-label="Memory of each process">
        <thead>
          <tr>
            <th scope="col">Process</th>
            <th scope="col" className={`${s.num} ${s.pid}`}>
              PID
            </th>
            <th scope="col" className={`${s.num} ${s.bytes}`}>
              Memory
            </th>
          </tr>
        </thead>
        <tbody>
          {v.processes.map((p) => (
            <tr key={p.key}>
              <td>{p.label}</td>
              <td className={`${s.num} ${s.pid}`}>{p.pid}</td>
              <td className={`${s.num} ${s.bytes} ${p.over > 0 ? s.over : ''}`}>
                {p.over > 0 ? `over budget by ${mb(p.over)} · ` : ''}
                {mb(p.bytes)}
              </td>
            </tr>
          ))}
        </tbody>
        <tfoot>
          <tr>
            <td>CORTEX in total</td>
            <td className={`${s.num} ${s.pid}`} />
            <td className={`${s.num} ${s.bytes}`}>{mb(v.total)}</td>
          </tr>
        </tfoot>
      </table>
    </div>
  )
}

function Budgets({ v }: { v: MemoryView }): ReactElement | null {
  if (v.budgets.length === 0) return null
  return (
    <div className={s.part}>
      <table className={s.table} aria-label="Memory budgets">
        <thead>
          <tr>
            <th scope="col">Budget for</th>
            <th scope="col" className={`${s.num} ${s.limit}`}>
              Budget
            </th>
            <th scope="col" className={`${s.num} ${s.state}`}>
              Now
            </th>
          </tr>
        </thead>
        <tbody>
          {v.budgets.map((b) => (
            <tr
              key={b.id}
              className={b.current ? s.current : undefined}
              aria-current={b.current || undefined}
            >
              <td>{b.label}</td>
              <td className={`${s.num} ${s.limit}`}>{b.limit}</td>
              {b.current ? (
                <td className={`${s.state} ${v.over > 0 ? s.over : ''}`}>
                  <span className={s.sq} aria-hidden="true" />
                  {v.over > 0 ? `Over budget · ${mb(v.total)}` : `Now · ${mb(v.total)}`}
                </td>
              ) : (
                <td className={s.state} />
              )}
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  )
}

function External({ v }: { v: MemoryView }): ReactElement {
  return (
    <div className={s.part}>
      <div className={s.partHead}>
        <h3 className="label">Models of other programs</h3>
        <span className={s.note}>not CORTEX · never counted in its total</span>
      </div>
      {!v.externalShown ? (
        <p className={s.quiet}>Not shown: the setting ram.show_external_models is off.</p>
      ) : v.external.length === 0 ? (
        <p className={s.quiet}>No model of another program is running.</p>
      ) : (
        <table className={s.table} aria-label="Models of other programs">
          <thead>
            <tr>
              <th scope="col">Program</th>
              <th scope="col" className={`${s.num} ${s.pid}`}>
                PID
              </th>
              <th scope="col" className={`${s.num} ${s.bytes}`}>
                Memory
              </th>
            </tr>
          </thead>
          <tbody>
            {v.external.map((e) => (
              <tr key={e.key}>
                <td>{e.name}</td>
                <td className={`${s.num} ${s.pid}`}>{e.pid}</td>
                <td className={`${s.num} ${s.bytes}`}>{mb(e.bytes)}</td>
              </tr>
            ))}
          </tbody>
        </table>
      )}
    </div>
  )
}

function MemorySection(): ReactElement {
  const data = useMemory((st) => st.data)
  const error = useMemory((st) => st.error)
  // read every 2 s while this section is on screen; leaving the page ends it
  useEffect(() => watchMemory(), [])
  return (
    <section className={s.section} aria-label="Memory" data-state={data?.state ?? undefined}>
      <div className={s.sectionHead}>
        <h2 className="label">Memory</h2>
        <span className={s.note}>as Activity Monitor counts it · read every 2 s</span>
      </div>
      {error !== null ? (
        <Failed error={error} />
      ) : data === null ? (
        <p className={`${s.quiet} ${s.loading}`}>Loading…</p>
      ) : (
        <>
          <Total v={data} />
          <Processes v={data} />
          <Budgets v={data} />
          <External v={data} />
        </>
      )}
    </section>
  )
}

export function SettingsPage(): ReactElement {
  const [part, setPart] = useState<Part>(firstPart)
  // a part asked for while Settings is open (AI agents → Memory proxy, Encryption → Security)
  const asked = useNav((st) => st.settingsPart)
  const [seen, setSeen] = useState(asked)
  if (asked !== seen) {
    setSeen(asked)
    const p = PARTS.find((x) => x.toLowerCase() === asked)
    if (p !== undefined) setPart(p)
  }
  useEffect(() => {
    const guard = (e: KeyboardEvent): void => {
      if (e.metaKey || e.ctrlKey) return
      if (CANVAS_KEYS.has(e.key) || (e.altKey && /^Digit[1-6]$/.test(e.code))) e.stopPropagation()
    }
    document.addEventListener('keydown', guard)
    return () => {
      document.removeEventListener('keydown', guard)
    }
  }, [])
  return (
    <section className={page.page} aria-label={`Settings, ${part}`} data-page="settings">
      <header className={page.head}>
        <div className={page.headText}>
          <div className="label">Settings / {part}</div>
          <h1 className={page.title}>{part}</h1>
        </div>
      </header>
      <div className={s.frame}>
        <nav className={s.subnav} aria-label="Settings">
          {PARTS.map((p) => (
            <button
              key={p}
              type="button"
              className={s.subItem}
              aria-current={p === part ? 'page' : undefined}
              title={LATER.has(p) ? `${p} is not in this version` : undefined}
              onClick={() => {
                setPart(p)
              }}
            >
              <span className={s.subLabel}>{p}</span>
              {LATER.has(p) ? <span className={s.subLater}>later</span> : null}
            </button>
          ))}
        </nav>
        <div className={s.content}>
          {LATER.has(part) ? (
            <LaterPart part={part} />
          ) : part === 'General' ? (
            <GeneralPart />
          ) : part === 'Ledger & Timestamps' ? (
            <LedgerPart />
          ) : part === 'Sources' ? (
            <SourcesPart />
          ) : part === 'Budgets & costs' ? (
            <BudgetsPart />
          ) : part === 'AI agents' ? (
            <AgentsPart />
          ) : part === 'Permissions' ? (
            <PermissionsPart />
          ) : part === 'Vault folder' ? (
            <VaultPart />
          ) : part === 'Encryption' ? (
            <EncryptionPart />
          ) : part === 'Backup & export' ? (
            <BackupPart />
          ) : part === 'Shortcuts' ? (
            <ShortcutsPart />
          ) : part === 'Profile' ? (
            <ProfilePart />
          ) : part === 'Security' ? (
            <SecurityPart />
          ) : part === 'Appearance' ? (
            <AppearancePart />
          ) : part === 'Memory' ? (
            <MemoryPart />
          ) : part === 'Memory proxy' ? (
            <ProxyPart />
          ) : part === 'What can leave this Mac' ? (
            <LeavePart />
          ) : part === 'Models' ? (
            <BuiltinPart />
          ) : part === 'Plugins' ? (
            <PluginsPart />
          ) : part === 'About' ? (
            <AboutPart />
          ) : part === 'Advanced' ? (
            <MemorySection />
          ) : null}
        </div>
      </div>
    </section>
  )
}
