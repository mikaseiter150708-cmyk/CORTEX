// The phase-8 canvas views (D-065): the Lab's Candidates and Hypothesis tree (13 §2.3–2.4), the
// Scoreboard (13 §2.5) and the Session Spectrum (14 §3): names, the data the page reads for them and
// hands to the worker, and the overlay the worker returns. Nothing here loads the worker's code
// (spec 20 §3.3: the page must not run the worker's module).

export const LAB_FORMS = ['candidates', 'tree', 'scoreboard', 'spectrum'] as const

export type LabName = (typeof LAB_FORMS)[number]

export function isLab(f: string): f is LabName {
  return (LAB_FORMS as readonly string[]).includes(f)
}

/** Button labels (lens ANSWERS section and the Lab's tab bar). */
export const LAB_LABELS: Record<LabName, string> = {
  candidates: 'Candidates',
  tree: 'Hypothesis tree',
  scoreboard: 'Scoreboard',
  spectrum: 'Spectrum',
}

export const LAB_QUESTIONS: Record<LabName, string> = {
  candidates: 'Which of my thoughts could belong together?',
  tree: 'Which path did the search take, and which one won?',
  scoreboard: 'Which model answers my hard questions best?',
  spectrum: 'What happened in my sessions, and when?',
}

/** `GET /api/lab/run` (crates/cortex-core/src/labviews/run.rs). */
export interface RunItem {
  ty: string
  id: string
  num: number | null
  at: number
  space: string | null
  label: string
}
export interface RunThread {
  a: number
  c: number
  anchor: number | null
  cos: number
  stage: 'band' | 'near' | 'graph' | 'blocked' | 'duplicate' | 'kept'
  score: number | null
  rank: number | null
  idea: string | null
}
export interface LabRun {
  method: 'vectors' | 'words'
  at: number
  items: RunItem[]
  anchors: number[]
  threads: RunThread[]
  examined: number
  kept: number
  cut_pct: number
  cuts: { band: number; near: number; graph: number; blocked: number; duplicate: number }
  best: number | null
  shots: number[]
}

/** `GET /api/lab/scoreboard`. */
export interface ScorePoint {
  month: string
  x: number
  wins: number
  trials: number
  share: number | null
}
export interface ScoreLine {
  model: string
  connected: string
  points: ScorePoint[]
  last: number | null
}
export interface Scoreboard {
  demo: boolean
  runs: number
  lines: ScoreLine[]
  cells: { model: string; task_kind: string; trials: number; score: number | null; too_few: boolean }[]
  costs: { task_kind: string; runs: number; close_minor: number; check_minor: number }[]
  spaces: { space: string | null; name: string; asked: number; closed: number }[]
}

/** `GET /api/spectrum`. */
export interface SpectrumSession {
  id: string
  title: string | null
  source: string
  start: number
  duration_ms: number
  events: number
  types: number[]
}

/** Kinds of event, the fan's angles bottom to top (labviews/spectrum.rs TYPES). */
export const EVENT_TYPES = ['you', 'ai', 'read', 'edit', 'run', 'tool', 'other'] as const
export const EVENT_LABELS: Record<(typeof EVENT_TYPES)[number], string> = {
  you: 'You',
  ai: 'AI',
  read: 'Read',
  edit: 'Edit',
  run: 'Run',
  tool: 'Output, other tools',
  other: 'Other',
}

/** What the page sends with a layout request of a Lab view. */
export interface LabParams {
  run: LabRun | null
  score: Scoreboard | null
  sessions: SpectrumSession[] | null
  /** `GET /api/spectrum/events.bin` for `sessions` (12 bytes per event) */
  events: ArrayBuffer | null
  /** Spectrum: one big fan (the first session) or small multiples of all */
  multiples: boolean
}

/** A mark in world space, drawn as DOM over the canvas (labels, dials, counters). */
export interface LabMark {
  x: number
  y: number
  z: number
  kind: 'box' | 'title' | 'tick' | 'dial' | 'shot' | 'value' | 'row'
  text: string
  /** second line (mono metrics) */
  sub?: string
  /** dials and shots: 0–1 */
  value?: number
  /** bright (the chosen shot, the best path) */
  hot?: boolean
  /** data colour index */
  color?: number
  /** placement: text to the right of, left of, above or centred on the point */
  align?: 'right' | 'left' | 'above' | 'center'
}

/** Curves and marks of a Lab view, in world space (drawn by `LabLines.tsx`). */
export interface LabOverlay {
  /** 9 floats per curve: start, control, end of a quadratic Bézier (x, y, z each) */
  curves: Float32Array
  /** per curve: 0 cut thread, 1 kept thread, 2 best/hot, 3 feed (dial → ellipse), 4 branch, 5 axis or
   *  grid line, 6 model line, 7 dashed mark, 8 time ring */
  cls: Uint8Array
  /** per curve: seconds into the view's arrival when it leaves (cut threads) or arrives (branches) */
  at: Float32Array
  /** per curve: data colour index, 255 = the class's own colour */
  color: Uint8Array
  /** dots (scoreboard rows): x, y, z, radius in px, filled (1) or hollow (0) */
  dots: Float32Array
  marks: LabMark[]
  /** Candidates: the counter's numbers (13 test 14) */
  counter?: { examined: number; kept: number; cutPct: number }
  /** Spectrum: the session whose log runs below (the first one) */
  logSession?: string
  /** Scoreboard: the data are the marked demo rows */
  demo?: boolean
  /** how long the arrival animation takes (s) */
  seconds: number
}

/** Curve classes (`LabOverlay.cls`). */
export const CLS = {
  cut: 0,
  kept: 1,
  hot: 2,
  feed: 3,
  branch: 4,
  axis: 5,
  model: 6,
  dashed: 7,
  ring: 8,
} as const
