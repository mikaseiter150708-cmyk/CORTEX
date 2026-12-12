// Learn → Cards (spec/15 A3–A7): the decks with today's new / learning / due counts (Study, Cram,
// Options, Export), the browser with Anki's search syntax, the statistics, the proposals made from the
// record, and import of `.apkg` / `.colpkg` / CSV. The review itself takes the whole surface
// (ReviewScreen). The tutorial of phase 4 stays the first tab (D-059).
import { useEffect, useRef, useState, type ReactElement } from 'react'
import page from '../ledger/ledger.module.css'
import { ApiError } from '../lib/api'
import {
  downloadExport,
  importCsv,
  importPackage,
  learnApi,
  type Deck,
  type LearnSettings,
  type Options,
} from './api'
import { browseCount, pct, plainFront } from './cards'
import { useCards, type CardsView } from './cardsStore'
import { Proposals } from './Proposals'
import { StatsView } from './StatsView'
import s from './cards.module.css'

const VIEWS: [CardsView, string][] = [
  ['decks', 'Decks'],
  ['browse', 'Browse'],
  ['stats', 'Statistics'],
  ['settings', 'Settings'],
]

function depth(d: Deck): number {
  return d.name.split('::').length - 1
}

function OptionsPanel({ deck, onClose }: { deck: Deck; onClose: () => void }): ReactElement {
  const [o, setO] = useState<Options | null>(null)
  const [msg, setMsg] = useState<string | null>(null)
  useEffect(() => {
    void learnApi
      .options(deck.id)
      .then(setO)
      .catch((e: unknown) => {
        setMsg(e instanceof ApiError ? e.message : 'The options could not be read.')
      })
  }, [deck.id])
  if (o === null) return <div className={s.options}>{msg ?? 'Reading the options…'}</div>
  const save = (body: unknown): void => {
    void learnApi
      .setOptions(deck.id, body)
      .then(() => learnApi.options(deck.id))
      .then(setO)
      .catch((e: unknown) => {
        setMsg(e instanceof ApiError ? e.message : 'Not saved.')
      })
  }
  const op = o.optimize
  return (
    <div className={s.options} role="dialog" aria-label={`Options of ${deck.name}`}>
      <div className={s.optRow}>
        <span className="label">Scheduler</span>
        <div className={page.seg} role="tablist">
          {(['fsrs', 'sm2'] as const).map((a) => (
            <button
              key={a}
              type="button"
              role="tab"
              aria-selected={o.algo === a}
              onClick={() => {
                save({ algo: a })
              }}
            >
              {a === 'fsrs' ? 'FSRS' : 'SM-2'}
            </button>
          ))}
        </div>
      </div>
      <label className={s.optRow}>
        <span className="label">Desired retention · {pct(o.retention)}</span>
        <input
          type="range"
          min={70}
          max={97}
          value={Math.round(o.retention * 100)}
          onChange={(e) => {
            setO({ ...o, retention: Number(e.target.value) / 100 })
          }}
          onMouseUp={(e) => {
            save({ retention: Number(e.currentTarget.value) / 100 })
          }}
          onKeyUp={(e) => {
            save({ retention: Number(e.currentTarget.value) / 100 })
          }}
        />
      </label>
      <label className={s.optRow}>
        <span className="label">New cards per day</span>
        <input
          type="number"
          min={0}
          max={9999}
          defaultValue={o.options.new_per_day}
          onBlur={(e) => {
            save({ options: { ...o.options, new_per_day: Number(e.target.value) } })
          }}
        />
      </label>
      <label className={s.optRow}>
        <span className="label">Reviews per day</span>
        <input
          type="number"
          min={0}
          max={99999}
          defaultValue={o.options.reviews_per_day}
          onBlur={(e) => {
            save({ options: { ...o.options, reviews_per_day: Number(e.target.value) } })
          }}
        />
      </label>
      <label className={s.optRow}>
        <span className="label">Learning steps (minutes)</span>
        <input
          type="text"
          defaultValue={o.options.learn_steps.join(' ')}
          onBlur={(e) => {
            const steps = e.target.value
              .split(/\s+/)
              .map(Number)
              .filter((x) => x > 0)
            save({ options: { ...o.options, learn_steps: steps } })
          }}
        />
      </label>
      <div className={s.optRow}>
        <span className="label">Optimise from your reviews</span>
        <span className={s.muted}>
          {op.reviews >= op.needed
            ? op.log_loss_before !== null && op.log_loss_after !== null
              ? `Last fit: log loss ${op.log_loss_before.toFixed(3)} → ${op.log_loss_after.toFixed(3)}`
              : `${String(op.reviews)} reviews: ready to optimise.`
            : `${String(op.reviews)} of ${String(op.needed)} reviews; optimising starts at ${String(op.needed)}.`}
        </span>
        {/* offered only from the threshold on (critic 8A L13: a dim button at 888 read as offered) */}
        {op.reviews < op.needed ? null : (
          <button
            type="button"
            className={page.ghost}
            onClick={() => {
              setMsg('Optimising…')
              void learnApi
                .optimize(deck.id)
                .then(() => learnApi.options(deck.id))
                .then((n) => {
                  setO(n)
                  setMsg(null)
                })
                .catch((e: unknown) => {
                  setMsg(e instanceof ApiError ? e.message : 'Not optimised.')
                })
            }}
          >
            Optimise
          </button>
        )}
      </div>
      {msg !== null ? <p className={s.muted}>{msg}</p> : null}
      <div className={page.actions}>
        <button type="button" className={page.ghost} onClick={onClose}>
          Close
        </button>
      </div>
    </div>
  )
}

