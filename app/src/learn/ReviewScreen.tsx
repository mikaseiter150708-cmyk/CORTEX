// The review screen (spec/15 A5): full surface and calm — the card centred on the theme's black, a thin
// progress line on top, the four buttons with their next intervals in mono below, the card's source as a
// small chip under the answer. Keyboard throughout: Space shows the answer (then Good), 1–4 rate, U undoes,
// E edits, @ suspends, - buries, * flags, R plays the audio again, Esc ends.
// Turning the card: in Full motion the question falls apart into particles (200 ms) and the answer builds
// up; Calm cross-fades; Off switches at once. A right answer sends a short, quiet light along the edge in
// the palette colour. Card HTML lives in a shadow root, so a note type's CSS cannot reach the app.
import { useEffect, useRef, useState, type ReactElement } from 'react'
import { useViz } from '../canvas/vizStore'
import { uiClock } from '../lib/uiClock'
import page from '../ledger/ledger.module.css'
import { chipText, progress, reviewKey, typedRight } from './cards'
import { useCards } from './cardsStore'
import s from './cards.module.css'

const LABELS = ['Again', 'Hard', 'Good', 'Easy'] as const

/** Base style inside a card's shadow root: theme colours and the 22–28 px card text of 15 A5. */
const BASE = `
:host { all: initial; display: block; color: var(--text); font-family: var(--font-ui); }
.card { font-size: clamp(22px, 2.2vw, 28px); line-height: 1.4; text-align: center; color: var(--text) !important;
  background: transparent !important; overflow-wrap: anywhere; }
.card img { max-height: 70vh; max-width: 100%; }
.cloze { font-weight: 600; color: var(--text) !important; border-bottom: 2px solid var(--data-0); }
hr#answer { border: 0; border-top: 1px solid var(--line); margin: 24px auto; width: 60%; }
pre, code { font-family: var(--font-mono); font-size: 0.7em; text-align: left; }
pre { background: var(--hover-bg); padding: 12px; overflow-x: auto; }
.io { position: relative; display: inline-block; }
.io img { display: block; }
.io-masks { position: absolute; inset: 0; width: 100%; height: 100%; }
.io-active { fill: var(--data-0); stroke: var(--text); stroke-width: 0.004; }
.io-covered { fill: var(--text-3); }
.type-in { font: inherit; font-size: 0.8em; background: transparent; color: var(--text); border: 0;
  border-bottom: 1px solid var(--line-strong); text-align: center; width: 60%; outline: none; }
.typed-ok { color: var(--ok); } .typed-no { color: var(--text-2); text-decoration: line-through; }
details.hint { font-size: 0.7em; color: var(--text-2); }
.missing-media { font-family: var(--font-mono); font-size: 0.6em; color: var(--text-3); }
`

function CardFace({ html, css, typed }: { html: string; css: string; typed?: string }): ReactElement {
  const host = useRef<HTMLDivElement>(null)
  useEffect(() => {
    const h = host.current
    if (h === null) return
    const root = h.shadowRoot ?? h.attachShadow({ mode: 'open' })
    // the HTML comes sanitized from the service (template::sanitize): no scripts, no handlers
    root.innerHTML = `<style>${css}${BASE}</style><div class="card">${html}</div>`
    const slot = root.querySelector('.type-answer')
    if (slot !== null && typed !== undefined) {
      const expected = slot.getAttribute('data-expected') ?? ''
      const ok = typedRight(typed, expected)
      slot.innerHTML = ''
      const a = document.createElement('div')
      a.className = ok ? 'typed-ok' : 'typed-no'
      a.textContent = typed === '' ? '(nothing typed)' : typed
      slot.append(a)
      if (!ok) {
        const b = document.createElement('div')
        b.textContent = expected
        slot.append(b)
      }
    }
    root.querySelector<HTMLInputElement>('.type-in')?.focus()
  }, [html, css, typed])
  return <div ref={host} className={s.face} data-face />
}

/** Particles of the question's text: dots inside the rectangles its glyph runs cover. */
function particlesOf(el: Element, box: DOMRect): Float32Array {
  const root = (el as HTMLElement).shadowRoot ?? el
  const pts: number[] = []
  const walker = document.createTreeWalker(root, NodeFilter.SHOW_TEXT)
  const range = document.createRange()
  for (let n = walker.nextNode(); n !== null && pts.length < 6000; n = walker.nextNode()) {
    range.selectNodeContents(n)
    for (const r of Array.from(range.getClientRects())) {
      const step = Math.max(3, r.height / 6)
      for (let y = r.top + step / 2; y < r.bottom; y += step)
        for (let x = r.left + step / 2; x < r.right; x += step) {
          // a little jitter so the dots read as the text's grain, not a grid
          pts.push(x - box.left + (Math.random() - 0.5) * step, y - box.top + (Math.random() - 0.5) * step)
        }
    }
  }
  return new Float32Array(pts)
}

