// Phase-6 windows of rework L (D-087): the Range numbers on Today and Pulse (19 §3), the witnesses
// and seal strokes of an entry with "Prove this entry" (17 B3, 09 §9.13), the activity sources of the
// Bring-in hub with IMAP (17 A), and the Day view (17 A: one day, every trace on one clock, turnable).
import { useEffect, useRef, useState, type ReactElement } from 'react'
import page from '../ledger/ledger.module.css'
import { useStore } from '../lib/store'
import { ApiError } from '../lib/api'
import { vizIndex } from '../canvas/vizIndex'
import { playProof } from '../canvas/signatures/alive'
import { useAliveFx } from './fx'
import {
  hourSpan,
  levels,
  isoDay,
  rangeCells,
  scoreLine,
  SOURCE_NAMES,
  sourceOrder,
  TRACK_NAMES,
  useDay,
  useRangeNumbers,
  useSources,
  useWitnesses,
  witnessLine,
  type ActivitySource,
  type DayItem,
} from './live'
import { longDay } from './model'
import l from './live.module.css'

// ---------------------------------------------------------------- Range numbers

/** RANGE · BRIDGES · TRANSFERS as three numbers with a plain line each (19 §3, no rating). */
export function RangeNumbers({ compact = false }: { compact?: boolean }): ReactElement | null {
  const data = useRangeNumbers((st) => st.data)
  const error = useRangeNumbers((st) => st.error)
  useEffect(() => {
    void useRangeNumbers.getState().load()
  }, [])
  if (error !== null) return <p className={l.note}>Range numbers could not be read. {error}</p>
  if (data === null) return null
  if (!data.classified)
    return <p className={l.note}>Range shows once your entries have fields. The field pass runs at night.</p>
  return (
    <div className={`${l.range} ${compact ? l.rangeCompact : ''}`} role="list" aria-label="Range numbers">
      {rangeCells(data).map((c) => (
        <div key={c.label} className={l.rangeCell} role="listitem">
          <span className={l.rangeLabel}>{c.label}</span>
          <span className={l.rangeValue}>{c.value}</span>
          <span className={l.rangeLine}>{c.line}</span>
        </div>
      ))}
    </div>
  )
}

// ---------------------------------------------------------------- witnesses

/** A small seal with 0–5 strokes (17 B3). */
export function SealStrokes({ score, size = 22 }: { score: number; size?: number }): ReactElement {
  const c = size / 2
  const r = size / 2 - 5
  return (
    <svg
      width={size}
      height={size}
      viewBox={`0 0 ${String(size)} ${String(size)}`}
      role="img"
      aria-label={`Evidence strength ${String(score)} of 5`}
      className={l.strokes}
    >
      <circle cx={c} cy={c} r={r} fill="none" stroke="currentColor" strokeWidth={1} />
      {Array.from({ length: 5 }, (_, k) => {
        // five strokes on the upper half of the ring, from left to right
        const a = Math.PI + (k + 0.5) * (Math.PI / 5)
        return (
          <line
            key={k}
            x1={c + Math.cos(a) * (r + 1)}
            y1={c + Math.sin(a) * (r + 1)}
            x2={c + Math.cos(a) * (r + 4.5)}
            y2={c + Math.sin(a) * (r + 4.5)}
            stroke="currentColor"
            strokeWidth={1.25}
            opacity={k < score ? 1 : 0.2}
          />
        )
      })}
      {score > 0 ? <circle cx={c} cy={c} r={1.5} fill="currentColor" /> : null}
    </svg>
  )
}

