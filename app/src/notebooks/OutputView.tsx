// A studio output of a notebook (15 B2): text documents (study guide, FAQ, timeline, briefing,
// comparison, What is missing?), the mind map (SVG, radial), the slide outline, the audio overview —
// read by the Mac's voice, a player on the left with "Interrupt and ask", the transcript on the right —
// the quiz with its grading, the source guide and card suggestions. Every statement carries its
// footnote chips; a chip opens the evidence. Each output says how it was made (D-081).
import { Orbit3D } from '../canvas/orbit/Orbit3D'
import {
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
  type RefObject,
  type SyntheticEvent,
  type ReactElement,
} from 'react'
import { useViz } from '../canvas/vizStore'
import page from '../ledger/ledger.module.css'
import { fetchBinary, sendJson } from '../lib/api'
import {
  clock,
  Deck,
  Doc,
  kindLabel,
  lineAt,
  MindMap,
  Quiz,
  radial,
  placeLabels,
  clozeFront,
  dotRadius,
  Script,
  type CardSuggestion,
  type Footnote,
  type Item,
  type Made,
  type SourceGuides,
} from './model'
import { Cited } from './Cited'
import { useNotebooks } from './store'
import { z } from 'zod'
import s from './notebooks.module.css'

/** The item's text with its chips: markers already in the text, else appended. */
function ItemText({ it, footnotes }: { it: Item; footnotes: readonly Footnote[] }): ReactElement {
  const inline = it.refs.every((r) => it.text.includes(`[${String(r)}]`))
  const text = inline ? it.text : `${it.text} ${it.refs.map((r) => `[${String(r)}]`).join('')}`
  return <Cited text={text} footnotes={footnotes} />
}

function Research({ question }: { question: string }): ReactElement {
  const [state, setState] = useState<'idle' | 'ask' | 'done'>('idle')
  const [reason, setReason] = useState('')
  const nb = useNotebooks((st) => st.current)
  if (state === 'idle')
    return (
      <button
        type="button"
        className={page.ghost}
        onClick={() => {
          setState('ask')
        }}
      >
        Look it up on the web…
      </button>
    )
  if (state === 'ask')
    return (
      <span className={s.consent} role="group" aria-label="Web research needs your yes">
        This sends the question to a search service, outside this Mac.{' '}
        <button
          type="button"
          className={page.ghost}
          onClick={() => {
            void sendJson(
              z.object({ reason: z.string() }),
              `/api/notebooks/${encodeURIComponent(nb?.id ?? '')}/research`,
              { question, consent: true },
            )
              .then((r) => {
                setReason(r.reason)
              })
              .catch(() => {
                setReason('The service did not answer.')
              })
              .finally(() => {
                setState('done')
              })
          }}
        >
          Yes, look it up
        </button>
        <button
          type="button"
          className={page.ghost}
          onClick={() => {
            setState('idle')
          }}
        >
          No
        </button>
      </span>
    )
  return <span className={s.quiet}>{reason}</span>
}

/** How the output was made: by the model (named), or laid out by rules and why no model ran. */
export function MadeNote({ made }: { made: Made | undefined }): ReactElement | null {
  const testBuild = useNotebooks((st) => st.ai.testBuild)
  if (made === undefined) return null
  return (
    <p className={s.made} data-by={made.by}>
      {made.note}
      {made.by === 'model' && testBuild ? ' Built-in model, test build.' : ''}
    </p>
  )
}

