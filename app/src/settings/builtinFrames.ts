// spec 22 §5, test 10: while the built-in AI works, the window says how fluid it is. Every 5 s the
// frames drawn since the last look become a frame rate; the service pauses between the model's
// requests while it is below 55 fps and lets go again from 58 fps. A hidden window draws nothing and
// reports nothing.
import { z } from 'zod'
import { vizIndex } from '../canvas/vizIndex'
import { sendJson } from '../lib/api'

export const PERIOD_MS = 5000

/** The frame rate between two looks at the engine's frame counter; null when nothing was drawn. */
export function fpsBetween(framesBefore: number, framesNow: number, ms: number): number | null {
  const n = framesNow - framesBefore
  if (n <= 0 || ms <= 0) return null
  return (n * 1000) / ms
}

/** Start reporting; returns the stop function. */
export function reportFrames(): () => void {
  let last = vizIndex.engine?.stats().frames ?? 0
  let at = performance.now()
  const t = window.setInterval(() => {
    const now = performance.now()
    const frames = vizIndex.engine?.stats().frames ?? 0
    const fps = fpsBetween(last, frames, now - at)
    last = frames
    at = now
    if (fps === null || document.visibilityState !== 'visible') return
    void sendJson(z.unknown(), '/api/builtin/frames', { fps }).catch(() => undefined)
  }, PERIOD_MS)
  return () => {
    window.clearInterval(t)
  }
}