/** The witnesses of an entry: strength 0–5 with its reason, the list, and "Prove this entry". */
export function WitnessBody({ seq, excerpt }: { seq: number; excerpt: string }): ReactElement {
  const w = useWitnesses((st) => st.bySeq[seq])
  const [saving, setSaving] = useState(false)
  const [error, setError] = useState<string | null>(null)
  const note = useAliveFx((st) => st.proofNote)
  const btn = useRef<HTMLButtonElement>(null)
  useEffect(() => {
    void useWitnesses.getState().load(seq)
  }, [seq])
  const prove = async (): Promise<void> => {
    setSaving(true)
    setError(null)
    try {
      const t = window.__CORTEX_API__
      const res = await fetch(`${t?.url ?? ''}/api/proof/${String(seq)}`, {
        headers: t?.token === undefined ? {} : { 'x-cortex-token': t.token },
      })
      if (!res.ok) throw new ApiError('PROOF', `The proof could not be made (HTTP ${String(res.status)}).`)
      const file =
        /filename="([^"]+)"/.exec(res.headers.get('content-disposition') ?? '')?.[1] ??
        `proof-${String(seq)}.zip`
      const r = btn.current?.getBoundingClientRect()
      const from: [number, number] =
        r === undefined ? [window.innerWidth / 2, window.innerHeight / 2] : [r.left, r.top]
      const e = vizIndex.engine
      if (e !== null) playProof(e, excerpt, from, file)
      else useAliveFx.setState({ proofNote: `Proof saved · ${file}` })
    } catch (e) {
      setError(e instanceof Error ? e.message : 'The proof could not be made.')
    } finally {
      setSaving(false)
    }
  }
  return (
    <div className={l.witness}>
      {w === undefined ? null : (
        <>
          <div className={l.score}>
            <SealStrokes score={w.score} />
            <span className={l.scoreValue}>{String(w.score)} / 5</span>
          </div>
          <p className={l.note}>{scoreLine(w)}</p>
          {w.witnesses.length === 0 ? (
            <p className={l.note}>No independent witness yet.</p>
          ) : (
            <ul className={l.wlist} aria-label="Witnesses">
              {w.witnesses.map((x, i) => {
                const t = witnessLine(x)
                return (
                  <li key={`${x.kind}${String(i)}`} className={l.wrow}>
                    <span className={x.valid === true ? l.wOk : x.valid === false ? l.wBad : l.wOpen}>
                      {x.valid === true ? '✓' : x.valid === false ? '✕' : '·'}
                    </span>
                    <span className={l.wWhat}>{t.what}</span>
                    <span className={l.wState}>{t.state}</span>
                    {t.detail === '' ? null : <span className={l.wDetail}>{t.detail}</span>}
                  </li>
                )
              })}
            </ul>
          )}
        </>
      )}
      <div className={l.proveRow}>
        <button
          ref={btn}
          type="button"
          className={page.ghost}
          disabled={saving}
          onClick={() => {
            void prove()
          }}
        >
          {saving ? 'Making the proof…' : 'Prove this entry'}
        </button>
        {note === null ? null : <span className={l.mono}>{note}</span>}
        {error === null ? null : (
          <span className={l.note} role="alert">
            {error}
          </span>
        )}
      </div>
    </div>
  )
}

// ---------------------------------------------------------------- activity sources (Bring-in hub)

function when(ms: number | null): string {
  if (ms === null) return 'not read yet'
  const d = new Date(ms)
  return `read ${d.toLocaleDateString('en-GB', { day: 'numeric', month: 'short' })} ${d.toLocaleTimeString('en-GB', { hour: '2-digit', minute: '2-digit' })}`
}

function SourceRow({ src }: { src: ActivitySource }): ReactElement {
  const busy = useSources((st) => st.busy)
  const n = SOURCE_NAMES[src.source] ?? { name: src.source, how: '' }
  const later = !src.available
  return (
    <li className={l.srow} data-later={later ? '' : undefined}>
      <div className={l.sname}>
        <span className={l.sTitle}>{n.name}</span>
        <span className={l.sState}>
          {later ? 'NOT BUILT YET' : src.enabled ? 'ON' : src.paused_since !== null ? 'PAUSED' : 'OFF'}
        </span>
      </div>
      <div className={l.sHow}>
        <span>{n.how}</span>
        <span className={l.mono}>
          {later
            ? (n.later ?? '')
            : `${src.records.toLocaleString('en-US')} entries · ${when(src.last_read_at)} · keep ${src.retention_days === null ? 'forever' : `${String(src.retention_days)} days`}`}
        </span>
      </div>
      <div className={page.seg} role="group" aria-label={`${n.name} on or off`}>
        {[false, true].map((on) => (
          <button
            key={String(on)}
            type="button"
            aria-pressed={src.enabled === on}
            disabled={later || busy !== null}
            onClick={() => {
              if (src.enabled !== on) void useSources.getState().set(src.source, on)
            }}
          >
            {on ? 'On' : 'Off'}
          </button>
        ))}
      </div>
    </li>
  )
}