function DocView({ d }: { d: Doc }): ReactElement {
  return (
    <div className={s.doc}>
      <MadeNote made={d.made} />
      <p className={s.intro}>{d.intro}</p>
      {d.sections.length === 0 ? <p className={s.quiet}>The sources hold nothing for this yet.</p> : null}
      {d.sections.map((sec) => (
        <section key={sec.heading} className={s.docSection}>
          <h3 className={s.docHead}>{sec.heading}</h3>
          <ul className={s.items}>
            {sec.items.map((it, i) => (
              <li key={String(i)}>
                {it.label === undefined ? null : <span className={s.itemLabel}>{it.label}</span>}
                <span className={s.itemText}>
                  <ItemText it={it} footnotes={d.footnotes} />
                </span>
              </li>
            ))}
          </ul>
        </section>
      ))}
      {(d.research ?? []).length > 0 ? (
        <section className={s.docSection}>
          <h3 className={s.docHead}>Research on the web</h3>
          <ul className={s.items}>
            {(d.research ?? []).map((r) => (
              <li key={r.question}>
                <span className={s.itemText}>{r.question}</span> <Research question={r.question} />
              </li>
            ))}
          </ul>
        </section>
      ) : null}
    </div>
  )
}

const SIZE = 560

/** The mind map as a radial SVG (02 §6.3). A node is a question: a click asks it in the chat. */
export function MindMapView({ m }: { m: MindMap }): ReactElement {
  const motion = useViz((st) => st.motion)
  const placed = radial(m.root, SIZE)
  const where = placeLabels(placed, SIZE)
  const ask = (q: string): void => {
    useNotebooks.getState().close()
    void useNotebooks.getState().ask(q)
  }
  return (
    <div className={s.mindWrap}>
      <MadeNote made={m.made} />
      <svg
        className={s.mind}
        data-motion={motion}
        viewBox={`0 0 ${String(SIZE)} ${String(SIZE)}`}
        role="group"
        aria-label={`Mind map of ${m.title}: ${String(m.nodes)} topics`}
      >
        {placed.map((p) =>
          p.parent === null ? null : (
            <line
              key={`l-${p.node.id}`}
              className={s.edge}
              x1={p.parent.x}
              y1={p.parent.y}
              x2={p.x}
              y2={p.y}
              style={{ animationDelay: `${String(p.depth * 120)}ms` }}
            />
          ),
        )}
        {placed.map((p, i) => {
          const l = where[i] ?? { x: p.x, y: p.y, anchor: 'middle' as const, r: dotRadius(p) }
          return (
            <g
              key={p.node.id}
              className={s.node}
              data-depth={p.depth}
              role="button"
              tabIndex={0}
              aria-label={p.node.question}
              style={{
                animationDelay: `${String(p.depth * 120 + i * 18)}ms`,
                transformOrigin: `${String(p.x)}px ${String(p.y)}px`,
              }}
              onClick={() => {
                ask(p.node.question)
              }}
              onKeyDown={(e) => {
                if (e.key === 'Enter' || e.key === ' ') {
                  e.preventDefault()
                  ask(p.node.question)
                }
              }}
            >
              <title>{p.node.question}</title>
              <circle cx={p.x} cy={p.y} r={l.r} />
              <text x={l.x} y={l.y} textAnchor={l.anchor}>
                {p.node.label}
              </text>
            </g>
          )
        })}
      </svg>
      <p className={s.quiet}>Click a topic to ask about it.</p>
    </div>
  )
}

/** One text size for the whole deck that keeps every slide's text inside its 16:9 box (critic round 2
 *  G3): the deck shrinks its text in 5 % steps (to 70 % at most) until no slide spills over; the deck
 *  itself puts at most two short bullets on a slide. Every slide keeps the same size. */
function useDeckFit(ref: RefObject<HTMLOListElement | null>): void {
  useLayoutEffect(() => {
    const ol = ref.current
    if (ol === null) return
    const measure = (): void => {
      const slides = [...ol.children] as HTMLElement[]
      const spills = (): boolean => slides.some((el) => el.scrollHeight > el.clientHeight + 1)
      let f = 1
      ol.style.setProperty('--fit', '1')
      while (f > 0.7 && spills()) {
        f = Math.round((f - 0.05) * 100) / 100
        ol.style.setProperty('--fit', String(f))
      }
      ol.dataset['fit'] = String(f)
    }
    measure()
    const ro = typeof ResizeObserver === 'undefined' ? null : new ResizeObserver(measure)
    ro?.observe(ol)
    return () => {
      ro?.disconnect()
    }
  }, [ref])
}

