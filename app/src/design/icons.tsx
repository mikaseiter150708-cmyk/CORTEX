// Own icon set (spec/08 §2.9): 12 × 12 grid, 1 px square strokes, currentColor, no fills except the seal.
import type { ReactElement } from 'react'

const P = {
  brain: 'M1.5 6.5c0-2.5 2-4.5 4.5-4.5s4.5 2 4.5 4.5M1.5 9.5h9',
  navigator: 'M1.5 2.5h4l1 1.5h4v5.5h-9z',
  numbers: 'M2.5 10.5v-3M6 10.5v-7M9.5 10.5v-5',
  // a heartbeat line (Pulse, 12 §1)
  pulse: 'M1 6.5h2.5l1.5-3.5l2 6l1.5-2.5h2.5',
  timeline: 'M1.5 6h9M3 4v4M6 3v6M9 4.5v3',
  you: 'M6 6.5a2 2 0 1 0 0-4a2 2 0 0 0 0 4zM2.5 10.5c.6-2 2-3 3.5-3s2.9 1 3.5 3',
  lab: 'M4.5 1.5v3.5l-3 5.5h9l-3-5.5V1.5M3.5 1.5h5',
  review: 'M1.5 1.5h9v9h-9zM4 6l1.5 1.5L8 4.5',
  files: 'M2.5 1.5h5l2 2v7h-7zM7.5 1.5v2h2',
  learn: 'M1.5 3.5l4.5-2l4.5 2l-4.5 2zM3.5 4.5v3c1.3 1 3.7 1 5 0v-3',
  plus: 'M6 2v8M2 6h8',
  activity: 'M3 9.5v-3M6 9.5v-7M9 9.5v-5',
  settings: 'M4 1.5h4l2.5 2.5v4l-2.5 2.5h-4l-2.5-2.5v-4zM5.5 5.5h1v1h-1z',
  close: 'M2.5 2.5l7 7M9.5 2.5l-7 7',
  collapse: 'M2 6h8M4.5 3.5L2 6l2.5 2.5',
  expand: 'M2 6h8M7.5 3.5L10 6l-2.5 2.5',
  search: 'M1.5 1.5h6v6h-6zM7.5 7.5l3 3',
  ask: 'M6 1L7.2 4.8L11 6L7.2 7.2L6 11L4.8 7.2L1 6L4.8 4.8z',
  chevronDown: 'M3 4.5l3 3l3-3',
  // chevronDown turned a quarter left in the path itself: a CSS rotation of the icon made WebKit
  // count the whole lens panel's layer 3 × wider than it is (7 MB instead of 2 at 2x, spec 20 §3.3)
  chevronRight: 'M4.5 9l3-3l-3-3',
  ledger: 'M2 3h8M2 6h8M2 9h8',
} as const

export type IconName = keyof typeof P

export function Icon({ name, size = 12 }: { name: IconName; size?: number }): ReactElement {
  return (
    <svg width={size} height={size} viewBox="0 0 12 12" fill="none" aria-hidden="true">
      <path
        d={P[name]}
        stroke="currentColor"
        strokeWidth={1}
        strokeLinecap="square"
        strokeLinejoin="miter"
        vectorEffect="non-scaling-stroke"
      />
    </svg>
  )
}

export type SealState = 'verified' | 'unverified' | 'open' | 'pending' | 'broken' | 'forgotten'

const SEAL_TEXT: Record<SealState, string> = {
  verified: 'Verified',
  unverified: 'Unverified',
  open: 'Open',
  pending: 'Pending',
  broken: 'Broken',
  forgotten: 'Forgotten',
}

/** Seal symbol of 08 §3.18; never the only information (the word sits next to it in tables). */
export function Seal({
  state,
  size = 8,
  title,
}: {
  state: SealState
  size?: number
  title: string
}): ReactElement {
  const r = size / 2 - 0.5
  const c = size / 2
  return (
    <svg
      width={size}
      height={size}
      viewBox={`0 0 ${String(size)} ${String(size)}`}
      role="img"
      aria-label={title}
    >
      <title>{title}</title>
      <circle
        cx={c}
        cy={c}
        r={r}
        fill={state === 'verified' ? 'var(--text)' : state === 'broken' ? 'var(--danger)' : 'none'}
        stroke={
          state === 'open'
            ? 'var(--text-2)'
            : state === 'forgotten'
              ? 'var(--text-3)'
              : state === 'broken'
                ? 'var(--danger)'
                : 'var(--text)'
        }
        strokeWidth={1}
        strokeDasharray={state === 'open' ? `${String(r * 0.8)} ${String(r * 0.77)}` : undefined}
      />
      {state === 'pending' ? (
        <path
          d={`M${String(c)} ${String(c - r)}A${String(r)} ${String(r)} 0 0 0 ${String(c)} ${String(c + r)}z`}
          fill="var(--text)"
        />
      ) : null}
      {/* broken: a 1 px diagonal in the surface colour; forgotten: a stroke across the ring (08 §3.18) */}
      {state === 'broken' ? (
        <path
          d={`M${String(c - r * 0.7)} ${String(c + r * 0.7)}L${String(c + r * 0.7)} ${String(c - r * 0.7)}`}
          stroke="var(--bg)"
          strokeWidth={1}
        />
      ) : null}
      {state === 'forgotten' ? (
        <path d={`M0 ${String(c)}H${String(size)}`} stroke="var(--text-3)" strokeWidth={1} />
      ) : null}
    </svg>
  )
}

export function sealWord(s: SealState): string {
  return SEAL_TEXT[s]
}

/** Authorship mark of 08 §3.17. */
export function AuthorMark({
  author,
  client,
}: {
  author: 'human' | 'machine' | 'quoted'
  client?: string | null
}): ReactElement {
  const title =
    author === 'human'
      ? 'Your words'
      : author === 'machine'
        ? `Machine words · ${client ?? 'AI'}`
        : 'Quoted · not your words'
  return (
    <svg width={6} height={6} viewBox="0 0 6 6" role="img" aria-label={title}>
      <title>{title}</title>
      {author === 'human' ? <rect x={0} y={0} width={6} height={6} fill="var(--human)" /> : null}
      {author === 'machine' ? (
        <rect x={0.5} y={0.5} width={5} height={5} fill="none" stroke="var(--machine)" strokeWidth={1} />
      ) : null}
      {author === 'quoted' ? (
        <rect
          x={0.5}
          y={0.5}
          width={5}
          height={5}
          fill="none"
          stroke="var(--quoted)"
          strokeWidth={1}
          strokeDasharray="1.5 1"
        />
      ) : null}
    </svg>
  )
}