function DeckList(): ReactElement {
  const decks = useCards((st) => st.decks)
  const [open, setOpen] = useState<string | null>(null)
  if (decks === null) return <p className={s.muted}>Reading your decks…</p>
  if (decks.decks.length === 0)
    return (
      <p className={s.muted}>
        No decks yet. Import an Anki package, or let your AI make cards from a note: proposals wait in Review.
      </p>
    )
  return (
    <table className={s.decks}>
      <thead>
        <tr>
          <th>Deck</th>
          <th className={s.num}>New</th>
          <th className={s.num}>Learn</th>
          <th className={s.num}>Due</th>
          <th />
        </tr>
      </thead>
      <tbody>
        {decks.decks.map((d) => (
          <>
            <tr key={d.id} data-deck={d.name}>
              <td style={{ paddingLeft: `${String(8 + depth(d) * 16)}px` }}>
                <button
                  type="button"
                  className={s.deckName}
                  onClick={() => {
                    void useCards.getState().start(d.id, d.name)
                  }}
                >
                  {d.name.split('::').pop()}
                </button>
                {d.filtered ? <span className={s.tag}>filtered</span> : null}
              </td>
              <td className={s.num}>{d.new_count}</td>
              <td className={s.num}>{d.learn_count}</td>
              <td className={s.num}>{d.review_count}</td>
              <td className={s.rowActions}>
                <button
                  type="button"
                  className={page.ghost}
                  onClick={() => {
                    void useCards.getState().start(d.id, d.name)
                  }}
                >
                  Study
                </button>
                <button
                  type="button"
                  className={page.ghost}
                  title="Study without changing the schedule"
                  onClick={() => {
                    void useCards.getState().start(d.id, d.name, true)
                  }}
                >
                  Cram
                </button>
                {d.filtered ? null : (
                  <>
                    <button
                      type="button"
                      className={page.ghost}
                      onClick={() => {
                        setOpen(open === d.id ? null : d.id)
                      }}
                    >
                      Options
                    </button>
                    <button
                      type="button"
                      className={page.ghost}
                      title="Export as an Anki package (.apkg)"
                      onClick={() => {
                        void downloadExport(d)
                      }}
                    >
                      Export
                    </button>
                  </>
                )}
              </td>
            </tr>
            {open === d.id ? (
              <tr key={`${d.id}-o`}>
                <td colSpan={5}>
                  <OptionsPanel
                    deck={d}
                    onClose={() => {
                      setOpen(null)
                    }}
                  />
                </td>
              </tr>
            ) : null}
          </>
        ))}
      </tbody>
    </table>
  )
}

