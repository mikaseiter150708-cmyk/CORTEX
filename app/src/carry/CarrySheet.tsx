// Carry over (spec 25 §5, §7): the list to choose a conversation from, and the preview sheet that
// shows exactly the text that is copied. No language model anywhere: the block comes from the recall
// engine, every line with its reference.
import { useEffect, useRef, useState, type ReactElement } from 'react'
import { day, time } from '../lib/format'
import { ContextMenu } from './CarryMenu'
import { canCopy } from './api'
import { labelWord, linesOf, stepWords, targetHasMcp, type Line } from './model'
import { useCarry } from './store'
import s from './carry.module.css'

function BlockText({ text }: { text: string }): ReactElement {
  const lines = linesOf(text)
  return (
    <pre className={s.block} aria-label="The text that is copied">
      {lines.map((l: Line, i) => {
        // every character of the text stays; labels and references are only styled
        const cls =
          l.kind === 'head' ? s.tag : l.kind === 'label' ? s.label : l.kind === 'mark' ? s.mark : undefined
        return (
          <span key={i} className={`${s.line} ${cls ?? ''}`} data-kind={l.kind}>
            {l.pieces.map((p, k) =>
              p.ref ? (
                <span key={k} className={s.chip}>
                  {p.text}
                </span>
              ) : (
                <span key={k} title={l.kind === 'label' ? labelWord(p.text) : undefined}>
                  {p.text}
                </span>
              ),
            )}
          </span>
        )
      })}
    </pre>
  )
}

function Choose(): ReactElement {
  const { list, loading, pointed, target } = useCarry()
  const [menu, setMenu] = useState<{
    x: number
    y: number
    id: string
    row: { top: number; bottom: number }
  } | null>(null)
  const open = (id: string): void => {
    void useCarry.getState().open(id)
  }
  const rows =
    pointed !== null && !list.some((c) => c.id === pointed)
      ? [pointed, ...list.map((c) => c.id)]
      : list.map((c) => c.id)
  return (
    <>
      <div className={s.head}>
        <h2 className={s.title}>Carry over{target !== null ? ` to ${target}` : ''}</h2>
        <span className={s.meta}>Choose a conversation</span>
      </div>
      <div className={s.body}>
        {loading ? <p className={s.empty}>Loading…</p> : null}
        {!loading && rows.length === 0 ? <p className={s.empty}>No conversation of yours yet.</p> : null}
        <ul className={s.list}>
          {rows.map((id) => {
            const c = list.find((x) => x.id === id)
            return (
              <li key={id}>
                <button
                  type="button"
                  className={s.row}
                  onClick={() => {
                    open(id)
                  }}
                  onContextMenu={(e) => {
                    e.preventDefault()
                    const r = e.currentTarget.getBoundingClientRect()
                    setMenu({ x: e.clientX, y: e.clientY, id, row: { top: r.top, bottom: r.bottom } })
                  }}
                >
                  <span className={s.rowSource}>{c?.source ?? 'Open entry'}</span>
                  <span className={s.rowTitle}>
                    {c?.title ?? 'The conversation of the entry in the inspector'}
                  </span>
                  <span className={s.rowWhen}>
                    {c === undefined
                      ? ''
                      : `${day(c.last_human_at)} ${time(c.last_human_at)}${c.resting ? '' : ' · not processed'}`}
                  </span>
                </button>
              </li>
            )
          })}
        </ul>
      </div>
      <div className={s.foot}>
        <span className={s.status}>Nothing is chosen for you. Sub-agents and “Not mine” are left out.</span>
        <span className={s.spacer} />
        <button
          type="button"
          className={s.ghost}
          onClick={() => {
            useCarry.getState().close()
          }}
        >
          Cancel
        </button>
      </div>
      {menu !== null ? (
        <ContextMenu
          x={menu.x}
          y={menu.y}
          row={menu.row}
          items={[
            {
              label: 'Carry over…',
              onSelect: () => {
                open(menu.id)
              },
            },
          ]}
          onClose={() => {
            setMenu(null)
          }}
        />
      ) : null}
    </>
  )
}

