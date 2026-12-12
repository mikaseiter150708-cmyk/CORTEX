// The onboarding after the first start (08 §5.34, 21 §5): the whole window like the Set-Up screen.
// Step 1 Sources (the Bring-in hub, compact), step 2 AI mode (`Use my AI subscription | Local | No AI`),
// step 3 Start. The head sentence stands on every step. Start switches the app to the Brain.
import { useEffect, useRef, useState, type KeyboardEvent, type ReactElement } from 'react'
import { recordOpen, useStartFlow } from '../boot/flow'
import { actionLabel, amount, shortPath, statusWord, type Source } from '../hub/model'
import { useHub } from '../hub/store'
import page from '../ledger/ledger.module.css'
import { NOT_APPLE_SILICON, defaultEntry, offlineLine, recommended } from '../settings/builtin'
import { COMPACT_ACTIONS, HEAD, STEPS, broughtIn, choosable, compactRows, modeLabel, modesFor } from './model'
import { useOnboarding } from './store'
import s from './onboarding.module.css'

const TITLES = ['Bring in your sources', 'Choose how entries are sorted', 'Ready to start'] as const

function Row({ src }: { src: Source }): ReactElement {
  const busy = useHub((st) => st.busy[src.id] === true)
  const failed = useHub((st) => st.rowError[src.id] ?? '')
  const acts = COMPACT_ACTIONS.filter((a) => src.actions.includes(a))
  const note = failed !== '' ? failed : (src.error ?? '')
  return (
    <li className={s.row} data-status={src.status}>
      <div className={s.facts}>
        <span className={s.name}>{src.label}</span>
        <span className={s.where} title={src.path ?? undefined}>
          {shortPath(src.path)}
        </span>
        <span className={s.amount}>
          {note !== '' ? <span className={s.danger}>{note}</span> : amount(src)}
        </span>
      </div>
      <div className={s.acts}>
        {acts.length === 0 ? <span className={s.word}>{statusWord(src).word}</span> : null}
        {acts.map((a) => (
          <button
            key={a}
            type="button"
            className={a === 'bring-in' ? page.button : page.ghost}
            disabled={busy}
            aria-label={`${actionLabel(a, src.status)}: ${src.label}`}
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

function Sources({ searched }: { searched: boolean }): ReactElement {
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
  const rows = compactRows(data.sources)
  // the first look at the known places is still running: not "none found" yet (agent S, phase 7: the
  // first run flashed "No sources found" before the agents it found appeared)
  if (rows.length === 0 && !searched) return <p className={s.empty}>Looking for sources on this Mac…</p>
  if (rows.length === 0)
    return <p className={s.empty}>No sources found. You can bring things in later from Files → Sources.</p>
  return (
    <>
      <p className={s.note}>Nothing is read until you say “Bring it in”.</p>
      <ul className={s.rows} aria-label="Found on this Mac">
        {rows.map((r) => (
          <Row key={r.id} src={r} />
        ))}
      </ul>
    </>
  )
}

function Modes(): ReactElement {
  const mode = useOnboarding((st) => st.mode)
  const saving = useOnboarding((st) => st.saving)
  const builtin = useOnboarding((st) => st.builtin)
  const offered = builtin?.offer.offered === 'yes'
  const MODES = modesFor(offered)
  const PICK = choosable(offered)
  const size = defaultEntry(builtin)?.size
  const refs = useRef<(HTMLButtonElement | null)[]>([])
  const move = (e: KeyboardEvent, i: number): void => {
    const by =
      e.key === 'ArrowRight' || e.key === 'ArrowDown'
        ? 1
        : e.key === 'ArrowLeft' || e.key === 'ArrowUp'
          ? -1
          : 0
    if (by === 0) return
    e.preventDefault()
    // arrows move between the choices that can be picked; "later" ones are passed over
    const at = PICK.findIndex((p) => p.mode === MODES[i]?.mode)
    const m = PICK[(Math.max(at, 0) + by + PICK.length) % PICK.length]
    if (m === undefined) return
    useOnboarding.getState().choose(m.mode)
    refs.current[MODES.findIndex((x) => x.mode === m.mode)]?.focus()
  }
  return (
    <>
      <div className={s.modes} role="radiogroup" aria-label="AI mode">
        {MODES.map((m, i) => (
          <div key={m.mode}>
            <button
              ref={(el) => {
                refs.current[i] = el
              }}
              type="button"
              role="radio"
              className={s.mode}
              aria-checked={mode === m.mode}
              aria-describedby={`onboarding-mode-${m.mode}`}
              tabIndex={mode === m.mode ? 0 : -1}
              disabled={saving || m.later === true}
              data-later={m.later === true ? 'true' : undefined}
              onClick={() => {
                if (m.later !== true) useOnboarding.getState().choose(m.mode)
              }}
              onKeyDown={(e) => {
                move(e, i)
              }}
            >
              {m.label}
            </button>
            {/* under the choice, not inside it: the segment is too narrow for both (critic round 1: not shown) */}
            {m.mode === 'builtin' && recommended(builtin) ? (
              <p className={s.recommended}>Recommended</p>
            ) : null}
            {m.later === true ? <p className={s.recommended}>Later</p> : null}
            <p id={`onboarding-mode-${m.mode}`} className={s.means}>
              {m.means}
            </p>
            {m.mode === 'builtin' && size !== undefined ? (
              <p
                className={s.means}
                style={{
                  fontFamily: 'var(--font-mono)',
                  fontSize: 'var(--fs-mono-s)',
                  lineHeight: 'var(--lh-mono-s)',
                }}
              >
                {offlineLine(size)}
              </p>
            ) : null}
          </div>
        ))}
      </div>
      {builtin !== null && !offered ? <p className={s.note}>{NOT_APPLE_SILICON}</p> : null}
      <p className={s.note}>
        Nothing leaves this Mac until you choose. You can change this later in Settings.
      </p>
    </>
  )
}

function Summary(): ReactElement {
  const mode = useOnboarding((st) => st.mode)
  const data = useHub((st) => st.data)
  const coming = broughtIn(data?.sources ?? [])
  return (
    <dl className={s.summary}>
      <dt>Sources</dt>
      <dd>
        {coming.length === 0
          ? 'None yet. You can bring things in later from Files → Sources.'
          : coming.map((c) => c.label).join(', ')}
      </dd>
      <dt>AI mode</dt>
      <dd>{modeLabel(mode)}</dd>
    </dl>
  )
}

export function OnboardingScreen(): ReactElement | null {
  const open = useStartFlow((st) => recordOpen(st.stage))
  const step = useOnboarding((st) => st.step)
  const saving = useOnboarding((st) => st.saving)
  const error = useOnboarding((st) => st.error)
  const title = useRef<HTMLHeadingElement>(null)
  const moved = useRef(false)
  const mode = useOnboarding((st) => st.mode)
  const [searched, setSearched] = useState(false)
  useEffect(() => {
    // nothing of the record before the sign-in (21 §0.2)
    if (open) {
      // a new record has looked nowhere yet: the first step looks for sources at once (D-100)
      void useHub
        .getState()
        .load()
        .then(() => useHub.getState().scanQuietly())
        .finally(() => {
          setSearched(true)
        })
      void useOnboarding.getState().loadBuiltin()
    }
  }, [open])
  useEffect(() => {
    // a new step: the keyboard and VoiceOver go to its heading (not on the first one)
    if (moved.current) title.current?.focus()
    moved.current = true
  }, [step])
  if (!open) return null
  return (
    <div className={s.screen} data-page="onboarding">
      <main className={s.content} aria-label="Get started with cortex">
        <div className={s.wordmark}>
          <b>cor</b>tex
        </div>
        <h1 className={s.head}>{HEAD}</h1>
        <ol className={s.steps} aria-label="Steps">
          {STEPS.map(([n, name]) => (
            <li
              key={n}
              className={s.stepItem}
              aria-current={n === step ? 'step' : undefined}
              data-state={n < step ? 'done' : n === step ? 'now' : 'next'}
            >
              <span className={s.stepNum}>{n}</span>
              {name}
            </li>
          ))}
        </ol>
        <section aria-labelledby="onboarding-step">
          <h2 id="onboarding-step" ref={title} className={s.title} tabIndex={-1}>
            {TITLES[step - 1]}
          </h2>
          {step === 1 ? <Sources searched={searched} /> : step === 2 ? <Modes /> : <Summary />}
        </section>
        {error !== null ? (
          <p className={s.problem} role="alert">
            {step === 2 ? 'The AI mode could not be saved.' : 'CORTEX could not finish the start.'} {error}
          </p>
        ) : null}
        <div className={s.actions}>
          {step > 1 ? (
            <button
              type="button"
              className={page.ghost}
              disabled={saving}
              onClick={() => {
                useOnboarding.getState().back()
              }}
            >
              Back
            </button>
          ) : null}
          {step === 2 && mode === 'builtin' ? (
            <>
              <button
                type="button"
                className={page.ghost}
                disabled={saving}
                onClick={() => {
                  void useOnboarding.getState().later()
                }}
              >
                Later
              </button>
              <button
                type="button"
                className={s.primary}
                disabled={saving}
                onClick={() => {
                  void useOnboarding.getState().download()
                }}
              >
                {saving ? 'Starting…' : 'Download now'}
              </button>
            </>
          ) : step < 3 ? (
            <button
              type="button"
              className={s.primary}
              disabled={saving}
              onClick={() => {
                void useOnboarding.getState().next()
              }}
            >
              {saving ? 'Saving…' : 'Next'}
            </button>
          ) : (
            <button
              type="button"
              className={s.primary}
              disabled={saving}
              onClick={() => {
                void useOnboarding.getState().start()
              }}
            >
              {saving ? 'Starting…' : 'Start'}
            </button>
          )}
        </div>
      </main>
    </div>
  )
}