function DeckView({ d }: { d: Deck }): ReactElement {
  const deck = useRef<HTMLOListElement>(null)
  useDeckFit(deck)
  return (
    <>
      <MadeNote made={d.made} />
      <ol ref={deck} className={s.slides}>
        {d.slides.map((sl, i) => {
          const max = Math.max(1, ...(sl.chart?.bars ?? []).map((b) => b[1]))
          return (
            <li key={String(i)} className={s.slide}>
              <div className={s.slideNo}>{String(i + 1)}</div>
              <h3 className={s.slideTitle}>{sl.title}</h3>
              <ul className={s.items}>
                {sl.bullets.map((b, j) => (
                  <li key={String(j)}>
                    <ItemText it={b} footnotes={d.footnotes} />
                  </li>
                ))}
              </ul>
              {sl.chart === undefined ? null : (
                <div className={s.chart} role="img" aria-label={sl.chart.title}>
                  <div className={s.chartTitle}>{sl.chart.title}</div>
                  {sl.chart.bars.map(([label, v]) => (
                    <div key={label} className={s.barRow}>
                      <span className={s.barLabel}>{label}</span>
                      <span className={s.bar} style={{ width: `${String((v / max) * 100)}%` }} />
                      <span className={s.barValue}>{String(v)}</span>
                    </div>
                  ))}
                </div>
              )}
            </li>
          )
        })}
      </ol>
    </>
  )
}

/** The spoken file as a page-local URL (the service needs the token, a plain src cannot send it). */
function useAudioUrl(path: string | null): string | null {
  const [url, setUrl] = useState<string | null>(null)
  useEffect(() => {
    if (path === null) return
    let gone = false
    let made: string | null = null
    void fetchBinary(path)
      .then((buf) => {
        if (gone) return
        made = URL.createObjectURL(new Blob([buf], { type: 'audio/mp4' }))
        setUrl(made)
      })
      .catch(() => undefined)
    return () => {
      gone = true
      if (made !== null) URL.revokeObjectURL(made)
    }
  }, [path])
  return url
}

