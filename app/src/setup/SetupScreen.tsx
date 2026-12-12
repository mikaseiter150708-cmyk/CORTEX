// The Set-Up screen (08 §5.32, 07 §8.9): the whole window without zones, content 560 wide in the middle.
// "This will install:" with the required parts and the optional ones with switches, "AI agents found"
// with a switch, "Show change" (the diff of its config) and "Copy config" per agent, then Set Up and
// the run as rows with the loading line and ✓.
import { useEffect, useRef, type ReactElement } from 'react'
import { Toggle } from '../design/Toggle'
import page from '../ledger/ledger.module.css'
import {
  PARTS,
  agentWord,
  blocked,
  diffLines,
  finished,
  retryable,
  tilde,
  type Agent,
  type Preview,
  type Step,
} from './model'
import { useSetup } from './store'
import s from './setup.module.css'

function Diff({ p }: { p: Preview | 'loading' | { error: string } }): ReactElement {
  if (p === 'loading') return <i className={s.loadLine} />
  if ('error' in p)
    return (
      <p className={s.note} role="alert">
        {p.error}
      </p>
    )
  if (!p.changed) return <p className={s.note}>Nothing changes: the cortex entry is already there.</p>
  return (
    <pre className={`${s.diff} selectable`} aria-label={`Change to ${p.path}`}>
      {diffLines(p.diff).map((l, i) => (
        <span key={i} className={s[l.kind]}>
          {l.text}
          {'\n'}
        </span>
      ))}
    </pre>
  )
}

function AgentRow({ a, home }: { a: Agent; home: string }): ReactElement {
  const on = useSetup((st) => st.connect[a.slug] === true)
  const diff = useSetup((st) => st.diffs[a.slug])
  const snippet = useSetup((st) => st.snippets[a.slug])
  const copied = useSetup((st) => st.copied === a.slug)
  const running = useSetup((st) => st.running || st.steps.length > 0)
  // the run could not connect it: the word says what is true, not what "will" happen
  const failed = useSetup((st) => st.steps.some((x) => x.key === `agent:${a.slug}` && x.state === 'failed'))
  return (
    <li className={s.agent}>
      <div className={s.agentRow}>
        <div className={s.agentName}>
          <span>{a.name}</span>
          <span className={s.path} title={a.config_path}>
            {tilde(a.config_path, home)}
          </span>
        </div>
        <span className={s.word}>{agentWord(a, on, failed)}</span>
        <button
          type="button"
          className={page.ghost}
          onClick={() => {
            void useSetup.getState().showChange(a.slug)
          }}
        >
          {diff === undefined ? 'Show change' : 'Hide change'}
        </button>
        <button
          type="button"
          className={page.ghost}
          title="Copies the entry for this agent, to paste yourself"
          onClick={() => {
            void useSetup.getState().copyConfig(a.slug, 'stdio')
          }}
        >
          {copied ? 'Copied' : 'Copy config'}
        </button>
        <span className={s.connect}>
          <Toggle
            bare
            checked={on}
            label={`${a.name} connected`}
            hint={a.connected ? 'On: connected. Off: Set Up disconnects it.' : 'On: Set Up connects it.'}
            disabled={running}
            onChange={(v) => {
              useSetup.getState().setConnect(a.slug, v)
            }}
          />
        </span>
      </div>
      {diff !== undefined ? <Diff p={diff} /> : null}
      {snippet !== undefined && snippet !== 'loading' && !('error' in snippet) ? (
        <pre className={`${s.snippet} selectable`} aria-label={`Config for ${a.name}`}>
          {snippet.snippet}
        </pre>
      ) : null}
    </li>
  )
}

function Run({ steps }: { steps: Step[] }): ReactElement {
  const ref = useRef<HTMLOListElement>(null)
  const started = steps.length > 0
  useEffect(() => {
    // the run is where the eye goes once Set Up is pressed
    if (started) ref.current?.scrollIntoView({ block: 'nearest' })
  }, [started])
  return (
    <ol ref={ref} className={s.run} aria-label="Set-up steps" aria-live="polite">
      {steps.map((st) => (
        <li key={st.key} className={s.runRow} data-state={st.state}>
          <span className={s.runMark} aria-hidden="true">
            {st.state === 'done' ? '✓' : st.state === 'failed' ? (st.required ? '×' : '!') : ''}
          </span>
          <span className={s.runText}>
            {st.text}
            {st.note !== undefined ? <span className={s.runNote}>{st.note}</span> : null}
            {st.state === 'running' ? <i className={s.loadLine} /> : null}
          </span>
          <span className={s.runWord}>
            {st.state === 'skipped'
              ? 'NOT RUN'
              : st.state === 'failed'
                ? st.required
                  ? 'FAILED'
                  : 'SKIPPED'
                : st.state === 'running'
                  ? 'RUNNING'
                  : ''}
          </span>
        </li>
      ))}
    </ol>
  )
}

