// Review → Daily Review (02 §8.4, 08 §5.24): from 04:00 a few highlights come back, one card each —
// the words, their article and date, and "Since then you thought" with up to three of your later
// entries. Keep (more often), Less often, Turn into card (a cloze in Learn, scheduled like every card),
// Done. Keys: K, L, C, D. Deep link: `#page=daily`.
import { useEffect, type ReactElement } from 'react'
import { ReviewSwitch } from '../alive/TodayPage'
import page from '../ledger/ledger.module.css'
import { day } from '../lib/format'
import { useNav } from '../lib/nav'
import { useReader } from './store'
import s from './reader.module.css'

const KEYS: Record<string, 'keep' | 'less' | 'card' | 'done'> = { k: 'keep', l: 'less', c: 'card', d: 'done' }

export function DailyReviewPage(): ReactElement {
  const review = useReader((st) => st.review)
  const error = useReader((st) => st.error)
  const notice = useReader((st) => st.notice)

  useEffect(() => {
    window.__cortexReader = useReader
    // the Reader's last line ("Highlighted. Press N …") belongs to the Reader, not here (critic 8A D1)
    useReader.setState({ notice: null })
    void useReader.getState().loadReview()
    return () => {
      useReader.setState({ notice: null })
    }
  }, [])

  useEffect(() => {
    const onKey = (e: KeyboardEvent): void => {
      if (e.metaKey || e.ctrlKey || e.altKey) return
      if (e.target instanceof HTMLInputElement || e.target instanceof HTMLTextAreaElement) return
      const first = useReader.getState().review?.cards[0]
      if (first === undefined) return
      const action = KEYS[e.key.toLowerCase()]
      if (action === undefined) return
      e.preventDefault()
      e.stopPropagation()
      void useReader.getState().act(first.highlight.id, action)
    }
    document.addEventListener('keydown', onKey, true)
    return () => {
      document.removeEventListener('keydown', onKey, true)
    }
  }, [])

  const card = review?.cards[0]
  return (
    <section className={page.page} aria-label="Review, Daily Review" data-page="daily">
      <header className={page.head}>
        <div className={page.headText}>
          <div className="label">Review / Daily Review</div>
          <h1 className={page.title}>Daily Review</h1>
        </div>
        <div className={page.actions}>
          <ReviewSwitch />
        </div>
      </header>
      {error !== null ? <div className={s.banner}>{error}</div> : null}
      <div className={s.daily}>
        {review === null ? null : (
          <div className={s.dailyHead}>
            <span className={s.count}>
              {review.day} · {String(review.drawn)} drawn · {String(review.done)} done ·{' '}
              {review.total.toLocaleString('en-US')} highlights in all
            </span>
            <span className={s.dots} aria-hidden="true">
              {Array.from({ length: review.drawn }, (_, i) => (
                <span key={String(i)} data-done={i < review.done} />
              ))}
            </span>
          </div>
        )}
        {review?.empty != null ? <p className={s.empty}>{review.empty}</p> : null}
        {card === undefined ? null : (
          <article key={card.highlight.id} className={s.card} aria-label="Highlight">
            <blockquote className={s.cardQuote}>{card.highlight.text}</blockquote>
            <div className={s.cardSource}>
              {card.highlight.title} · highlighted {day(card.highlight.created_at)}
              {card.highlight.url !== null ? ` · ${card.highlight.url}` : ''}
            </div>
            {card.highlight.notes.length > 0 ? (
              <div className={s.cardNotes}>
                {card.highlight.notes.map((n) => (
                  <p key={n.record_id}>
                    <span className="label">Your note</span> {n.text}
                  </p>
                ))}
              </div>
            ) : null}
            <div className={s.since}>
              <div className="label">Since then you thought</div>
              {card.since.length === 0 ? (
                <p className={s.quiet}>Nothing yet. It is still all the author’s.</p>
              ) : (
                <ul className={s.conn}>
                  {card.since.map((c) => (
                    <li key={c.record_id}>
                      <div className={s.connText}>{c.text}</div>
                      <div className={s.connMeta}>
                        {day(c.created_at)}
                        {c.conversation !== null ? ` · ${c.conversation}` : ''}
                      </div>
                    </li>
                  ))}
                </ul>
              )}
            </div>
            <div className={s.cardActions}>
              <button
                type="button"
                className={page.button}
                onClick={() => {
                  void useReader.getState().act(card.highlight.id, 'keep')
                }}
              >
                Keep <span className={s.key}>K</span>
              </button>
              <button
                type="button"
                className={page.button}
                onClick={() => {
                  void useReader.getState().act(card.highlight.id, 'less')
                }}
              >
                Less often <span className={s.key}>L</span>
              </button>
              <button
                type="button"
                className={page.button}
                title="A cloze card in Learn, with this highlight as its source"
                onClick={() => {
                  void useReader.getState().act(card.highlight.id, 'card')
                }}
              >
                Turn into card <span className={s.key}>C</span>
              </button>
              <button
                type="button"
                className={page.ghost}
                onClick={() => {
                  void useReader.getState().act(card.highlight.id, 'done')
                }}
              >
                Done <span className={s.key}>D</span>
              </button>
            </div>
          </article>
        )}
        {notice !== null ? (
          <p className={s.quiet}>
            {notice}{' '}
            {notice.startsWith('A cloze card') ? (
              <button
                type="button"
                className={page.ghost}
                onClick={() => {
                  useNav.getState().setPage('learn')
                }}
              >
                Open Learn
              </button>
            ) : null}
          </p>
        ) : null}
      </div>
    </section>
  )
}
