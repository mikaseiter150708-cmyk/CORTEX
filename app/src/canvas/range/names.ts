// The five Range views of spec 19 §2 (Range, Bridges, Fields × Time, Transfers, Lineage): names, the
// data the page fetches for them and hands to the worker, the overlay the worker returns. Nothing here
// loads the worker's code (spec 20 §3.3: the page must not run the worker's module).

export const RANGE_FORMS = ['range', 'bridges', 'fieldtime', 'transfers', 'lineage'] as const

export type RangeName = (typeof RANGE_FORMS)[number]

export function isRange(f: string): f is RangeName {
  return (RANGE_FORMS as readonly string[]).includes(f)
}

/** Button labels of the lens's ANSWERS section, in its order. */
export const RANGE_LABELS: Record<RangeName, string> = {
  range: 'Range',
  bridges: 'Bridges',
  fieldtime: 'Fields × Time',
  transfers: 'Transfers',
  lineage: 'Lineage',
}

export const RANGE_QUESTIONS: Record<RangeName, string> = {
  range: 'In how many fields do I think?',
  bridges: 'Where do I connect fields?',
  fieldtime: 'When was I where?',
  transfers: 'What did I carry from one field to another?',
  lineage: 'Where does this idea come from?',
}

/** `GET /api/range` (crates/cortex/src/range_api.rs). */
export interface RangeSummary {
  entries: number
  fielded: number
  fields: { id: number; name: string; count: number; share: number; active: boolean }[]
  range: number
  entropy: number
  widest_month: { month: string; start: number; fields: number } | null
  taxonomy: [number, string][]
}

export interface Evidence {
  record_id: string
  num: number
  field: number | null
  field_name: string | null
  text: string
  at: number
}

/** `GET /api/range/bridges`. */
export interface BridgeData {
  id: string
  object_type: string
  object_id: string
  label: string
  fields: [number, number]
  field_names: [string, string]
  strength: number
  first_at: number
  evidence: [Evidence, Evidence]
}

/** `GET /api/range/transfers`. */
export interface TransferData {
  id: string
  from_field: number
  from_name: string
  to_field: number
  to_name: string
  from: Evidence
  to: Evidence
  similarity: number
  gap_days: number
  months: number
}

/** `GET /api/range/lineage`. */
export interface LineageNode {
  key: string
  kind: string
  label: string
  text: string
  field: number | null
  at: number
  num: number | null
  depth: number
  parents: string[]
}
export interface LineageData {
  root: string
  nodes: LineageNode[]
  depth: number
  fields: number
}

/** What the page sends with a layout request of a Range view, or of Clusters by field (19 §5). */
export interface RangeParams {
  /** `GET /api/range/records.bin`: 8 bytes per fielded entry (num u32, field, weight, field 2, weight 2) */
  bin: ArrayBuffer | null
  /** field id → name */
  names: Record<number, string>
  summary: RangeSummary | null
  bridges: BridgeData[] | null
  transfers: TransferData[] | null
  lineage: LineageData | null
  /** Range: the field the treemap is zoomed into (null: all fields) */
  zoom: number | null
}

/** Lines, boxes and marks over the particles, in world coordinates (drawn by `RangeLines.tsx`). */
export interface RangePath {
  pts: number[] // x, y, z triples
  cls: 'bundle' | 'arc' | 'link' | 'marker'
  color?: number
}
export interface RangeRect {
  /** x0, y0, x1, y1, z */
  r: [number, number, number, number, number]
  cls: 'field' | 'project' | 'box' | 'root' | 'cell'
  color?: number
  /** Range: the field a click zooms into */
  field?: number
}
export interface RangeDot {
  x: number
  y: number
  z: number
  r: number
  cls: 'bridge' | 'end' | 'marker'
  color?: number
  /** Bridges: index into `bridges` for the hover card */
  bridge?: number
}
export interface RangeOverlay {
  paths: RangePath[]
  rects: RangeRect[]
  dots: RangeDot[]
  /** Bridges: the bridges in the order of their dots (the hover card shows their evidence) */
  bridges?: BridgeData[]
  /** Lineage: the chosen idea for the right-hand column */
  idea?: { label: string; text: string; field: string | null; at: number; kind: string }
}

/** The colour of a field: one of the twelve data colours, fixed by the field's id. */
export function fieldColor(id: number): number {
  return (((id - 1) % 12) + 12) % 12
}