export function SetupScreen(): ReactElement {
  const data = useSetup((st) => st.data)
  const loading = useSetup((st) => st.loading)
  const error = useSetup((st) => st.error)
  const on = useSetup((st) => st.on)
  const steps = useSetup((st) => st.steps)
  const running = useSetup((st) => st.running)
  const hooksDiff = useSetup((st) => st.diffs['hooks'])
  useEffect(() => {
    void useSetup.getState().load()
  }, [])
  const found = data?.agents.filter((a) => a.found) ?? []
  const claude = found.some((a) => a.slug === 'claude-code')
  const over = finished(steps)
  const stuck = blocked(steps)
  const again = retryable(steps)
  return (
    <div className={s.screen} data-page="setup">
      <main className={s.content} aria-label="Set up cortex">
        <header className={s.head}>
          <div className={s.wordmark}>
            <b>cor</b>tex
          </div>
          <h1 className={s.title}>{over && !stuck ? 'cortex is set up' : 'Set up cortex'}</h1>
        </header>
        {data?.invented === true ? (
          <p className={s.dev}>
            Development: looking at an invented home, {data.home}. No real config is changed.
          </p>
        ) : null}
        {/* after the run the list says what it did (critic round 2: still "will install") */}
        <h2 className={`label ${s.section}`}>{over && !stuck ? 'Installed:' : 'This will install:'}</h2>
        <ul className={s.parts}>
          {PARTS.map((p) => (
            <li key={p.key} className={s.part}>
              <i className={p.required || on[p.key] === true ? s.boxOn : s.box} aria-hidden="true" />
              <span className={p.later !== undefined ? `${s.partText} ${s.partOff}` : s.partText}>
                {p.text}
              </span>
              {p.later !== undefined ? <span className={s.partLater}>{p.later}</span> : null}
              {p.key === 'hooks' && claude ? (
                <button
                  type="button"
                  className={page.ghost}
                  onClick={() => {
                    void useSetup.getState().showChange('hooks')
                  }}
                >
                  {hooksDiff === undefined ? 'Show change' : 'Hide change'}
                </button>
              ) : null}
              {p.required ? null : (
                // the switch alone at the row's right edge, after "Show change" (critic round 3: the
                // hooks' switch stood left of it, every other one at the edge)
                <span className={s.partToggle}>
                  <Toggle
                    bare
                    checked={on[p.key] === true}
                    label={p.text}
                    disabled={
                      running || steps.length > 0 || p.later !== undefined || (p.key === 'hooks' && !claude)
                    }
                    onChange={(v) => {
                      useSetup.getState().setOn(p.key, v)
                    }}
                  />
                </span>
              )}
              {p.key === 'hooks' && hooksDiff !== undefined ? (
                <div className={s.partDiff}>
                  <Diff p={hooksDiff} />
                </div>
              ) : null}
            </li>
          ))}
        </ul>
        <h2 className={`label ${s.section}`}>AI agents found</h2>
        {data === null ? (
          error !== null ? (
            <div className={s.state} role="alert">
              <p>Looking for AI agents failed. {error}</p>
              <button
                type="button"
                className={page.button}
                onClick={() => {
                  void useSetup.getState().load()
                }}
              >
                Retry
              </button>
            </div>
          ) : (
            <div className={s.state}>{loading ? <i className={s.loadLine} /> : null}</div>
          )
        ) : found.length === 0 ? (
          <p className={s.note}>
            No AI agents found on this Mac. Install one, then open Set Up again (You → Recall Log) to connect
            it.
          </p>
        ) : (
          <ul className={s.agents}>
            {found.map((a) => (
              <AgentRow key={a.slug} a={a} home={data.home} />
            ))}
          </ul>
        )}
        {steps.length > 0 ? <Run steps={steps} /> : null}
        <div className={s.actions}>
          {over && !stuck ? (
            <>
              <button
                type="button"
                className={s.primary}
                onClick={() => {
                  useSetup.getState().done()
                }}
              >
                Bring in your sources
              </button>
              {again.length > 0 ? (
                <button
                  type="button"
                  className={page.ghost}
                  disabled={running}
                  onClick={() => {
                    void useSetup.getState().retry()
                  }}
                >
                  {again.length === 1
                    ? `Try “${again[0]?.text ?? ''}” again`
                    : `Try the ${String(again.length)} skipped steps again`}
                </button>
              ) : null}
            </>
          ) : (
            <button
              type="button"
              className={s.primary}
              disabled={data === null || running}
              onClick={() => {
                void useSetup.getState().run()
              }}
            >
              {stuck ? 'Try again' : running ? 'Setting up…' : 'Set Up'}
            </button>
          )}
          {steps.length === 0 ? (
            <button
              type="button"
              className={page.ghost}
              disabled={data === null}
              onClick={() => {
                void useSetup.getState().showAll()
              }}
            >
              Show what changes
            </button>
          ) : null}
        </div>
      </main>
    </div>
  )
}