/** The 200 ms particle fall-apart of the question (Full motion). */
function dissolve(canvas: HTMLCanvasElement, face: Element, onDone: () => void): () => void {
  const box = canvas.getBoundingClientRect()
  const dpr = Math.min(2, window.devicePixelRatio || 1)
  canvas.width = Math.round(box.width * dpr)
  canvas.height = Math.round(box.height * dpr)
  const ctx = canvas.getContext('2d')
  const p = particlesOf(face, box)
  if (ctx === null || p.length === 0) {
    onDone()
    return () => undefined
  }
  const n = p.length / 2
  const v = new Float32Array(p.length)
  for (let i = 0; i < n; i++) {
    const a = Math.random() * Math.PI * 2
    const sp = 40 + Math.random() * 160
    v[i * 2] = Math.cos(a) * sp
    v[i * 2 + 1] = Math.sin(a) * sp - 40
  }
  const color = getComputedStyle(canvas).color
  const t0 = uiClock.now()
  let raf = 0
  const frame = (): void => {
    // the UI clock: wall time, or the recorder's frames in film mode (09 §12)
    const t = Math.min(1, (uiClock.now() - t0) / 200)
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0)
    ctx.clearRect(0, 0, box.width, box.height)
    ctx.fillStyle = color
    ctx.globalAlpha = 1 - t
    const k = (t * 200) / 1000
    for (let i = 0; i < n; i++) {
      ctx.fillRect(
        (p[i * 2] ?? 0) + (v[i * 2] ?? 0) * k,
        (p[i * 2 + 1] ?? 0) + (v[i * 2 + 1] ?? 0) * k,
        1.5,
        1.5,
      )
    }
    // the back starts to build while the last dots still fade: no empty frame between the two
    // (critic 8A L14)
    if (t >= 0.7 && !handed) {
      handed = true
      onDone()
    }
    if (t < 1) raf = requestAnimationFrame(frame)
    else ctx.clearRect(0, 0, box.width, box.height)
  }
  let handed = false
  raf = requestAnimationFrame(frame)
  return () => {
    cancelAnimationFrame(raf)
  }
}

function EditDialog({ fields, onClose }: { fields: [string, string][]; onClose: () => void }): ReactElement {
  const [vals, setVals] = useState(fields.map((f) => f[1]))
  return (
    <div className={s.dialog} role="dialog" aria-label="Edit card">
      <div className="label">Edit card</div>
      {fields.map(([name], i) => (
        <label key={name} className={s.field}>
          <span>{name}</span>
          <textarea
            value={vals[i] ?? ''}
            rows={2}
            onChange={(e) => {
              const v = [...vals]
              v[i] = e.target.value
              setVals(v)
            }}
          />
        </label>
      ))}
      <div className={page.actions}>
        <button type="button" className={page.ghost} onClick={onClose}>
          Cancel
        </button>
        <button
          type="button"
          className={page.button}
          onClick={() => {
            void useCards.getState().edit(vals)
            onClose()
          }}
        >
          Save
        </button>
      </div>
    </div>
  )
}

