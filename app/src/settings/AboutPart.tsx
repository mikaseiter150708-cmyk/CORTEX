// Settings → About (08 §5.31): the version and what kind of build this is, "Check for updates" (the switch
// the row of "What can leave this Mac" points to), the never-training line and the open-source licences —
// the app's own and those of the built-in AI.
import { useEffect, useState, type ReactElement } from 'react'
import { z } from 'zod'
import { unsignedBuild } from '../boot/trust'
import { Toggle } from '../design/Toggle'
import { ApiError, getJson, sendConfirmed } from '../lib/api'
import { licenseRows } from './builtin'
import { useBuiltin } from './BuiltinPart'
import s from './settings.module.css'

const Health = z.object({ version: z.string() })
const Setting = z.object({ value: z.unknown() })

/** 08 §5.31, word for word. */
export const NEVER_TRAINING = 'cortex sells nothing and sends nothing for training.'

/** The words for the kind of build (the shell says which, D-109). */
export function buildLine(build: string | undefined): string {
  if (build === 'unsigned') return 'Unsigned test build'
  if (build === 'signed') return 'Signed by the developer, checked by Apple'
  // the app's shell names its build; a page without one runs in a browser during development
  return 'Development build'
}

/** Open-source parts of the app itself: the fonts it bundles and every library in it. */
export const OWN_LICENSES: readonly { what: string; license: string; url: string }[] = [
  { what: 'Inter (font)', license: 'SIL Open Font License 1.1', url: 'licenses/OFL-Inter.txt' },
  {
    what: 'JetBrains Mono (font)',
    license: 'SIL Open Font License 1.1',
    url: 'licenses/OFL-JetBrainsMono.txt',
  },
  {
    what: 'Press Start 2P (font of the retro theme)',
    license: 'SIL Open Font License 1.1',
    url: 'licenses/OFL-PressStart2P.txt',
  },
  {
    what: 'Libraries of the app and its service (Rust crates, npm packages)',
    license: 'MIT, Apache-2.0, BSD and others — each named',
    url: 'licenses/THIRD-PARTY.txt',
  },
  {
    what: 'cortex-verify (the proof checker anyone can rebuild)',
    license: 'Apache-2.0',
    url: 'licenses/THIRD-PARTY.txt',
  },
]

function Updates(): ReactElement {
  const [on, setOn] = useState<boolean | null>(null)
  const [error, setError] = useState<string | null>(null)
  const unsigned = unsignedBuild()
  useEffect(() => {
    let live = true
    getJson(Setting, '/api/settings/updates.check')
      .then((v) => {
        if (live) setOn(v.value === true)
      })
      .catch(() => {
        if (live) setOn(false)
      })
    return () => {
      live = false
    }
  }, [])
  return (
    <div data-about="updates">
      <Toggle
        label="Check for updates"
        checked={on === true}
        disabled={on === null || unsigned}
        hint={
          unsigned
            ? 'Not in the unsigned test build: it has no update address. A new test build comes as a new .dmg.'
            : 'Asks the update address for a newer CORTEX at the start and every 6 hours. Turning it on asks for Touch ID.'
        }
        onChange={(v) => {
          setError(null)
          void sendConfirmed(Setting, '/api/settings/updates.check', { value: v }, 'PUT')
            .then((r) => {
              setOn(r.value === true)
            })
            .catch((e: unknown) => {
              setError(e instanceof ApiError ? e.message : 'The setting could not be changed.')
            })
        }}
      />
      <p className={s.quiet} data-about="updates-line">
        {unsigned
          ? 'Not in the unsigned test build: it has no update address. A new test build comes as a new .dmg.'
          : 'Asks for a newer CORTEX at the start and every 6 hours, only while this is on.'}
      </p>
      {error !== null ? (
        <p className={s.quiet} role="alert">
          {error}
        </p>
      ) : null}
    </div>
  )
}

export function AboutPart(): ReactElement {
  const [version, setVersion] = useState<string | null>(null)
  const { b, error } = useBuiltin()
  const ai = licenseRows(b)
  useEffect(() => {
    let live = true
    getJson(Health, '/api/health')
      .then((h) => {
        if (live) setVersion(h.version)
      })
      .catch(() => {
        if (live) setVersion(null)
      })
    return () => {
      live = false
    }
  }, [])
  const rows = [
    ...OWN_LICENSES.map((r) => ({ ...r, notice: '' })),
    ...ai.map((r) => ({ what: r.what, license: r.license, url: r.url, notice: r.notice })),
  ]
  return (
    <>
      <section className={s.section} aria-label="About">
        <div className={s.sectionHead}>
          <h2 className="label">About</h2>
          <span className={s.note} data-about="build">
            {buildLine(window.__CORTEX_BUILD__)}
          </span>
        </div>
        <dl className={s.aboutList}>
          <dt>Version</dt>
          <dd className={s.mono} data-about="version">
            {version ?? 'reading…'}
          </dd>
          <dt>Build</dt>
          <dd>
            {buildLine(window.__CORTEX_BUILD__)}
            {unsignedBuild() ? (
              <span className={s.quiet}>
                {' '}
                · for testers. What it protects less than a signed build is in “Read me first” on the disk
                image.
              </span>
            ) : null}
          </dd>
          <dt>Training</dt>
          <dd data-about="never-training">{NEVER_TRAINING}</dd>
        </dl>
        <Updates />
      </section>
      <section className={s.section} aria-label="Open-source licences">
        <div className={s.sectionHead}>
          <h2 className="label">Open-source licences</h2>
          <span className={s.note}>
            {b === null && error !== null ? error : `${String(rows.length)} parts`}
          </span>
        </div>
        <table className={`${s.table} ${s.wrapTable}`} aria-label="Open-source licences">
          <colgroup>
            <col className={s.colWhat} />
            <col className={s.colState} />
            <col />
          </colgroup>
          <thead>
            <tr>
              <th scope="col">What</th>
              <th scope="col">Licence</th>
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
    </>
  )
}