function ScriptView({ sc, outputId }: { sc: Script; outputId: string }): ReactElement {
  const nbId = useNotebooks((st) => st.current?.id ?? '')
  const pos = useNotebooks((st) => st.pos)
  const playing = useNotebooks((st) => st.playing)
  const all = useNotebooks((st) => st.turns)
  const turns = all.filter((t) => t.atLine !== null)
  const [chosen, setChosen] = useState(0)
  const [q, setQ] = useState('')
  const audio = useRef<HTMLAudioElement>(null)
  const list = useRef<HTMLOListElement>(null)
  const timed = sc.file !== undefined && sc.lines.some((l) => l.start_ms !== undefined)
  const src = useAudioUrl(
    timed ? `/api/notebooks/${encodeURIComponent(nbId)}/outputs/${encodeURIComponent(outputId)}/audio` : null,
  )
  const current = timed ? (lineAt(sc.lines, pos) ?? chosen) : chosen
  const chapter = sc.lines[current]?.chapter ?? 0
  const dur = sc.duration_ms ?? 0

  useEffect(() => {
    // the transcript follows the line being read
    const el = list.current?.querySelector(`[data-line="${String(current)}"]`)
    if (el instanceof HTMLElement && typeof el.scrollIntoView === 'function')
      el.scrollIntoView({ block: 'nearest' })
  }, [current])

  useEffect(() => {
    const a = audio.current
    if (a === null) return
    let raf = 0
    const st = useNotebooks.getState
    const tick = (): void => {
      st().setPos(a.currentTime * 1000)
      if (!a.paused) raf = requestAnimationFrame(tick)
    }
    const onPlay = (): void => {
      st().setPos(a.currentTime * 1000, true)
      raf = requestAnimationFrame(tick)
    }
    const onStop = (): void => {
      cancelAnimationFrame(raf)
      st().setPos(a.currentTime * 1000, false)
    }
    a.addEventListener('play', onPlay)
    a.addEventListener('pause', onStop)
    a.addEventListener('ended', onStop)
    return () => {
      cancelAnimationFrame(raf)
      a.pause()
      a.removeEventListener('play', onPlay)
      a.removeEventListener('pause', onStop)
      a.removeEventListener('ended', onStop)
    }
  }, [src])

  const seek = (i: number): void => {
    setChosen(i)
    const l = sc.lines[i]
    if (l?.start_ms === undefined) return
    if (audio.current !== null) audio.current.currentTime = l.start_ms / 1000
    useNotebooks.getState().setPos(l.start_ms)
  }
  const toggle = (): void => {
    const a = audio.current
    if (a === null) return
    if (a.paused) void a.play().catch(() => undefined)
    else a.pause()
  }
  const submit = (e: SyntheticEvent): void => {
    e.preventDefault()
    audio.current?.pause()
    void useNotebooks.getState().ask(q, current)
    setQ('')
  }
  const firstOf = (ci: number): number => sc.lines.find((l) => l.chapter === ci)?.i ?? 0
  return (
    <div className={s.script}>
      <div className={s.player}>
        <MadeNote made={sc.made} />
        <p className={s.intro}>
          {String(sc.words)} of about {String(sc.target_words)} words · {String(sc.options.minutes)} min,{' '}
          {sc.options.tone}
          {sc.short ? ' · the sources hold less than this length' : ''}
        </p>
        {timed ? (
          <>
            {src === null ? null : (
              // the transcript beside the player is the caption: every line, highlighted while it is read
              // eslint-disable-next-line jsx-a11y/media-has-caption
              <audio ref={audio} src={src} preload="auto" />
            )}
            <div className={s.transport}>
              <button
                type="button"
                className={page.button}
                disabled={src === null}
                aria-label={playing ? 'Pause the overview' : 'Play the overview'}
                onClick={toggle}
              >
                {playing ? 'Pause' : 'Play'}
              </button>
              <span className={s.time}>
                {clock(pos)} / {clock(dur)}
              </span>
            </div>
            <div
              className={s.progress}
              role="progressbar"
              aria-label="Position in the overview"
              aria-valuemin={0}
              aria-valuemax={Math.round(dur / 1000)}
              aria-valuenow={Math.round(pos / 1000)}
            >
              <i style={{ width: `${String(dur > 0 ? Math.min(100, (pos / dur) * 100) : 0)}%` }} />
            </div>
          </>
        ) : null}
        <p className={s.voiceNote}>{sc.voice.note}</p>
        <ol className={s.chapters} aria-label="Chapters">
          {sc.chapters.map((c, ci) => (
            <li key={`${String(ci)}-${c}`} data-current={ci === chapter}>
              <button
                type="button"
                onClick={() => {
                  seek(firstOf(ci))
                }}
              >
                {c}
              </button>
            </li>
          ))}
        </ol>
        <form className={s.interrupt} onSubmit={submit}>
          <div className="label">Interrupt and ask</div>
          <div className={s.interruptRow}>
            <input
              className={s.input}
              value={q}
              placeholder={`A question at line ${String(current + 1)}`}
              aria-label="Interrupt and ask"
              onChange={(e) => {
                setQ(e.target.value)
              }}
            />
            <button type="submit" className={page.button} disabled={q.trim() === ''}>
              Ask
            </button>
          </div>
        </form>
        {turns.map((t) => (
          <div key={t.key} className={s.turn}>
            <div className={s.question}>
              at line {String((t.atLine ?? 0) + 1)} · {t.question}
            </div>
            {t.answer === null ? (
              <div className={s.thinking}>Reading the activated sources…</div>
            ) : (
              <div className={s.answer}>
                {t.answer.answer.split('\n').map((line, i) => (
                  <p key={String(i)} className={line.startsWith('- ') ? s.quoteLine : s.lead}>
                    <Cited
                      text={line.startsWith('- ') ? line.slice(2) : line}
                      footnotes={t.answer?.footnotes ?? []}
                    />
                  </p>
                ))}
                {timed ? (
                  <button
                    type="button"
                    className={page.ghost}
                    onClick={() => {
                      seek(t.atLine ?? 0)
                      void audio.current?.play().catch(() => undefined)
                    }}
                  >
                    Go on from line {String((t.atLine ?? 0) + 1)}
                  </button>
                ) : null}
              </div>
            )}
          </div>
        ))}
      </div>
      <ol className={s.lines} ref={list} aria-label="Transcript">
        {sc.lines.map((l) => (
          <li key={l.i} data-line={l.i} data-current={l.i === current} data-voice={l.voice}>
            <button
              type="button"
              className={s.lineVoice}
              aria-label={`Go to line ${String(l.i + 1)}`}
              onClick={() => {
                seek(l.i)
              }}
            >
              {l.voice === 'VOICE_A' ? 'A' : 'B'}
            </button>
            <span className={s.lineText}>
              <ItemText it={{ text: l.text, refs: l.refs }} footnotes={sc.footnotes} />
            </span>
          </li>
        ))}
      </ol>
    </div>
  )
}