export function ReviewScreen(): ReactElement | null {
  const session = useCards((st) => st.session)
  const motion = useViz((st) => st.motion)
  const [editing, setEditing] = useState(false)
  // the turn of the current card: falling apart, then its answer (with what was typed)
  const [turn, setTurn] = useState<{ id: string; phase: 'turning' | 'back'; typed?: string } | null>(null)
  const canvas = useRef<HTMLCanvasElement>(null)
  const front = useRef<HTMLDivElement>(null)
  const card = session?.card ?? null
  const flipped = session?.flipped ?? false
  const phase: 'front' | 'turning' | 'back' = !flipped
    ? 'front'
    : turn !== null && turn.id === card?.card_id
      ? turn.phase
      : 'back'
  const typed = turn !== null && turn.id === card?.card_id ? turn.typed : undefined
  // a right answer (Good, Easy) lights the edge once
  const pulse = motion !== 'off' && (session?.pulse ?? 0) >= 3

  const stopTurn = useRef<() => void>(() => undefined)
  useEffect(
    () => () => {
      stopTurn.current()
    },
    [],
  )

  /** Show the answer: Full lets the question fall apart first, Calm and Off switch. */
  const turnCard = (): void => {
    const st = useCards.getState()
    const c = st.session?.card
    if (c == null || st.session?.flipped === true) return
    const face = front.current?.querySelector('[data-face]')
    const input = face?.shadowRoot?.querySelector<HTMLInputElement>('.type-in')
    const t = input?.value
    const id = c.card_id
    const base = t === undefined ? { id } : { id, typed: t }
    if (motion !== 'full' || canvas.current === null || face == null) {
      setTurn({ ...base, phase: 'back' })
      st.flip()
      return
    }
    setTurn({ ...base, phase: 'turning' })
    st.flip()
    stopTurn.current = dissolve(canvas.current, face, () => {
      setTurn({ ...base, phase: 'back' })
    })
  }
  const turnRef = useRef(turnCard)
  useEffect(() => {
    turnRef.current = turnCard
  })

  // the keyboard
  useEffect(() => {
    if (session === null) return
    const onKey = (e: KeyboardEvent): void => {
      if (editing || e.metaKey || e.ctrlKey || e.altKey) return
      const t = e.target as HTMLElement | null
      // typing into the type-in field: only Enter turns the card
      const inField =
        t?.tagName === 'INPUT' || t?.tagName === 'TEXTAREA' || t?.shadowRoot?.activeElement != null
      if (inField && e.key !== 'Enter' && e.key !== 'Escape') return
      const k = reviewKey(e.key, useCards.getState().session?.flipped ?? false)
      if (k === null) return
      e.preventDefault()
      const st = useCards.getState()
      switch (k.kind) {
        case 'flip':
          turnRef.current()
          break
        case 'rate':
          void st.rate(k.rating)
          break
        case 'undo':
          void st.undo()
          break
        case 'edit':
          setEditing(true)
          break
        case 'suspend':
          void st.act('suspend')
          break
        case 'bury':
          void st.act('bury')
          break
        case 'flag':
          void st.act('flag')
          break
        case 'replay': {
          const audio = document
            .querySelector('[data-review] [data-face]')
            ?.shadowRoot?.querySelector('audio')
          if (audio != null) {
            audio.currentTime = 0
            void audio.play()
          }
          break
        }
        case 'exit':
          st.end()
      }
    }
    window.addEventListener('keydown', onKey)
    return () => {
      window.removeEventListener('keydown', onKey)
    }
  }, [session, editing])

  if (session === null) return null
  const c = session.counts
  const left = c === null ? 0 : c.new + c.learn + c.review
  const showBack = flipped && phase === 'back'
  return (
    <section className={s.review} aria-label={`Review ${session.deckName}`} data-review data-motion={motion}>
      <div
        className={s.progress}
        role="progressbar"
        aria-valuenow={Math.round(progress(session.done, left) * 100)}
      >
        <i style={{ width: `${String(progress(session.done, left) * 100)}%` }} />
      </div>
      <header className={s.reviewHead}>
        <span className="label">
          {session.cram ? 'Cram · ' : ''}
          {session.deckName}
        </span>
        {c !== null ? (
          <span className={s.reviewCounts} aria-label="Left today">
            <b title="New">{c.new}</b> <b title="Learning">{c.learn}</b> <b title="Due">{c.review}</b>
          </span>
        ) : null}
        <button
          type="button"
          className={page.ghost}
          onClick={() => {
            useCards.getState().end()
          }}
        >
          End <kbd>Esc</kbd>
        </button>
      </header>
      {pulse ? (
        <div key={session.done} className={s.edgePulse} data-motion={motion} aria-hidden="true" />
      ) : null}
      <div className={s.stage}>
        {card === null ? (
          <div className={s.done}>
            <p className={s.doneTitle}>No cards due.</p>
            <p className={s.doneText}>
              {session.done > 0
                ? `${String(session.done)} answered in this session.`
                : 'Come back tomorrow, or cram the deck.'}
            </p>
            <button
              type="button"
              className={page.button}
              onClick={() => {
                useCards.getState().end()
              }}
            >
              Back to the decks
            </button>
          </div>
        ) : (
          <div className={s.cardWrap} ref={front}>
            <canvas ref={canvas} className={s.particles} aria-hidden="true" />
            {showBack ? (
              <div key="back" className={s.back} data-motion={motion}>
                <CardFace html={card.answer} css={card.css} {...(typed === undefined ? {} : { typed })} />
                {card.source !== null ? (
                  <button
                    type="button"
                    className={s.chip}
                    title="Open the source"
                    onClick={() => {
                      window.dispatchEvent(new CustomEvent('cortex:open-source', { detail: card.source }))
                    }}
                  >
                    {chipText(card.source)}
                  </button>
                ) : null}
                {card.card.leech ? (
                  <p className={s.leech}>This card keeps slipping. Consider rewriting it (E).</p>
                ) : null}
              </div>
            ) : (
              <div key="front" className={phase === 'turning' ? s.frontGone : s.front}>
                <CardFace html={card.question} css={card.css} />
              </div>
            )}
          </div>
        )}
        {session.note !== null ? (
          <p className={s.note} role="status">
            {session.note}
          </p>
        ) : null}
      </div>
      {card !== null ? (
        <footer className={s.answerBar}>
          {flipped ? (
            LABELS.map((l, i) => (
              <button
                key={l}
                type="button"
                className={s.rate}
                onClick={() => {
                  void useCards.getState().rate((i + 1) as 1 | 2 | 3 | 4)
                }}
              >
                <span className={s.ivl}>{card.intervals[i]}</span>
                <span>{l}</span>
                <kbd>{i + 1}</kbd>
              </button>
            ))
          ) : (
            <button type="button" className={s.show} onClick={turnCard}>
              Show answer <kbd>Space</kbd>
            </button>
          )}
        </footer>
      ) : null}
      {editing && card !== null ? (
        <EditDialog
          fields={card.fields}
          onClose={() => {
            setEditing(false)
          }}
        />
      ) : null}
    </section>
  )
}
