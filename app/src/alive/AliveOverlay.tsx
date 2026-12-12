// The DOM parts of the phase-6 sequences (09 §9.11–9.13, §9.22), read from `useAliveFx`, which the
// engine's clock writes every frame (canvas/signatures/alive.ts):
// * the crystal's edges drawing themselves, the two chain links and the fingerprint (seal);
// * the folding proof card and its flight (proof);
// * the old thought of the screensaver (idle);
// * the seal status line with the time-stamp beam and PENDING → CONFIRMED (stamp, and the seal in Off).
import type { ReactElement } from 'react'
import { SplitFlap } from '../design/SplitFlap'
import { Seal } from '../design/icons'
import { beam, sealPhase } from './motion'
import { useAliveFx, shortDay, type SealFx } from './fx'
import { ProofFold, TimestampBeam } from './MotionParts'
import s from './alive.module.css'

const EDGES: [number, number][] = [
  ...Array.from({ length: 6 }, (_, i): [number, number] => [i, (i + 1) % 6]),
  ...Array.from({ length: 6 }, (_, i): [number, number] => [i, 6]),
  ...Array.from({ length: 6 }, (_, i): [number, number] => [i, 7]),
]

const HEX = '0123456789abcdef'

/** The fingerprint's first 8 hex signs, scrambling into place over 400 ms (09 §9.15). */
function scramble(fp: string, p: number, seed: number): string {
  const want = fp.slice(0, 8)
  return want
    .split('')
    .map((c, i) => (p >= (i + 1) / 8 ? c : (HEX[(Math.floor(seed * 7 + i * 5) + i) % 16] ?? '0')))
    .join('')
}

function Crystal({ f }: { f: SealFx }): ReactElement | null {
  const ph = sealPhase(f.t, f.mode)
  if (ph === null || f.center === null) return null
  const [cx, cy] = f.center
  const draw =
    f.mode === 'calm'
      ? 0
      : ph.phase === 'crystal'
        ? ph.p
        : ph.phase === 'chain'
          ? 1
          : ph.phase === 'release'
            ? 1 - ph.p
            : 0
  const chain =
    f.mode === 'calm'
      ? ph.phase === 'chain'
        ? ph.p
        : 0
      : ph.phase === 'chain'
        ? ph.p
        : ph.phase === 'release'
          ? 1 - Math.min(1, ph.p * 1.5)
          : 0
  const bottom = f.corners[7] ?? [cx, cy + 80]
  const linkY = bottom[1] + 42
  const linkW = 34
  const fpP = f.mode === 'calm' ? 1 : Math.min(1, (f.t - 2100) / 400)
  return (
    <svg className={s.crystal} aria-hidden="true">
      {draw > 0
        ? EDGES.map(([a, b], k) => {
            const p = f.corners[a] ?? [cx, cy]
            const q = f.corners[b] ?? [cx, cy]
            const len = Math.hypot(q[0] - p[0], q[1] - p[1])
            return (
              <line
                key={k}
                x1={p[0]}
                y1={p[1]}
                x2={q[0]}
                y2={q[1]}
                stroke="currentColor"
                strokeWidth={1}
                strokeDasharray={len}
                strokeDashoffset={len * (1 - draw)}
                opacity={0.85}
              />
            )
          })
        : null}
      {chain > 0 ? (
        <g opacity={Math.min(1, chain * 2)}>
          {/* yesterday's link, whole */}
          <ellipse
            cx={cx - linkW * 0.55}
            cy={linkY}
            rx={linkW / 2}
            ry={11}
            fill="none"
            stroke="currentColor"
          />
          {/* the new link draws itself in 500 ms and interlocks */}
          <ellipse
            cx={cx + linkW * 0.55}
            cy={linkY}
            rx={linkW / 2}
            ry={11}
            fill="none"
            stroke="currentColor"
            pathLength={1}
            strokeDasharray={1}
            strokeDashoffset={1 - Math.min(1, chain * 1.8)}
          />
          {chain > 0.5 ? <circle cx={cx} cy={linkY} r={2.5 * (1.5 - chain)} fill="currentColor" /> : null}
          <text x={cx} y={linkY + 30} textAnchor="middle" className={s.crystalFp}>
            {scramble(f.fingerprint, fpP, Math.floor(f.t / 50))}
          </text>
        </g>
      ) : null}
    </svg>
  )
}

/** Over the canvas: the seal's crystal and links, the proof card, the screensaver's old thought. */
export function AliveOverlay(): ReactElement {
  const seal = useAliveFx((st) => st.seal)
  const proof = useAliveFx((st) => st.proof)
  const idle = useAliveFx((st) => st.idle)
  return (
    <>
      {seal === null ? null : <Crystal f={seal} />}
      {proof === null ? null : (
        <ProofFold t={proof.t} mode={proof.mode} excerpt={proof.excerpt} from={proof.from} to={proof.to} />
      )}
      {idle?.quote ? (
        <figure className={s.idleQuote} style={{ opacity: idle.alpha }}>
          <blockquote>{idle.quote.text}</blockquote>
          <figcaption>You · {shortDay(idle.quote.day)}</figcaption>
        </figure>
      ) : null}
    </>
  )
}

/** The seal's line in the status area (09 §9.11 Off, §9.12): "Sealed · 2 Dec 2026 · 4f9a1c2e" and the
 *  stamp's state; the beam shoots up from its seal. Shown only after such an event. */
export function SealStatus(): ReactElement | null {
  const line = useAliveFx((st) => st.sealLine)
  const stamp = useAliveFx((st) => st.stamp)
  const note = useAliveFx((st) => st.proofNote)
  if (line === null && note === null) return null
  const confirmed = stamp !== null && (stamp.mode !== 'full' || (beam(stamp.t, 'full')?.confirmed ?? true))
  return (
    <div className={s.sealStatus} aria-live="polite">
      {line === null ? null : (
        <div className={s.sealRow}>
          <span className={s.sealGlyph}>
            <Seal state="verified" size={12} title="Sealed" />
            {stamp === null ? null : <TimestampBeam t={stamp.t} mode={stamp.mode} />}
          </span>
          <span>{line}</span>
          {stamp === null ? null : (
            <span className={s.stampWord}>
              {stamp.mode === 'full' ? (
                <SplitFlap value={confirmed ? 'CONFIRMED' : 'PENDING  '} motion="full" initial="PENDING  " />
              ) : confirmed ? (
                'CONFIRMED'
              ) : (
                'PENDING'
              )}
            </span>
          )}
        </div>
      )}
      {note === null ? null : <div className={s.sealRow}>{note}</div>}
    </div>
  )
}