function Preview(): ReactElement {
  const { block, loading, allowCopy, explain, copied, plan, refreshed, target, error } = useCarry()
  const c = block?.carry
  const native = canCopy()
  const mcpTarget = targetHasMcp(target)
  // nothing of the conversation may go to this target: the block is the empty frame with `hidden`,
  // there is nothing to refresh or copy (critic round 3: Copy and Refresh offered for an empty block)
  const empty = block !== null && block.hidden !== undefined && block.hidden !== null
  return (
    <>
      <div className={s.head}>
        <h2 className={s.title}>Carry over{target !== null ? ` to ${target}` : ''}</h2>
        <span className={s.meta}>
          {block !== null ? `${String(block.tokens)} tokens · built for a cloud model` : 'Preview'}
        </span>
      </div>
      {c !== undefined && c.mcp_source ? (
        <p className={s.note}>
          <strong>Instead of a refresh:</strong> {c.source} can write its own summary for free. Ask it to run{' '}
          <span className={s.mono}>wrap_up_session</span> before you switch.
        </p>
      ) : null}
      {mcpTarget && c !== undefined ? (
        <p className={s.note}>
          {target} can fetch this itself: <span className={s.mono}>cortex://carry/{c.conversation}</span> or
          the prompt <span className={s.mono}>continue_from</span>. Its own rights apply.
        </p>
      ) : null}
      <div className={s.body}>
        {loading ? <p className={s.empty}>Building the block…</p> : null}
        {block !== null ? <BlockText text={block.packed} /> : null}
        {block?.hidden !== undefined && block.hidden !== null ? (
          <p className={s.empty}>
            {String(block.hidden.count)} entries are left out: their space may not go to a cloud model. There
            is nothing to carry over to {target ?? 'this AI'}.
          </p>
        ) : null}
      </div>
      {explain ? (
        <p className={s.note} role="alert">
          <strong>Copying is off.</strong> A copied block can end up in any app. It is copied as a hidden
          type, so clipboard managers do not keep it.
          <button
            type="button"
            className={s.inline}
            onClick={() => {
              void useCarry.getState().turnOnCopy()
            }}
          >
            Turn on
          </button>
        </p>
      ) : null}
      {plan !== null ? (
        <p className={s.note} role="alert">
          <strong>Refresh first:</strong> {plan.line}. It will {stepWords(plan.steps)}.
          <button
            type="button"
            className={s.inline}
            onClick={() => {
              void useCarry.getState().confirmRefresh()
            }}
          >
            Run
          </button>
          <button
            type="button"
            className={s.inline}
            onClick={() => {
              useCarry.getState().cancelRefresh()
            }}
          >
            Cancel
          </button>
        </p>
      ) : null}
      {error !== null ? <p className={s.error}>{error}</p> : null}
      <div className={s.foot}>
        {/* an MCP source writes its own summary for free: its wrap_up_session is proposed instead (§4) */}
        {(c !== undefined && c.mcp_source) || empty ? null : (
          <button
            type="button"
            className={s.ghost}
            disabled={block === null || refreshed}
            onClick={() => {
              void useCarry.getState().askRefresh()
            }}
          >
            {refreshed ? 'Refresh queued' : 'Refresh first'}
          </button>
        )}
        <span className={s.spacer} />
        {copied ? <span className={s.status}>Copied · hidden from clipboard managers</span> : null}
        <button
          type="button"
          className={empty ? s.secondary : s.ghost}
          onClick={() => {
            useCarry.getState().close()
          }}
        >
          {empty ? 'Close' : 'Cancel'}
        </button>
        {empty ? null : (
          <button
            type="button"
            className={allowCopy ? s.primary : s.secondary}
            data-allowed={allowCopy ? 'yes' : 'no'}
            disabled={block === null || (allowCopy && !native)}
            title={allowCopy && !native ? 'Copy needs the CORTEX app' : undefined}
            onClick={() => {
              void useCarry.getState().copy()
            }}
          >
            {allowCopy ? 'Copy' : 'Copy…'}
          </button>
        )}
      </div>
    </>
  )
}

/** The sheet, mounted once by the shell. */
export function CarrySheet(): ReactElement | null {
  const step = useCarry((st) => st.step)
  const box = useRef<HTMLDivElement>(null)
  useEffect(() => {
    if (step === 'closed') return
    const onKey = (e: KeyboardEvent): void => {
      if (e.key === 'Escape' && document.querySelector('[role="menu"]') === null) {
        e.stopImmediatePropagation()
        useCarry.getState().close()
      }
    }
    window.addEventListener('keydown', onKey, true)
    return () => {
      window.removeEventListener('keydown', onKey, true)
    }
  }, [step])
  if (step === 'closed') return null
  return (
    <div className={s.scrim}>
      <div className={s.sheet} role="dialog" aria-modal="true" aria-label="Carry over" ref={box}>
        {step === 'choose' ? <Choose /> : <Preview />}
      </div>
    </div>
  )
}
