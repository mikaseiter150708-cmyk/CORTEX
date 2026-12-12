// "What can leave this Mac" (06 §6, 08 §5.31): every way something could leave the Mac, with its
// state, what it sends, to whom, when it was last used and where it is switched. The service computes
// the list from the switches themselves (`GET /api/outbound`, D-100), so this page can never say
// "off" while another page shows the way in use.
import { z } from 'zod'

export const Way = z.object({
  id: z.string(),
  name: z.string(),
  /** `on`, `off`, `click` (only when you click, each time) or `later` (not in this version) */
  state: z.enum(['on', 'off', 'click', 'later']),
  sends: z.string(),
  target: z.string(),
  last_used: z.number().nullable(),
  where: z.string(),
  /** the settings of `/api/settings` that switch it */
  keys: z.array(z.string()),
})
export type Way = z.infer<typeof Way>
export const Outbound = z.object({ ways: z.array(Way), on: z.number() })
export type Outbound = z.infer<typeof Outbound>

/** The state column: `ON`, `OFF`, `EACH TIME YOU CLICK`, `NOT IN THIS VERSION` (08 §5.31 `mono-s`). */
export function stateWord(w: Way): string {
  switch (w.state) {
    case 'on':
      return 'ON'
    case 'off':
      return 'OFF'
    case 'click':
      return 'EACH TIME YOU CLICK'
    default:
      return 'NOT IN THIS VERSION'
  }
}

/** "last used 3 Dec 2026", "never used", or nothing for a way that keeps no log. */
export function lastText(w: Way): string {
  if (w.state === 'later') return ''
  if (w.last_used === null) return w.id === 'agents' ? 'never read' : 'never used'
  const d = new Date(w.last_used)
  return `last ${d.toLocaleDateString('en-GB', { day: 'numeric', month: 'short', year: 'numeric', timeZone: 'UTC' })}`
}

/** The head line: how many ways are on now. */
export function headLine(o: Outbound | null): string {
  if (o === null) return 'reading…'
  return o.on === 0 ? 'nothing is switched on' : `${String(o.on)} switched on`
}

/** The row a setting key switches (the page's own switches use this to show their state). */
export function wayOf(o: Outbound | null, key: string): Way | undefined {
  return o?.ways.find((w) => w.keys.includes(key))
}
