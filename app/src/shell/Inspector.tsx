// Zone D (spec/08 §4.7, §5.0, §3.24): the selected entry with its seal, both dates, ledger position and text.
import { WitnessBody } from '../alive/LiveParts'
import { useEffect, useState, type ReactElement, type ReactNode } from 'react'
import { AuthorMark, Icon, Seal, sealWord, type SealState } from '../design/icons'
import { clientName, day, groups, time } from '../lib/format'
import type { LedgerEntry } from '../lib/api'
import { useNav } from '../lib/nav'
import { useStore } from '../lib/store'
import { ContextMenu } from '../carry/CarryMenu'
import { useCarry } from '../carry/store'
import {
  authorLabel,
  blockSeal as dayBlockSeal,
  contentLabel,
  dayLabel,
  entrySealState,
  entrySealTitle,
  locateSeq,
  opLabel,
} from '../ledger/model'
import { useLedger } from '../ledger/store'
import { entrySeal, sealTitle, sourceLabel } from './Canvas'
import { ForgetEntry } from './Forget'
import s from './shell.module.css'

/** The conversation of an entry: its title, and "Carry over…" in its context menu and as a link
 *  (spec 25 §5: the person points at the conversation; nothing is guessed). */
function ConversationLink({ title, id }: { title: string; id: string | null }): ReactElement {
  const [menu, setMenu] = useState<{ x: number; y: number; row: { top: number; bottom: number } } | null>(
    null,
  )
  const carry = (): void => {
    if (id !== null) void useCarry.getState().open(id)
  }
  return (
    <>
      {id === null ? (
        <span className={`${s.clamp2} ${s.ghost} ${s.convValue}`} title={`Conversation titled “${title}”`}>
          “{title}”
        </span>
      ) : (
        <button
          type="button"
          className={`${s.clamp2} ${s.ghost} ${s.convValue}`}
          title={`Conversation titled “${title}” · right-click for more`}
          aria-haspopup="menu"
          onContextMenu={(e) => {
            e.preventDefault()
            // the menu opens beside the whole value (title and "Carry over…"), covering neither
            const r = (e.currentTarget.parentElement ?? e.currentTarget).getBoundingClientRect()
            setMenu({ x: e.clientX, y: e.clientY, row: { top: r.top, bottom: r.bottom } })
          }}
          onKeyDown={(e) => {
            // ⇧F10 or the context-menu key at the focus (08 §3.20)
            if ((e.shiftKey && e.key === 'F10') || e.key === 'ContextMenu') {
              e.preventDefault()
              const r = (e.currentTarget.parentElement ?? e.currentTarget).getBoundingClientRect()
              setMenu({ x: r.left, y: r.bottom, row: { top: r.top, bottom: r.bottom } })
            }
          }}
        >
          “{title}”
        </button>
      )}
      {id !== null ? (
        <button
          type="button"
          className={`${s.ghost} ${s.propLink}`}
          title="Take this conversation to another AI"
          onClick={carry}
        >
          Carry over…
        </button>
      ) : null}
      {menu !== null ? (
        <ContextMenu
          x={menu.x}
          y={menu.y}
          row={menu.row}
          items={[{ label: 'Carry over…', onSelect: carry }]}
          onClose={() => {
            setMenu(null)
          }}
        />
      ) : null}
    </>
  )
}

function Prop({
  label,
  children,
  mono,
  top,
  hint,
}: {
  label: string
  children: ReactNode
  mono?: boolean
  top?: boolean
  hint?: string
}): ReactElement {
  return (
    <div className={`${s.prop} ${top === true ? s.propTop : ''}`} title={hint}>
      <span className="label">{label}</span>
      <span className={mono === true ? s.propMono : undefined}>{children}</span>
    </div>
  )
}

/** Collapsible section head with a chevron (08 §3.7). */
function Section({ title, children }: { title: string; children: ReactNode }): ReactElement {
  const [open, setOpen] = useState(true)
  return (
    <>
      <button
        className={`${s.inspSection} label`}
        aria-expanded={open}
        onClick={() => {
          setOpen(!open)
        }}
      >
        <span className={s.sectionTitle}>{title}</span>
        <span className={open ? undefined : s.chevClosed}>
          <Icon name={open ? 'chevronDown' : 'chevronRight'} size={12} />
        </span>
      </button>
      {open ? <div className={s.props}>{children}</div> : null}
    </>
  )
}

/** Block seal of 08 §3.18: full only when stamped, hollow when only sealed on this Mac. A pending
 * stamp (half disc) needs the stamp state, which the record detail does not carry yet. */