/** Right, not quite, or not answered — in words, never in green or red (08 rule 2). */
const VERDICT = { right: 'Right.', wrong: 'Not quite.', blank: 'Not answered.' } as const
function verdict(r: {
  correct: boolean
  answered?: boolean | undefined
  given: string
}): keyof typeof VERDICT {
  if (r.answered === false || r.given.trim() === '') return 'blank'
  return r.correct ? 'right' : 'wrong'
}

function QuizView({ qz }: { qz: Quiz }): ReactElement {
  const [given, setGiven] = useState<string[]>(() => qz.questions.map(() => ''))
  const result = useNotebooks((st) => st.quiz)
  return (
    <div className={s.quiz}>
      <MadeNote made={qz.made} />
      <ol className={s.questions}>
        {qz.questions.map((x, i) => {
          const r = result?.results[i]
          return (
            <li key={x.i} data-graded={r === undefined ? undefined : verdict(r)}>
              <div className={s.prompt}>{x.prompt}</div>
              {x.kind === 'multiple_choice' ? (
                <div className={s.options} role="radiogroup" aria-label={x.prompt}>
                  {x.options.map((o) => (
                    <label key={o} className={s.option}>
                      <input
                        type="radio"
                        name={`q${String(i)}`}
                        checked={(r?.given ?? given[i]) === o}
                        disabled={r !== undefined}
                        onChange={() => {
                          setGiven(given.map((g, j) => (j === i ? o : g)))
                        }}
                      />
                      {o}
                    </label>
                  ))}
                </div>
              ) : (
                <input
                  className={s.input}
                  value={r?.given ?? given[i] ?? ''}
                  readOnly={r !== undefined}
                  aria-label={`Answer to: ${x.prompt}`}
                  onChange={(e) => {
                    setGiven(given.map((g, j) => (j === i ? e.target.value : g)))
                  }}
                />
              )}
              {r === undefined ? null : (
                <div className={s.graded}>
                  <span className={s.verdict}>{VERDICT[verdict(r)]}</span>{' '}
                  {verdict(r) === 'wrong' ? `You chose: ${r.given}. ` : null}
                  {r.correct ? null : `The answer: ${r.expected}.`}{' '}
                  {r.source === null ? null : (
                    <Cited text={`[${String(r.source.n)}]`} footnotes={[r.source]} />
                  )}
                </div>
              )}
            </li>
          )
        })}
      </ol>
      <div className={s.quizFoot}>
        <button
          type="button"
          className={page.button}
          onClick={() => {
            void useNotebooks.getState().grade(given)
          }}
        >
          Check answers
        </button>
        {result === null ? null : <span className={s.score}>{result.summary}</span>}
      </div>
    </div>
  )
}

