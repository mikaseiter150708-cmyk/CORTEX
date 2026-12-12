// Memory pressure as the page knows it (20 §3.6). The service hears the macOS signal and sends the
// server-sent event `memory.pressure` with `{"level": "warn" | "critical" | "normal"}`; this store
// holds the last level. The status line reads it ("Saving memory"), and whoever holds memory that
// can be given back subscribes with `onPressure`.
import { z } from 'zod'
import { create } from 'zustand'
import { getJson } from './api'

export type PressureLevel = 'normal' | 'warn' | 'critical'

const Level = z.enum(['normal', 'warn', 'critical'])
const Event = z.object({ level: Level, jobs_held: z.boolean().optional() })
const Asked = z.object({ service: z.object({ pressure: Level }) })

/** First question to the service after the window opened, and how often it is asked again while
    the level is not normal (a lost "normal" must not leave the page saving memory for good). */
const FIRST_MS = 3000
const AGAIN_MS = 30_000

interface PressureState {
  level: PressureLevel
  /** Background jobs of the service wait (only under "critical"). */
  jobsHeld: boolean
}

export const usePressure = create<PressureState>(() => ({ level: 'normal', jobsHeld: false }))

/** Take what a `memory.pressure` event carried. Anything else leaves the level as it is. */
export function notePressure(data: unknown): void {
  const e = Event.safeParse(data)
  if (!e.success) return
  const jobsHeld = e.data.jobs_held ?? e.data.level === 'critical'
  const now = usePressure.getState()
  if (now.level !== e.data.level || now.jobsHeld !== jobsHeld)
    usePressure.setState({ level: e.data.level, jobsHeld })
}

/** The level right now. */
export function pressureLevel(): PressureLevel {
  return usePressure.getState().level
}

/**
 * Calls `fn(level, before)` whenever the level changes — and once right away when the level is
 * already not normal, so a late subscriber releases too. Returns the function that ends it.
 */
export function onPressure(fn: (level: PressureLevel, before: PressureLevel) => void): () => void {
  const now = pressureLevel()
  if (now !== 'normal') fn(now, 'normal')
  return usePressure.subscribe((st, prev) => {
    if (st.level !== prev.level) fn(st.level, prev.level)
  })
}

/** Ask the service for its level (`GET /api/memory`). A service that cannot say leaves it as it is. */
export async function syncPressure(): Promise<void> {
  try {
    const a = await getJson(Asked, '/api/memory')
    notePressure({ level: a.service.pressure })
  } catch {
    // an older service has no such route; the events still arrive
  }
}

/**
 * Keeps the level true to the service: one question shortly after the window opened (pressure may
 * have begun before it), then again every 30 s for as long as the level is not normal.
 */
export function watchPressure(): () => void {
  let again = 0
  const ask = (): void => {
    void syncPressure()
  }
  const arm = (level: PressureLevel): void => {
    if (level === 'normal') {
      window.clearInterval(again)
      again = 0
    } else if (again === 0) again = window.setInterval(ask, AGAIN_MS)
  }
  const first = window.setTimeout(ask, FIRST_MS)
  arm(pressureLevel())
  const stop = usePressure.subscribe((st) => {
    arm(st.level)
  })
  return () => {
    window.clearTimeout(first)
    window.clearInterval(again)
    stop()
  }
}