function ImapRow({ mailOn }: { mailOn: boolean }): ReactElement {
  const imap = useSources((st) => st.imap)
  const busy = useSources((st) => st.busy)
  const a = imap?.account ?? null
  const [host, setHost] = useState('')
  const [user, setUser] = useState('')
  const [mailbox, setMailbox] = useState('INBOX')
  const [password, setPassword] = useState('')
  return (
    <li className={l.srow}>
      <div className={l.sname}>
        <span className={l.sTitle}>IMAP</span>
        <span className={l.sState}>{a === null ? 'NOT SET UP' : 'READ ONLY'}</span>
      </div>
      <div className={l.sHow}>
        <span>
          Reads a mailbox without changing it: nothing is marked read, moved or deleted. The password stays in
          your keychain.
        </span>
        {a === null ? (
          <form
            className={l.imapForm}
            onSubmit={(e) => {
              e.preventDefault()
              void useSources.getState().setImap({ host, user, mailbox, password })
              setPassword('')
            }}
          >
            <input
              aria-label="IMAP server"
              placeholder="imap.example.com"
              value={host}
              onChange={(e) => {
                setHost(e.target.value)
              }}
            />
            <input
              aria-label="User"
              placeholder="you@example.com"
              value={user}
              onChange={(e) => {
                setUser(e.target.value)
              }}
            />
            <input
              aria-label="Mailbox"
              value={mailbox}
              onChange={(e) => {
                setMailbox(e.target.value)
              }}
            />
            <input
              aria-label="Password (goes to the keychain)"
              type="password"
              placeholder="app password"
              value={password}
              onChange={(e) => {
                setPassword(e.target.value)
              }}
            />
            <button
              type="submit"
              className={page.button}
              disabled={host === '' || user === '' || busy !== null}
            >
              Save
            </button>
          </form>
        ) : (
          <span className={l.mono}>
            {a.user} · {a.host}:{String(a.port)} · {a.mailbox}
            {imap?.last_uid == null ? '' : ` · read up to message ${String(imap.last_uid)}`}
          </span>
        )}
      </div>
      <button
        type="button"
        className={page.button}
        disabled={a === null || !mailOn || busy !== null}
        title={mailOn ? undefined : 'Switch e-mail on first'}
        onClick={() => {
          void useSources.getState().readImap()
        }}
      >
        Read new mail
      </button>
    </li>
  )
}

/** "Activity" in the Bring-in hub: each source on its own, off by default (17 A). */
export function ActivitySources(): ReactElement {
  const sources = useSources((st) => st.sources)
  const error = useSources((st) => st.error)
  const note = useSources((st) => st.note)
  useEffect(() => {
    void useSources.getState().load()
  }, [])
  // only what this version can read has a row: five greyed "NOT BUILT YET" rows were the first thing a
  // buyer read on Sources (critic 7A round 2, finding 3); the rest is named once, quietly (D-119)
  const all = sourceOrder(sources)
  const list = all.filter((x) => x.available)
  const coming = all.filter((x) => !x.available).map((x) => SOURCE_NAMES[x.source]?.name ?? x.source)
  const mailOn = sources.find((x) => x.source === 'email')?.enabled === true
  return (
    <div>
      <p className={l.note}>
        Beside your AI chats: each source is off until you switch it on. Switching is written into the ledger;
        a pause leaves a dated gap.
      </p>
      <ul className={l.srows}>
        {list.map((src) => (
          <SourceRow key={src.source} src={src} />
        ))}
        {list.length === 0 ? null : <ImapRow mailOn={mailOn} />}
      </ul>
      {coming.length === 0 ? null : (
        <p className={l.note} data-coming="">
          In a later version: {coming.join(', ')}.
        </p>
      )}
      {note === null ? null : (
        <p className={l.mono} role="status">
          {note}
        </p>
      )}
      {error === null ? null : (
        <p className={l.note} role="alert">
          {error}
        </p>
      )}
    </div>
  )
}