function blockSeal(status: string | null): { state: SealState; text: string; hint: string } {
  // texts are the literal tooltips of 08 §3.18
  if (status === 'stamped')
    return { state: 'verified', text: 'Stamped', hint: 'The day this entry was sealed is stamped publicly.' }
  if (status === 'sealed')
    return {
      state: 'unverified',
      text: 'Sealed on this Mac · not stamped yet',
      hint: 'The day this entry was sealed is closed on this Mac; no public stamp yet.',
    }
  return {
    state: 'open',
    text: 'Open · seals at midnight',
    hint: 'The day block is the day this entry was sealed, not the day it was written.',
  }
}

/** `2026-12-02` → `2 Dec 2026` (08 §5). */
function blockDay(iso: string | null): string {
  if (iso === null) return '–'
  const [y, m, dd] = iso.split('-').map(Number)
  if (y === undefined || m === undefined || dd === undefined) return iso
  return day(new Date(y, m - 1, dd).getTime())
}

/** A ledger entry that seals no record (genesis, capture events, tombstones, forgotten entries):
 * the same proof rows as a record, read from the ledger itself (08 §5.12 → inspector). */
function EntryInspector({ e }: { e: LedgerEntry }): ReactElement {
  const days = useLedger((st) => st.data?.days)
  const verify = useLedger((st) => st.data?.last_verify)
  const at = days === undefined ? null : locateSeq(days, e.seq)
  const block = at === null ? undefined : days?.[at.day]
  const broken = verify?.broken_seqs.includes(e.seq) === true
  const state = entrySealState(e, broken)
  const bs = block === undefined ? null : dayBlockSeal(block, verify?.first_bad_seq ?? null)
  const what =
    e.object === 'system'
      ? 'System event'
      : e.object === 'tombstone'
        ? 'Tombstone'
        : e.forgotten
          ? 'Forgotten'
          : e.object
  const meta = [what, day(e.sealed_at), `#${String(e.seq)}`]
  // an event is named by its reason; what it sealed with it (key=value lines) is its text
  const event = e.object === 'system' || e.object === 'tombstone'
  const title = event ? (e.reason ?? e.object).replace(/_/g, ' ') : contentLabel(e).text
  const sealedText = event && !e.forgotten && e.hidden === null ? (e.content ?? '') : ''
  return (
    <aside className={s.inspector} aria-label="Inspector">
      <div className={s.inspHead}>
        <div className={`${s.inspTitle} selectable`} dir="auto">
          {title}
        </div>
        <button
          aria-label="Close"
          title="Close"
          onClick={() => {
            useLedger.getState().select(null)
          }}
        >
          <Icon name="close" />
        </button>
      </div>
      <div className={s.inspMeta}>
        {meta.map((m, i) => (
          <span key={String(i)}>
            {m}
            {i < meta.length - 1 ? '\u00a0·' : ''}
          </span>
        ))}
      </div>
      <Section title="Proof">
        <Prop label="Seal">
          <Seal state={state} size={12} title={entrySealTitle(e, state)} />
          <span className={`${s.propMono} ${s.caps}`}>{sealWord(state)}</span>
          <span className={s.propNote}>
            {state === 'broken'
              ? 'the chain does not hold here'
              : state === 'forgotten'
                ? 'content removed, hash kept'
                : e.verified
                  ? 'sealed live, the time is proven'
                  : 'imported, date not proven'}
          </span>
        </Prop>
        <Prop label="Sealed" mono>
          {day(e.sealed_at)} {time(e.sealed_at)}
        </Prop>
        <Prop label="Claimed">
          {e.claimed_at === null ? (
            'Same as sealed'
          ) : (
            <>
              <span className={s.propMono}>
                {day(e.claimed_at)} {time(e.claimed_at)}
              </span>
              <span className={s.propNote}>not proven</span>
            </>
          )}
        </Prop>
        {block !== undefined && bs !== null ? (
          <Prop label="Day block" hint="The day block is the day this entry was sealed.">
            <Seal state={bs.state} size={12} title={bs.title} />
            <span className={s.propMono}>{dayLabel(block.day)}</span>
            <span className={s.propNote}>{bs.title}</span>
          </Prop>
        ) : null}
        <Prop label="Ledger seq" mono hint="Position of this entry in the sealed ledger.">
          #{String(e.seq)} · {opLabel(e)}
        </Prop>
        <Prop label="Entry hash" mono top>
          <span className="selectable">{groups(e.hash)}</span>
        </Prop>
      </Section>
      <Section title="Properties">
        <Prop label="Author">{authorLabel(e)}</Prop>
        <Prop label="Kind">
          {e.reason === null ? e.object : `${e.object} · ${e.reason.replace(/_/g, ' ')}`}
        </Prop>
        <Prop label="Entry" mono top>
          <span className="selectable">{e.entry_id}</span>
        </Prop>
      </Section>
      {sealedText !== '' ? (
        <>
          <div className={`${s.inspSection} label`}>Sealed text</div>
          <div className={`${s.body} ${s.propMono} selectable`}>{sealedText.split(' ').join('\n')}</div>
        </>
      ) : null}
    </aside>
  )
}

