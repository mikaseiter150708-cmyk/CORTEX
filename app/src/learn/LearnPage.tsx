// Learn (08 §5.17): tabs Tutorial · Cards · Shortcuts. The tutorial "Talk to it" runs on the built-in
// demo record in a mode of its own: a step list (240 wide) floats on the left of the Brain, Your AI is
// open on the right; each step has its sentence as "Try it" and one sentence on what happens.
// Cards is the spaced repetition of spec/15 Part A (decks, review, statistics, proposals, Anki
// packages); it opens first once the person has cards (D-059). The review takes the whole surface.
import { useEffect, useState, type ReactElement } from 'react'
import page from '../ledger/ledger.module.css'
import { SHORTCUTS } from './cards'
import { CardsTab } from './CardsTab'
import { useCards } from './cardsStore'
import { DONE_TEXT, STEPS } from './model'
import { ReviewScreen } from './ReviewScreen'
import { useTutorial } from './store'
import { useNav } from '../lib/nav'
import cs from './cards.module.css'
import s from './learn.module.css'

const TABS = ['Tutorial', 'Cards', 'Shortcuts'] as const
type Tab = (typeof TABS)[number]

function StepList({ live }: { live: boolean }): ReactElement {
  const done = useTutorial((st) => st.done)
  // the next step not done yet is open (also when the list mounts again beside the table builder)
  const [at, setAt] = useState(() =>
    Math.max(
      0,
      STEPS.findIndex((_, i) => !done.includes(i)),
    ),
  )
  return (
    <ol className={s.steps}>
      {STEPS.map((st, i) => {
        const isDone = done.includes(i)
        return (
          <li key={st.sentence} className={s.step} data-done={isDone || undefined}>
            <button
              type="button"
              className={s.stepHead}
              aria-expanded={live ? i === at : undefined}
              onClick={() => {
                setAt(i)
              }}
            >
              <i className={isDone ? s.sqOn : s.sq} aria-hidden="true" />
              <span className={s.stepNo}>{i + 1}</span>
              <span className={s.stepText}>{st.sentence}</span>
            </button>
            {/* all six done: the closing line below is what is left to read, no step stays open */}
            {!live || (i === at && done.length < STEPS.length) ? (
              <div className={s.stepBody}>
                <p>{st.explains}</p>
                {live ? (
                  <button
                    type="button"
                    className={page.ghost}
                    onClick={() => {
                      useTutorial.getState().tryIt(i)
                      setAt(Math.min(STEPS.length - 1, i + 1))
                    }}
                  >
                    Try it
                  </button>
                ) : null}
              </div>
            ) : null}
          </li>
        )
      })}
    </ol>
  )
}

/** The step list over the Brain while the tutorial runs; on the table builder (step 2) the same list
 *  beside it, with the way back to the Brain (critic round 3: in Numbers the list and the label were
 *  gone, nothing said how to get to step 3). */
export function TutorialPanel({ where = 'brain' }: { where?: 'brain' | 'numbers' }): ReactElement | null {
  const on = useTutorial((st) => st.on)
  const done = useTutorial((st) => st.done)
  if (!on) return null
  const all = done.length === STEPS.length
  return (
    <aside
      className={where === 'numbers' ? `${s.panel} ${s.panelPage}` : s.panel}
      aria-label="Tutorial"
      data-canvas-inset={where === 'brain' ? 'left' : undefined}
    >
      <div className={s.boxed}>Tutorial · Demo corpus</div>
      {where === 'numbers' ? (
        <p className={s.here}>
          This is the table builder. “Try it” on the next step takes you back to the Brain, or{' '}
          <button
            type="button"
            className={s.inline}
            onClick={() => {
              useNav.getState().setPage('brain')
            }}
          >
            go back now
          </button>
          .
        </p>
      ) : null}
      <StepList live />
      {all ? <p className={s.finish}>{DONE_TEXT}</p> : null}
      <button
        type="button"
        className={all ? s.primary : page.ghost}
        onClick={() => {
          void useTutorial.getState().leave()
        }}
      >
        Leave the tutorial
      </button>
    </aside>
  )
}

function Shortcuts(): ReactElement {
  return (
    <table className={cs.keys}>
      <tbody>
        {SHORTCUTS.map(([k, v]) => (
          <tr key={k}>
            <td>
              <kbd>{k}</kbd>
            </td>
            <td>{v}</td>
          </tr>
        ))}
      </tbody>
    </table>
  )
}

function Tutorial(): ReactElement {
  const error = useTutorial((st) => st.error)
  return (
    <>
      <p className={s.lead}>
        Six sentences to your AI, each changing the window or the record, each with Undo. The tutorial uses
        the built-in demo record; your own record is not touched.
      </p>
      {error !== null ? (
        <p className={s.error} role="alert">
          {error}
        </p>
      ) : null}
      <StepList live={false} />
      {/* in the content column, under the steps it starts (not at the far edge of the header) */}
      <button
        type="button"
        className={`${page.button} ${s.start}`}
        onClick={() => {
          void useTutorial.getState().start()
        }}
      >
        Start the tutorial
      </button>
    </>
  )
}

export function LearnPage(): ReactElement {
  const decks = useCards((st) => st.decks)
  const session = useCards((st) => st.session)
  const [tab, setTab] = useState<Tab | null>(null)
  useEffect(() => {
    void useCards.getState().load()
  }, [])
  // Cards first once there are cards; the tutorial while there are none (D-059)
  const shown: Tab = tab ?? (decks !== null && decks.decks.length > 0 ? 'Cards' : 'Tutorial')
  return (
    <section className={page.page} aria-label={`Learn, ${shown}`} data-page="learn">
      <header className={page.head}>
        <div className={page.headText}>
          <div className="label">Learn / {shown}</div>
          <h1 className={page.title}>
            {shown === 'Tutorial' ? 'Talk to it' : shown === 'Cards' ? 'Cards' : 'Shortcuts'}
          </h1>
        </div>
      </header>
      <div className={page.tabs}>
        <div className={page.seg} role="tablist" aria-label="Learn">
          {TABS.map((t) => (
            <button
              key={t}
              type="button"
              role="tab"
              aria-selected={t === shown}
              onClick={() => {
                setTab(t)
              }}
            >
              {t}
            </button>
          ))}
        </div>
      </div>
      <div className={s.body}>
        {shown === 'Tutorial' ? <Tutorial /> : null}
        {shown === 'Cards' ? <CardsTab /> : null}
        {shown === 'Shortcuts' ? <Shortcuts /> : null}
      </div>
      {session !== null ? <ReviewScreen /> : null}
    </section>
  )
}
