// The person's model calls while they run (critic 8A G15): a call can take minutes, so the window
// shows its stage, the time since it started and a Cancel. The service sends `model.run` events
// (`crates/cortex/src/builtin_api.rs`) and lists the running ones at `GET /api/builtin/runs`.
import { z } from 'zod'

export const Run = z.object({
  id: z.number(),
  stage: z.string(),
  started_at: z.number(),
  cancelled: z.boolean(),
})
export type Run = z.infer<typeof Run>

export const RunEvent = z.object({ run: Run, state: z.enum(['running', 'done', 'cancelled']) })
export const Runs = z.object({ runs: z.array(Run) })

/** The runs after an event: a running run is added or updated, an ended one goes. */
export function apply(runs: readonly Run[], data: unknown): Run[] {
  const e = RunEvent.safeParse(data)
  if (!e.success) return [...runs]
  const rest = runs.filter((r) => r.id !== e.data.run.id)
  return e.data.state === 'running' ? [...rest, e.data.run].sort((a, b) => a.id - b.id) : rest
}

/** `0:42`, `12:05` — minutes and seconds since the start. */
export function elapsed(startedAt: number, now: number): string {
  const s = Math.max(0, Math.floor((now - startedAt) / 1000))
  return `${String(Math.floor(s / 60))}:${String(s % 60).padStart(2, '0')}`
}