function Browse(): ReactElement {
  const results = useCards((st) => st.results)
  const total = useCards((st) => st.total)
  const all = useCards((st) => st.all)
  const query = useCards((st) => st.query)
  const [q, setQ] = useState(query)
  return (
    <div className={s.browse}>
      <div className={s.searchRow}>
        <input
          className={s.searchInput}
          value={q}
          placeholder='deck:Bio tag:exam is:due prop:ivl>30 "Mitochondria"'
          aria-label="Search cards"
          onChange={(e) => {
            setQ(e.target.value)
          }}
          onKeyDown={(e) => {
            if (e.key === 'Enter') void useCards.getState().search(q)
          }}
        />
        <button
          type="button"
          className={page.ghost}
          onClick={() => {
            void useCards.getState().search(q)
          }}
        >
          Search
        </button>
        <button
          type="button"
          className={page.ghost}
          title="A temporary stack from this search"
          onClick={() => {
            const name = `Filtered · ${q.trim() || 'all'}`
            void learnApi
              .createFiltered(name, q, true)
              .then(() => useCards.getState().load())
              .then(() => {
                useCards.getState().setView('decks')
              })
          }}
        >
          Make filtered deck
        </button>
      </div>
      <p className={s.muted}>{browseCount(total, all)}</p>
      <table className={s.decks}>
        <thead>
          <tr>
            <th>Front</th>
            <th>Deck</th>
            <th>State</th>
            <th className={s.num}>Interval</th>
            <th className={s.num}>Stability</th>
            <th className={s.num}>Lapses</th>
          </tr>
        </thead>
        <tbody>
          {results.map((r) => (
            <tr key={r.id} data-suspended={r.suspended || undefined}>
              <td className={s.browseFront} title={plainFront(r.front)}>
                {plainFront(r.front)}
              </td>
              <td>{r.deck}</td>
              <td>
                {r.state}
                {r.leech ? ' · leech' : ''}
                {r.suspended ? ' · suspended' : ''}
              </td>
              <td className={s.num}>{r.state === 'new' ? '–' : `${String(Math.round(r.interval_days))}d`}</td>
              <td className={s.num}>{r.stability === null ? '–' : `${r.stability.toFixed(1)}d`}</td>
              <td className={s.num}>{r.lapses}</td>
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  )
}

function ImportButtons(): ReactElement {
  const file = useRef<HTMLInputElement>(null)
  const [msg, setMsg] = useState<string | null>(null)
  return (
    <>
      <input
        ref={file}
        type="file"
        accept=".apkg,.colpkg,.csv,.tsv,.txt"
        hidden
        onChange={(e) => {
          const f = e.target.files?.[0]
          if (f === undefined) return
          setMsg(`Importing ${f.name}…`)
          const done = (text: string): void => {
            setMsg(text)
            void useCards.getState().load()
          }
          const lower = f.name.toLowerCase()
          if (lower.endsWith('.apkg') || lower.endsWith('.colpkg')) {
            void importPackage(f)
              .then((r) => {
                done(
                  `Imported ${String(Number(r['cards'] ?? 0))} cards, ${String(Number(r['reviews'] ?? 0))} reviews, ${String(Number(r['media'] ?? 0))} media files.`,
                )
              })
              .catch((err: unknown) => {
                setMsg(err instanceof ApiError ? err.message : 'The import failed.')
              })
          } else {
            void f
              .text()
              .then((t) => importCsv(t, f.name, f.name.replace(/\.[^.]+$/, ''), false))
              .then(() => {
                done(`Imported ${f.name}.`)
              })
              .catch((err: unknown) => {
                setMsg(err instanceof ApiError ? err.message : 'The import failed.')
              })
          }
          e.target.value = ''
        }}
      />
      <button type="button" className={page.ghost} onClick={() => file.current?.click()}>
        Import…
      </button>
      <button
        type="button"
        className={page.ghost}
        onClick={() => {
          const name = window.prompt('Name of the new deck (use :: for subdecks)')
          if (name === null || name.trim() === '') return
          void learnApi.createDeck(name).then(() => useCards.getState().load())
        }}
      >
        New deck
      </button>
      {msg !== null ? <span className={s.muted}>{msg}</span> : null}
    </>
  )
}

function SettingsView(): ReactElement {
  const [st, setSt] = useState<LearnSettings | null>(null)
  const [msg, setMsg] = useState<string | null>(null)
  useEffect(() => {
    void learnApi
      .settings()
      .then(setSt)
      .catch((e: unknown) => {
        setMsg(e instanceof ApiError ? e.message : 'The settings could not be read.')
      })
  }, [])
  if (st === null) return <p className={s.muted}>{msg ?? 'Reading the settings…'}</p>
  const save = (body: unknown): void => {
    void learnApi
      .setSettings(body)
      .then(() => learnApi.settings())
      .then(setSt)
      .catch((e: unknown) => {
        setMsg(e instanceof ApiError ? e.message : 'Not saved.')
      })
  }
  return (
    <div className={s.options}>
      <label className={s.optRow}>
        <span>Day starts at (hour)</span>
        <input
          type="number"
          min={0}
          max={23}
          defaultValue={st.rollover_hour}
          onBlur={(e) => {
            save({ rollover_hour: Number(e.target.value) })
          }}
        />
      </label>
      <label className={s.optRow}>
        <span>Learn my lessons</span>
        <input
          type="checkbox"
          checked={st.lessons_to_cards}
          onChange={(e) => {
            save({ lessons_to_cards: e.target.checked })
          }}
        />
        <span className={s.muted}>Your AI may propose cards from your lessons.</span>
      </label>
      <label className={s.optRow}>
        <span>AnkiConnect-compatible API</span>
        <input
          type="checkbox"
          checked={st.ankiconnect.enabled}
          onChange={(e) => {
            save({ ankiconnect: { enabled: e.target.checked, port: st.ankiconnect.port } })
          }}
        />
        <span className={s.muted}>
          {st.ankiconnect.enabled
            ? `On 127.0.0.1:${String(st.ankiconnect.port)} · key ${st.ankiconnect_key ?? '–'}`
            : 'Off. Tools that talk to Anki can use CORTEX when it is on.'}
        </span>
      </label>
      <p className={s.muted}>Supported actions: {st.ankiconnect_actions.join(', ')}.</p>
      {msg !== null ? <p className={s.muted}>{msg}</p> : null}
    </div>
  )
}

export function CardsTab(): ReactElement {
  const view = useCards((st) => st.view)
  const error = useCards((st) => st.error)
  const due = useCards((st) => st.decks?.due ?? 0)
  useEffect(() => {
    void useCards.getState().load()
    void useCards.getState().loadProposals()
  }, [])
  return (
    <div className={s.cards}>
      <div className={s.cardsBar}>
        <div className={page.seg} role="tablist" aria-label="Cards">
          {VIEWS.map(([v, l]) => (
            <button
              key={v}
              type="button"
              role="tab"
              aria-selected={view === v}
              onClick={() => {
                useCards.getState().setView(v)
              }}
            >
              {l}
            </button>
          ))}
        </div>
        <span className={s.muted} data-due>
          {due === 0 ? 'Nothing due today.' : `${String(due)} due today`}
        </span>
        <div className={s.grow} />
        <ImportButtons />
      </div>
      {error !== null ? (
        <p className={s.muted} role="alert">
          {error}
        </p>
      ) : null}
      {view === 'decks' ? (
        <>
          <DeckList />
          <Proposals />
        </>
      ) : null}
      {view === 'browse' ? <Browse /> : null}
      {view === 'stats' ? <StatsView /> : null}
      {view === 'settings' ? <SettingsView /> : null}
    </div>
  )
}
