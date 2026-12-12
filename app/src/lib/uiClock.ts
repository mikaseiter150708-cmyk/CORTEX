// The clock of UI animations driven from script (scramble, split-flap) and of CSS animations in film
// mode (09 §11, §12): wall time normally; in film mode a virtual clock that the recorder advances
// frame by frame, so every animation in a recording is frame-exact.

// In film mode (`#film`) the UI clock is virtual from the very start and stands at 0 until the recorder
// steps it, so anything that reads the clock before the first frame (a counter that mounts while the
// page loads) is timed from frame 0, not from a wall-clock moment before the recording.
// the `film` parameter itself: `#startfilm=off` (the start film switched off) is not film mode — it
// once froze the boot's text scramble on the first run, the sidebar stayed blank (agent S, phase 7)
export function filmHash(hash: string): boolean {
  return new URLSearchParams(hash.replace(/^#/, '')).has('film')
}
const FILM = typeof window !== 'undefined' && filmHash(window.location.hash)
let virtualMs: number | null = FILM ? 0 : null
const paused = new WeakSet<Animation>()

let bootT0: number | null = null
const bootWaiters = new Set<() => void>()

/** The boot sequence starts now (09 §9.1): its text scramble and counter rolls count from here. */
export function markBootStart(): void {
  bootT0 = uiClock.now()
  for (const f of bootWaiters) f()
  bootWaiters.clear()
}

/** UI-clock time the boot started, or null before it. */
export function bootStart(): number | null {
  return bootT0
}

/** Call `f` once the boot has started (at once if it has). Returns an unsubscribe. */
export function onBootStart(f: () => void): () => void {
  if (bootT0 !== null) {
    f()
    return () => undefined
  }
  bootWaiters.add(f)
  return () => {
    bootWaiters.delete(f)
  }
}

export const uiClock = {
  now(): number {
    return virtualMs ?? performance.now()
  },
  get film(): boolean {
    return virtualMs !== null
  },
}

/** Film mode: advance UI time by `dt` seconds and step every CSS/Web animation by the same amount. */
export function stepUi(dt: number): void {
  virtualMs ??= performance.now()
  virtualMs += dt * 1000
  for (const a of document.getAnimations()) {
    if (!paused.has(a)) {
      // a new animation started during the last frame interval: it is one frame in when this frame shows
      // (at 0 a flip or slide would be invisible for a whole frame: blank split-flap digits)
      a.pause()
      a.currentTime = dt * 1000
      paused.add(a)
      continue
    }
    a.currentTime = Number(a.currentTime ?? 0) + dt * 1000
  }
}