// ---------------------------------------------------------------- Day view

function clock(ms: number): string {
  return new Date(ms).toLocaleTimeString('en-GB', { hour: '2-digit', minute: '2-digit' })
}

function addDays(iso: string, n: number): string {
  const d = new Date(`${iso}T12:00:00`)
  d.setDate(d.getDate() + n)
  return isoDay(d.getTime())
}

/** Review → Day: one day as a time line with every trace on its own track, on the same clock; the
 *  tracks turn in space by drag or the arrow keys (16: every graphic turns). */
export function DayBody(): ReactElement {
  const day = useDay((st) => st.day)
  const data = useDay((st) => st.data)
  const error = useDay((st) => st.error)
  // `#page=day&turn=yaw,pitch` opens the day already turned (screenshots)
  const [turn, setTurn] = useState<[number, number]>(() => {
    const t = new URLSearchParams(window.location.hash.slice(1)).get('turn')
    if (t === null) return [0, 0]
    const [y, x] = t.split(',').map(Number)
    return [y ?? 0, x ?? 0]
  })
  const drag = useRef<[number, number] | null>(null)
  useEffect(() => {
    const h = new URLSearchParams(window.location.hash.slice(1))
    const d = h.get('day')
    void useDay.getState().load(d !== null && /^\d{4}-\d{2}-\d{2}$/.test(d) ? d : undefined)
  }, [])
  const [lo, hi] = data === null ? [8, 18] : hourSpan(data)
  const start = new Date(`${day}T00:00:00`).getTime() + lo * 3_600_000
  const span = (hi - lo) * 3_600_000
  const x = (ms: number): number => Math.min(100, Math.max(0, ((ms - start) / span) * 100))
  const shown = data?.tracks.filter((t) => t.items.length > 0 || t.track === 'chats') ?? []
  const total = data?.tracks.reduce((a, t) => a + t.items.length, 0) ?? 0
  const depth = Math.min(1, (Math.abs(turn[0]) + Math.abs(turn[1])) / 20)
  return (
    <div className={l.dayBody}>
      <div className={l.dayBar}>
        <div className={page.seg}>
          <button type="button" onClick={() => void useDay.getState().load(addDays(day, -1))}>
            ← Day before
          </button>
          <button type="button" onClick={() => void useDay.getState().load(isoDay(Date.now()))}>
            Today
          </button>
          <button type="button" onClick={() => void useDay.getState().load(addDays(day, 1))}>
            Day after →
          </button>
        </div>
        <span className={l.mono}>
          {String(total)} traces · {shown.filter((t) => t.items.length > 0).length} tracks · drag or ← → ↑ ↓
          to turn · 0 to face it
        </span>
      </div>
      {error === null ? null : (
        <p className={l.note} role="alert">
          {error}
        </p>
      )}
      {data !== null && total === 0 ? (
        <p className={l.note}>Nothing on this day. Switched-off sources do not show.</p>
      ) : null}
      <div
        className={l.stage}
        tabIndex={0}
        role="slider"
        aria-roledescription="turnable time line"
        aria-valuemin={-60}
        aria-valuemax={60}
        aria-valuenow={Math.round(turn[0])}
        aria-valuetext={`turned ${String(Math.round(turn[0]))}° sideways, ${String(Math.round(turn[1]))}° down`}
        aria-label={`The day ${longDay(day)} as a time line`}
        onPointerDown={(e) => {
          drag.current = [e.clientX, e.clientY]
          e.currentTarget.setPointerCapture(e.pointerId)
        }}
        onPointerMove={(e) => {
          if (drag.current === null) return
          const [x0, y0] = drag.current
          drag.current = [e.clientX, e.clientY]
          setTurn(([a, b]) => [
            Math.max(-60, Math.min(60, a + (e.clientX - x0) * 0.3)),
            Math.max(-10, Math.min(65, b - (e.clientY - y0) * 0.3)),
          ])
        }}
        onPointerUp={() => {
          drag.current = null
        }}
        onKeyDown={(e) => {
          const k: Record<string, [number, number]> = {
            ArrowLeft: [-15, 0],
            ArrowRight: [15, 0],
            ArrowUp: [0, 10],
            ArrowDown: [0, -10],
          }
          const d = k[e.key]
          if (d !== undefined) {
            e.preventDefault()
            setTurn(([a, b]) => [
              Math.max(-60, Math.min(60, a + d[0])),
              Math.max(-10, Math.min(65, b + d[1])),
            ])
          } else if (e.key === '0') setTurn([0, 0])
        }}
      >
        <div
          className={l.plane}
          style={{ transform: `rotateX(${String(turn[1])}deg) rotateY(${String(turn[0])}deg)` }}
        >
          <div className={l.hours} aria-hidden="true">
            {Array.from({ length: hi - lo + 1 }, (_, i) => (
              <span key={i} className={l.hour} style={{ left: `${String((i / (hi - lo)) * 100)}%` }}>
                {String(lo + i).padStart(2, '0')}:00
              </span>
            ))}
          </div>
          {shown.map((t, ti) => (
            <div
              key={t.track}
              className={l.track}
              // facing the day the tracks lie in one plane (one clock for all); turned, they stand apart in depth
              style={{ transform: `translateZ(${String(-ti * 28 * depth)}px)` }}
              aria-label={`${TRACK_NAMES[t.track] ?? t.track}: ${String(t.items.length)}`}
            >
              <span className={l.trackName}>
                {TRACK_NAMES[t.track] ?? t.track}{' '}
                <span className={l.trackCount}>{String(t.items.length)}</span>
              </span>
              <div className={l.lane}>
                {Array.from({ length: hi - lo + 1 }, (_, i) => (
                  <span key={i} className={l.tick} style={{ left: `${String((i / (hi - lo)) * 100)}%` }} />
                ))}
                {levels(t.items.map((it) => x(it.at))).map((lv, k) => {
                  const it = t.items[k]
                  if (it === undefined) return null
                  return (
                    <Mark
                      key={it.id}
                      it={it}
                      left={x(it.at)}
                      right={it.until === undefined ? null : x(it.until)}
                      level={lv}
                    />
                  )
                })}
              </div>
            </div>
          ))}
        </div>
      </div>
    </div>
  )
}

const LEVEL = [l.markUp, l.markDown, l.markUp2, l.markDown2]

function Mark({
  it,
  left,
  right,
  level,
}: {
  it: DayItem
  left: number
  right: number | null
  level: number
}): ReactElement {
  const line = (it.line ?? '').replace(/^Subject: /, '')
  return (
    <button
      type="button"
      className={`${l.mark} ${it.author === 'human' ? l.markHuman : it.author === 'quoted' ? l.markQuoted : ''}`}
      style={{
        left: `${String(left)}%`,
        width: right === null ? undefined : `${String(Math.max(0.5, right - left))}%`,
      }}
      title={`${clock(it.at)} · ${line}`}
      onClick={() => {
        if (it.id.startsWith('rec_')) void useStore.getState().select(it.id)
      }}
    >
      <span className={`${l.markLabel} ${LEVEL[level] ?? ''} ${left > 72 ? l.markLeft : ''}`}>
        <span className={l.markTime}>{clock(it.at)}</span> {line.length > 40 ? `${line.slice(0, 39)}…` : line}
      </span>
    </button>
  )
}
