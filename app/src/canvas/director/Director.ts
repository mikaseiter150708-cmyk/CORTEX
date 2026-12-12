// The director (09 §8): every large animation is a request; it decides what runs, what waits and what
// is cut short. Channels: `major` at most one, `overlay` at most three, `micro` unbounded. A request of
// equal or higher priority (smaller number) cuts the running major short (`fast`); morph → morph is a
// redirect handled by the engine. Lower priorities queue (max 8, the oldest of the lowest drops).
// Each sequence writes performance marks `cx:<id>:<phase>` for timeline tests.

export type Channel = 'major' | 'overlay' | 'micro'
export type Priority = 0 | 1 | 2 | 3 | 4
export type AbortMode = 'snap' | 'fast' | 'reverse'
export type SignatureId =
  | 'boot'
  | 'birth'
  | 'morph'
  | 'dimension'
  | 'click'
  | 'magnet'
  | 'search'
  | 'scrub'
  | 'panels'
  | 'startfilm'
  | 'recall'
  | 'answer'
  | 'lesson'
  | 'undo'

export interface SequenceHandle {
  done: Promise<'completed' | 'aborted'>
  abort(mode: AbortMode): void
}

export interface SequenceSpec {
  id: SignatureId
  channel: Channel
  priority: Priority
  ttlMs?: number
  run(): SequenceHandle
}

interface Ticket {
  spec: SequenceSpec
  at: number
}

export function mark(id: string, phase: string): void {
  try {
    performance.mark(`cx:${id}:${phase}`)
  } catch {
    // marks are diagnostics only
  }
}

/** A sequence that ends by itself after `ms` of engine time (virtual in film/test mode). */
export function timed(ms: number, start: () => void, end: () => void): SequenceHandle {
  let finish: (r: 'completed' | 'aborted') => void = () => undefined
  const done = new Promise<'completed' | 'aborted'>((res) => {
    finish = res
  })
  start()
  const timer = director.after(ms / 1000, () => {
    end()
    finish('completed')
  })
  return {
    done,
    abort: () => {
      director.cancelTimer(timer)
      end()
      finish('aborted')
    },
  }
}

/** Undo plays the last sequence backwards 1.25× as fast (09 §8.4). */
export const UNDO_TEMPO = 1.25

/** How long a form change runs in ms (09 §9.3: 1,200 Full, 900 Calm, a 240 ms swap Off); an undo
 *  runs the same morph backwards at `UNDO_TEMPO` (Off has no rewind: it swaps). */
export function morphMs(motion: 'full' | 'calm' | 'off', reverse: boolean): number {
  const base = motion === 'off' ? 240 : motion === 'calm' ? 900 : 1200
  return reverse && motion !== 'off' ? base / UNDO_TEMPO : base
}

/** The engine's own flight time for an undo (its forward flow runs 1.6 s Full, 0.95 s Calm). */
export function undoSeconds(motion: 'full' | 'calm' | 'off'): number {
  return (motion === 'calm' ? 0.95 : 1.6) / UNDO_TEMPO
}

export class Director {
  /** engine time in seconds; set by the canvas (virtual in film/test mode) */
  now: () => number = () => performance.now() / 1000
  private timers = new Map<number, { at: number; fn: () => void }>()
  private nextTimer = 1

  /** Run `fn` after `seconds` of engine time. */
  after(seconds: number, fn: () => void): number {
    const id = this.nextTimer++
    this.timers.set(id, { at: this.now() + seconds, fn })
    return id
  }

  cancelTimer(id: number): void {
    this.timers.delete(id)
  }

  /** Called by the engine once per frame. */
  tick(): void {
    const t = this.now()
    for (const [id, x] of this.timers) {
      if (x.at <= t) {
        this.timers.delete(id)
        x.fn()
      }
    }
  }

  private major: { spec: SequenceSpec; handle: SequenceHandle } | null = null
  private overlays: { spec: SequenceSpec; handle: SequenceHandle }[] = []
  private queue: Ticket[] = []

  isMajorRunning(): boolean {
    return this.major !== null
  }

  request(spec: SequenceSpec): void {
    if (spec.channel === 'micro') {
      this.start(spec)
      return
    }
    if (spec.channel === 'overlay') {
      if (this.overlays.length >= 3) {
        const oldest = this.overlays.shift()
        oldest?.handle.abort('fast')
      }
      this.start(spec)
      return
    }
    const running = this.major
    if (running === null) {
      this.start(spec)
      return
    }
    if (spec.priority <= running.spec.priority) {
      // same or higher priority: the running major ends fast, then this one starts
      running.handle.abort('fast')
      this.major = null
      this.start(spec)
      return
    }
    this.queue.push({ spec, at: performance.now() })
    if (this.queue.length > 8) {
      let worst = 0
      this.queue.forEach((q, i) => {
        const w = this.queue[worst]
        if (
          w !== undefined &&
          (q.spec.priority > w.spec.priority || (q.spec.priority === w.spec.priority && q.at < w.at))
        )
          worst = i
      })
      this.queue.splice(worst, 1)
    }
  }

  /** Any human input ends ambient sequences at once (09 §8.2). */
  input(): void {
    if (this.major !== null && this.major.spec.priority >= 3) {
      this.major.handle.abort(this.major.spec.priority === 4 ? 'snap' : 'fast')
      this.major = null
      this.next()
    }
  }

  private start(spec: SequenceSpec): void {
    mark(spec.id, 'start')
    const handle = spec.run()
    if (spec.channel === 'major') this.major = { spec, handle }
    if (spec.channel === 'overlay') this.overlays.push({ spec, handle })
    void handle.done.then((r) => {
      mark(spec.id, r === 'completed' ? 'done' : 'aborted')
      if (spec.channel === 'major' && this.major?.handle === handle) {
        this.major = null
        this.next()
      }
      if (spec.channel === 'overlay') this.overlays = this.overlays.filter((o) => o.handle !== handle)
    })
  }

  private next(): void {
    const now = performance.now()
    this.queue = this.queue.filter((q) => q.spec.ttlMs === undefined || now - q.at <= q.spec.ttlMs)
    if (this.queue.length === 0) return
    let best = 0
    this.queue.forEach((q, i) => {
      const b = this.queue[best]
      if (b !== undefined && q.spec.priority < b.spec.priority) best = i
    })
    const [t] = this.queue.splice(best, 1)
    if (t !== undefined) this.start(t.spec)
  }
}

export const director = new Director()
