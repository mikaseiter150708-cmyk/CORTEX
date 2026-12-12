// The DOM animations of 09 §9.12, §9.13 and §9.23 driven by the timelines of `motion.ts`:
// the time-stamp light beam, the folding proof card and the error flicker of a line. Each one has
// a cause (an event) and follows Full / Calm / Off.
import { useEffect, useRef, type ReactElement } from 'react'
import { arc, beam, cardLines, flickerKeyframes, FlickerGate, proofFold, type MotionMode } from './motion'
import s from './alive.module.css'

/** 9.12: a thin beam shoots up from the seal when a stamp is confirmed. `t`: ms on the engine clock
 *  (alive/fx.ts), so a film records it frame-exactly. */
export function TimestampBeam({ t, mode }: { t: number; mode: MotionMode }): ReactElement | null {
  const b = beam(t, mode)
  if (b === null) return null
  return (
    <span
      className={s.beam}
      aria-hidden="true"
      style={{
        transform: `scaleY(${String(b.height)})`,
        opacity: Math.min(1, b.opacity),
        maskImage: `linear-gradient(to top, transparent ${String(b.fadeFrom * 100)}%, black ${String(b.fadeFrom * 100)}%)`,
      }}
    />
  )
}

/** 9.13: the entry's card folds into a seal and flies towards the Activity corner. `from`/`to`: window
 *  CSS px; `t`: ms on the engine clock. */
export function ProofFold({
  t,
  mode,
  excerpt,
  from,
  to,
}: {
  t: number
  mode: MotionMode
  excerpt: string
  from: [number, number]
  to: [number, number]
}): ReactElement | null {
  const f = proofFold(t, mode)
  if (f === null || f.phase === 'done') return null
  const pos = f.fly === null ? from : arc(from, to, f.fly)
  const scale = f.seal > 0.5 ? 1 : f.lift / 2.5 + 0.6
  const thirds = cardLines(excerpt)
  return (
    <>
      <div
        className={s.fold}
        aria-hidden="true"
        style={{
          left: pos[0],
          top: pos[1],
          transform: `translate(-50%, -50%) scale(${String(scale)})`,
        }}
      >
        {f.seal < 1 ? (
          <div className={s.foldCard} style={{ opacity: 1 - f.seal }}>
            <div className={s.foldTop} style={{ transform: `rotateX(${String(f.top)}deg)` }}>
              {thirds[0]}
            </div>
            <div className={s.foldMid}>{thirds[1]}</div>
            <div className={s.foldBottom} style={{ transform: `rotateX(${String(f.bottom)}deg)` }}>
              {thirds[2]}
            </div>
          </div>
        ) : null}
        {f.seal > 0 ? (
          <span className={s.foldSeal} style={{ opacity: f.seal }}>
            <SealRing hash={excerpt} />
          </span>
        ) : null}
      </div>
      {f.fly !== null && f.fly > 0 ? <Sparks p={f.fly} from={from} to={to} /> : null}
    </>
  )
}

/** The seal symbol of 9.13: a ring with 24 hash strokes (their lengths from the text's hash). */
export function SealRing({ hash, size = 36 }: { hash: string; size?: number }): ReactElement {
  let h = 2166136261
  for (let i = 0; i < hash.length; i++) h = Math.imul(h ^ hash.charCodeAt(i), 16777619) >>> 0
  const r = size / 2 - 4
  return (
    <svg width={size} height={size} viewBox={`0 0 ${String(size)} ${String(size)}`} aria-hidden="true">
      <circle cx={size / 2} cy={size / 2} r={r} fill="none" stroke="currentColor" strokeWidth={1} />
      {Array.from({ length: 24 }, (_, k) => {
        const a = (k / 24) * Math.PI * 2
        const len = 2 + ((h >>> (k % 28)) & 3)
        const c = size / 2
        return (
          <line
            key={k}
            x1={c + Math.cos(a) * (r - len)}
            y1={c + Math.sin(a) * (r - len)}
            x2={c + Math.cos(a) * r}
            y2={c + Math.sin(a) * r}
            stroke="currentColor"
            strokeWidth={1}
          />
        )
      })}
    </svg>
  )
}

/** 40 sparks along the arc behind the flying seal (window CSS px). */
function Sparks({ p, from, to }: { p: number; from: [number, number]; to: [number, number] }): ReactElement {
  return (
    <svg className={s.sparks} aria-hidden="true">
      {Array.from({ length: 40 }, (_, k) => {
        const q = Math.max(0, p - (k / 40) * 0.35)
        const [x, y] = arc(from, to, q)
        const jitter = Math.sin(k * 12.9898) * 5
        return (
          <circle
            key={k}
            cx={x + jitter}
            cy={y - jitter}
            r={1}
            opacity={(1 - k / 40) * 0.9}
            fill="currentColor"
          />
        )
      })}
    </svg>
  )
}

const gate = new FlickerGate()

/** 9.23: the affected line flickers like a loose contact; the reason stands in mono. */
export function ErrorLine({
  source,
  reason,
  mode,
}: {
  source: string
  reason: string | null
  mode: MotionMode
}): ReactElement {
  const line = useRef<HTMLDivElement>(null)
  useEffect(() => {
    if (reason === null || line.current === null) return
    if (!gate.allow(source, Date.now())) return
    const k = flickerKeyframes(mode)
    if (k === null || typeof line.current.animate !== 'function') return
    line.current.animate(k.frames, { duration: k.duration, easing: 'linear' })
  }, [reason, source, mode])
  return (
    <div className={s.errorLine}>
      <div ref={line} className={s.errorRule} />
      {reason === null ? null : (
        <span className={s.mono} role="status">
          {reason.toUpperCase()}
        </span>
      )}
    </div>
  )
}
