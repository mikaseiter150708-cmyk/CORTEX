// Page side of the Range views: what is read from the service before a layout request (checked with
// zod), the treemap's zoom, and the overlay of the view on screen.
import { z } from 'zod'
import { create } from 'zustand'
import { fetchBinary, getJson } from '../../lib/api'
import { isRange, type RangeOverlay, type RangeParams } from './names'

const Evidence = z.object({
  record_id: z.string(),
  num: z.number(),
  field: z.number().nullable(),
  field_name: z.string().nullable(),
  text: z.string(),
  at: z.number(),
})

export const Summary = z.object({
  entries: z.number(),
  fielded: z.number(),
  fields: z.array(
    z.object({ id: z.number(), name: z.string(), count: z.number(), share: z.number(), active: z.boolean() }),
  ),
  range: z.number(),
  entropy: z.number(),
  widest_month: z.object({ month: z.string(), start: z.number(), fields: z.number() }).nullable(),
  taxonomy: z.array(z.tuple([z.number(), z.string()])),
})

export const Bridges = z.object({
  bridges: z.array(
    z.object({
      id: z.string(),
      object_type: z.string(),
      object_id: z.string(),
      label: z.string(),
      fields: z.tuple([z.number(), z.number()]),
      field_names: z.tuple([z.string(), z.string()]),
      strength: z.number(),
      first_at: z.number(),
      evidence: z.tuple([Evidence, Evidence]),
    }),
  ),
})

export const Transfers = z.object({
  transfers: z.array(
    z.object({
      id: z.string(),
      from_field: z.number(),
      from_name: z.string(),
      to_field: z.number(),
      to_name: z.string(),
      from: Evidence,
      to: Evidence,
      similarity: z.number(),
      gap_days: z.number(),
      months: z.number(),
    }),
  ),
})

export const Lineage = z.object({
  lineage: z
    .object({
      root: z.string(),
      nodes: z.array(
        z.object({
          key: z.string(),
          kind: z.string(),
          label: z.string(),
          text: z.string(),
          field: z.number().nullable(),
          at: z.number(),
          num: z.number().nullable(),
          depth: z.number(),
          parents: z.array(z.string()),
        }),
      ),
      depth: z.number(),
      fields: z.number(),
    })
    .nullable(),
})

interface RangeState {
  /** Range: the field the treemap is zoomed into (null: all) */
  zoom: number | null
  setZoom: (f: number | null) => void
  /** Lineage: the idea to trace (null: the deepest one) */
  start: string | null
  setStart: (k: string | null) => void
  overlay: RangeOverlay | null
  overlayForm: string
  setOverlay: (form: string, o: RangeOverlay | null) => void
  /** Bridges: the bridge under the pointer (index into `overlay.bridges`) */
  hoverBridge: number | null
  setHoverBridge: (k: number | null) => void
}

export const useRange = create<RangeState>((set) => ({
  zoom: null,
  setZoom: (f) => {
    set({ zoom: f })
  },
  start: null,
  setStart: (k) => {
    set({ start: k })
  },
  overlay: null,
  overlayForm: '',
  setOverlay: (form, o) => {
    set({ overlay: o, overlayForm: form })
  },
  hoverBridge: null,
  setHoverBridge: (k) => {
    set({ hoverBridge: k })
  },
}))

async function safe<T>(f: () => Promise<T>): Promise<T | null> {
  try {
    return await f()
  } catch {
    return null
  }
}

/** Does this layout need the field column (a Range view, or Clusters by/coloured by field)? */
export function needsFields(form: string, groupBy: string, colorBy: string): boolean {
  return isRange(form) || groupBy === 'field' || colorBy === 'field'
}

/** The parameters of a layout request that needs fields (undefined otherwise); read anew every time the
 *  view is laid out, as the record may have grown. Failed reads leave their part empty: the view then
 *  says what it has not got. */
export async function rangeParams(
  form: string,
  groupBy: string,
  colorBy: string,
): Promise<RangeParams | undefined> {
  if (!needsFields(form, groupBy, colorBy)) return undefined
  const [bin, summary] = await Promise.all([
    safe(() => fetchBinary('/api/range/records.bin')),
    safe(() => getJson(Summary, '/api/range')),
  ])
  const names: Record<number, string> = {}
  for (const [id, name] of summary?.taxonomy ?? []) names[id] = name
  const st = useRange.getState()
  const wantsBridges = form === 'bridges' || form === 'fieldtime'
  const [bridges, transfers, lineage] = await Promise.all([
    wantsBridges ? safe(() => getJson(Bridges, '/api/range/bridges?limit=60')) : Promise.resolve(null),
    form === 'transfers' ? safe(() => getJson(Transfers, '/api/range/transfers')) : Promise.resolve(null),
    form === 'lineage'
      ? safe(() =>
          getJson(
            Lineage,
            `/api/range/lineage${st.start !== null ? `?start=${encodeURIComponent(st.start)}` : ''}`,
          ),
        )
      : Promise.resolve(null),
  ])
  return {
    bin,
    names,
    summary,
    bridges: bridges?.bridges ?? null,
    transfers: transfers?.transfers ?? null,
    lineage: lineage?.lineage ?? null,
    zoom: form === 'range' ? st.zoom : null,
  }
}