function GuideView({ g }: { g: SourceGuides }): ReactElement {
  const ask = (q: string): void => {
    useNotebooks.getState().close()
    void useNotebooks.getState().ask(q)
  }
  return (
    <div className={s.doc}>
      {g.guides.map((x) => (
        <section key={x.id} className={s.docSection}>
          <h3 className={s.docHead}>{x.label}</h3>
          {!x.enabled ? <p className={s.quiet}>Switched off: not read.</p> : null}
          <ul className={s.items}>
            {x.summary.map((it, i) => (
              <li key={String(i)}>
                <ItemText it={it} footnotes={g.footnotes} />
              </li>
            ))}
          </ul>
          {x.topics.length > 0 ? (
            <div className={s.topics}>
              {x.topics.map((t) => (
                <span key={t} className={s.topic}>
                  {t}
                </span>
              ))}
            </div>
          ) : null}
          <div className={s.suggested}>
            {x.questions.map((q) => (
              <button
                key={q}
                type="button"
                className={s.suggestion}
                onClick={() => {
                  ask(q)
                }}
              >
                {q}
              </button>
            ))}
          </div>
        </section>
      ))}
    </div>
  )
}

function CardsView({ cards }: { cards: readonly CardSuggestion[] }): ReactElement {
  return (
    <div className={s.doc}>
      <p className={s.intro}>
        {String(cards.length)} suggestions. Nothing is saved here: Learn takes them in as proposals you accept
        one by one.
      </p>
      <ul className={s.cards}>
        {cards.map((c) => (
          <li key={`${c.unit_id}-${String(c.start_char)}`} className={s.card}>
            <div className={s.cardFront}>{clozeFront(c.front)}</div>
            <div className={s.cardBack}>{c.back}</div>
            <div className={s.cardQuote}>“{c.quote}”</div>
          </li>
        ))}
      </ul>
    </div>
  )
}

export function OutputView(): ReactElement {
  const view = useNotebooks((st) => st.view)
  let title = ''
  let body: ReactElement = <p className={s.quiet}>Nothing to show.</p>
  if (view.type === 'guide') {
    title = 'Source guide'
    body = <GuideView g={view.guide} />
  } else if (view.type === 'cards') {
    title = 'Cards for Learn'
    body = <CardsView cards={view.cards} />
  } else if (view.type === 'output') {
    const o = view.output
    title = o.title ?? kindLabel(o.kind)
    const parsed =
      o.kind === 'mindmap'
        ? MindMap.safeParse(o.body)
        : o.kind === 'slides'
          ? Deck.safeParse(o.body)
          : o.kind === 'audio'
            ? Script.safeParse(o.body)
            : o.kind === 'quiz'
              ? Quiz.safeParse(o.body)
              : Doc.safeParse(o.body)
    if (!parsed.success) body = <p className={s.error}>This output is in a form this page does not know.</p>
    else if (o.kind === 'mindmap')
      body = (
        <Orbit3D label="Mind map">
          <MindMapView m={parsed.data as MindMap} />
        </Orbit3D>
      )
    else if (o.kind === 'slides') body = <DeckView d={parsed.data as Deck} />
    else if (o.kind === 'audio') body = <ScriptView sc={parsed.data as Script} outputId={o.id} />
    else if (o.kind === 'quiz') body = <QuizView qz={parsed.data as Quiz} />
    else body = <DocView d={parsed.data as Doc} />
  }
  return (
    <div className={s.output} data-kind={view.type === 'output' ? view.output.kind : view.type}>
      <div className={s.outHead}>
        <h2 className={s.outTitle}>{title}</h2>
        <button
          type="button"
          className={page.button}
          onClick={() => {
            useNotebooks.getState().close()
          }}
        >
          Back to the chat
        </button>
      </div>
      <div className={s.outBody}>{body}</div>
    </div>
  )
}