export function Inspector(): ReactElement {
  const d = useStore((st) => st.detail)
  const selected = useStore((st) => st.selectedId)
  const select = useStore((st) => st.select)
  const entry = useLedger((st) => st.selEntry)
  const page = useNav((st) => st.page)
  const ledger = useLedger((st) => st.data)

  useEffect(() => {
    const onKey = (e: KeyboardEvent): void => {
      // closes a record and lets go of a ledger row alike
      if (e.key === 'Escape' && !(e.target instanceof HTMLInputElement)) useLedger.getState().select(null)
    }
    window.addEventListener('keydown', onKey)
    return () => {
      window.removeEventListener('keydown', onKey)
    }
  }, [select])

  if (selected === null && entry !== null) return <EntryInspector e={entry} />
  if (selected === null || d === null) {
    return (
      <aside className={s.inspector} aria-label="Inspector">
        {/* "Loading…" only when loading really takes a moment (200 ms): a one-frame flash of it read
            as a glitch (critic round 9) */}
        <div className={`${s.inspEmpty} ${selected === null ? '' : s.inspLate}`}>
          {selected === null ? 'Select a point, a note or a row to see it here.' : 'Loading…'}
        </div>
      </aside>
    )
  }
  const state = entrySeal(d.verified)
  // with the ledger loaded the day block shows its full state (stamp pending, chain broken), as the
  // Ledger table does; otherwise the stored block status
  const ledgerDay = ledger?.days.find((b) => b.day === d.block_day)
  const fromLedger =
    ledgerDay === undefined ? null : dayBlockSeal(ledgerDay, ledger?.last_verify?.first_bad_seq ?? null)
  const block =
    fromLedger === null
      ? blockSeal(d.block_status)
      : {
          state: fromLedger.state,
          text: fromLedger.title,
          hint: 'The day block is the day this entry was sealed.',
        }
  const who = d.author === 'human' ? 'Your words' : d.author === 'machine' ? 'Machine words' : 'Quoted'
  // one provenance line (08 §5.0): {whose words · client} · {date} · {source}
  const whoFull = d.author === 'machine' ? `${who} · ${clientName(d.speaker_name)}` : who
  const src = d.source === 'quick_capture' && d.author === 'machine' ? 'Agent note' : sourceLabel(d.source)
  const meta = [whoFull, day(d.created_at), src]
  const lines = d.text.trim().split('\n')
  const title = lines[0] ?? ''
  const rest = lines.slice(1).join('\n').trim()
  return (
    <aside className={s.inspector} aria-label="Inspector">
      <div className={s.inspHead}>
        <div className={`${s.inspTitle} selectable`} dir="auto">
          {title}
        </div>
        <button
          aria-label="Close"
          title="Close"
          onClick={() => {
            void select(null)
          }}
        >
          <Icon name="close" />
        </button>
      </div>
      <div className={s.inspMeta}>
        {meta.map((m, i) => (
          <span key={String(i)}>
            {m}
            {i < meta.length - 1 ? '\u00a0·' : ''}
          </span>
        ))}
      </div>
      <Section title="Proof">
        <Prop label="Seal">
          <Seal state={state} size={12} title={sealTitle(d.verified, d.sealed_at, d.claimed_at)} />
          <span className={`${s.propMono} ${s.caps}`}>{sealWord(state)}</span>
          <span className={s.propNote}>
            {d.verified ? 'sealed live, the time is proven' : 'imported, date not proven'}
          </span>
        </Prop>
        <Prop label="Sealed" mono>
          {day(d.sealed_at)} {time(d.sealed_at)}
        </Prop>
        <Prop label="Claimed">
          {d.claimed_at === null ? (
            'Same as sealed'
          ) : (
            <>
              <span className={s.propMono}>
                {day(d.claimed_at)} {time(d.claimed_at)}
              </span>
              <span className={s.propNote}>not proven</span>
            </>
          )}
        </Prop>
        <Prop label="Day block" hint={block.hint}>
          <Seal state={block.state} size={12} title={`${block.text}. ${block.hint}`} />
          <span className={s.propMono}>{blockDay(d.block_day)}</span>
          <span className={s.propNote}>{block.text}</span>
        </Prop>
        <Prop
          label="Ledger seq"
          mono
          hint="Position of this entry in the sealed ledger. Not the record ID: the ledger also counts other events."
        >
          #{d.seq === null ? '–' : String(d.seq)} · {d.op ?? ''}
          {d.version > 1 ? ` · version ${String(d.version)}` : ''}
          {d.seq !== null && page !== 'files' ? (
            <button
              className={`${s.ghost} ${s.propLink}`}
              title="Show this entry in Files → Ledger"
              onClick={() => {
                useNav.getState().setPage('files')
                if (d.seq !== null) void useLedger.getState().jumpTo(d.seq)
              }}
            >
              Show in ledger
            </button>
          ) : null}
        </Prop>
        {d.entry_hash !== null ? (
          <Prop label="Entry hash" mono top>
            <span className="selectable">{groups(d.entry_hash)}</span>
          </Prop>
        ) : null}
        {/* the difference in one line, and what cannot be done from here yet (critic, phase 1) */}
        <p className={s.proofHelp}>
          The seal fixes this entry's words. The day block fixes the day they were sealed. Files → Ledger
          checks the whole chain with Verify ledger.
        </p>
      </Section>
      {d.seq !== null ? (
        <Section title="Witnesses">
          <WitnessBody seq={d.seq} excerpt={title.slice(0, 60)} />
        </Section>
      ) : null}
      <Section title="Properties">
        <Prop label="Speaker">
          <AuthorMark author={d.author} client={clientName(d.speaker_name)} />
          {d.author === 'human'
            ? 'Your words'
            : d.author === 'machine'
              ? `Machine words · ${clientName(d.speaker_name)}`
              : 'Quoted'}
          {d.reaction !== null ? ` · ${d.reaction}` : ''}
        </Prop>
        {/* the entry keeps the number of its first version over corrections and their Undo (critic
            round 3: rec_1516 became rec_1517 after an Undo); HISTORY names each version's own */}
        <Prop label="Record" mono>
          {d.versions !== undefined && d.versions.length > 1 ? (d.versions[0]?.short ?? d.short) : d.short}
        </Prop>
        {d.project !== null ? <Prop label="Project">{d.project}</Prop> : null}
        {d.conversation !== null && d.source !== 'quick_capture' ? (
          <Prop label="Conversation">
            <ConversationLink title={d.conversation} id={d.conversation_id ?? null} />
          </Prop>
        ) : null}
        <Prop label="Kind">{d.kind ?? '–'}</Prop>
      </Section>
      {d.context !== undefined && d.context.length > 1 ? (
        <Section title={`Context · ${String(d.context.length - 1)}`}>
          {/* the evidence around the entry: its neighbours in the same conversation (08 §5.0) */}
          {d.context.map((c) => (
            <button
              key={c.id}
              className={`${s.ctxRow} ${c.self ? s.ctxSelf : ''}`}
              aria-current={c.self ? 'true' : undefined}
              disabled={c.self}
              onClick={() => {
                void select(c.id)
              }}
            >
              <AuthorMark
                author={c.author === 'human' ? 'human' : c.author === 'quoted' ? 'quoted' : 'machine'}
              />
              <span className={s.clamp2}>{c.text.trim()}</span>
            </button>
          ))}
        </Section>
      ) : null}
      {d.versions !== undefined && d.versions.length > 1 ? (
        <Section title={`History · ${String(d.versions.length)} versions`}>
          {d.versions.map((v) => (
            <button
              key={v.id}
              className={`${s.ctxRow} ${v.id === d.id ? s.ctxSelf : ''}`}
              disabled={v.id === d.id}
              onClick={() => {
                void select(v.id)
              }}
            >
              <Seal
                state={entrySeal(v.verified)}
                size={12}
                title={sealTitle(v.verified, v.sealed_at, null)}
              />
              <span className={s.propMono}>
                v{String(v.version)}
                {v.short !== undefined ? ` · ${v.short}` : ''} · {day(v.sealed_at)} ·{' '}
                {v.chars.toLocaleString('en-US')} chars
                {v.current ? ' · current' : ''}
              </span>
            </button>
          ))}
        </Section>
      ) : null}
      {rest !== '' || title.length > 80 ? (
        <>
          <div className={`${s.inspSection} label`}>Full text</div>
          <div className={`${s.body} selectable`} dir="auto">
            {d.text.trim()}
          </div>
        </>
      ) : null}
      <ForgetEntry key={d.id} id={d.id} />
    </aside>
  )
}
