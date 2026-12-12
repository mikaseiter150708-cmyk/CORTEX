// Boot text scramble and counter roll (09 §9.1, rows 300–1500 and 800–1500): every visible UI text in
// the regions marked `data-boot-scramble="<start ms>"` starts blank, scrambles left to right from the
// region's start (sidebar 300, lens 420, canvas head 520, SPACES 600) and settles character by character
// (i · 18 ms + rand 0–60 ms, flicker every 30 ms, as §9.15). Texts that are only a number roll up from
// 0 between 800 and 1500 ms. Runs on the UI clock, so it is frame-exact in film mode. Full motion only:
// Calm fades the texts in 200 ms (CSS), Off shows them at once.
//
// The text nodes belong to React. A job stops as soon as React writes the node itself (its text is no
// longer what we wrote), so a live value is never overwritten by a stale one.
//
// Two runs can overlap (the start film and the canvas both start one). A second run must read each
// node's true text, never the noise on screen: it once took "This list comes lX+L2=" for the final
// text and kept it for good (critic 8A X1). So every run first puts the open texts of the run before it
// back to their words, and every text stands as written once its last character's time has passed.
import { markBootStart, uiClock } from './uiClock'

const CHARS = 'ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789#%&*+-/<>='

interface Job {
  node: Text
  final: string
  written: string
  start: number
  settle: number[]
  counter: number | null
}

const NUMBER = /^\s*\d[\d,]*\s*$/

/** Jobs that have not settled yet, across every run. */
const open = new Set<Job>()

function write(j: Job, text: string): void {
  if (text === j.written) return
  j.node.data = text
  j.written = text
}

/** Put every text that is still scrambling back to its true words (React's own writes stay). */
function finishAll(): void {
  for (const j of open) {
    if (j.node.data === j.written) write(j, j.final)
  }
  open.clear()
}

/** How many texts are still scrambling; the shot tooling's `settle()` waits for 0. */
export function scramblesRunning(): number {
  return open.size
}

export function bootScramble(motion: 'full' | 'calm' | 'off'): void {
  markBootStart() // the split-flap counters time their roll from here
  finishAll()
  if (motion !== 'full') return
  const t0 = uiClock.now()
  const jobs: Job[] = []
  for (const region of document.querySelectorAll<HTMLElement>('[data-boot-scramble]')) {
    const start = Number(region.dataset['bootScramble'] ?? '0')
    const left = region.getBoundingClientRect().left
    const walker = document.createTreeWalker(region, NodeFilter.SHOW_TEXT)
    for (let n = walker.nextNode(); n !== null; n = walker.nextNode()) {
      const node = n as Text
      const parent = node.parentElement
      if (parent === null || node.data.trim() === '') continue
      if (parent.closest('[data-boot-scramble]') !== region) continue // nested region: its own start
      if (parent.closest('svg, input, textarea, canvas, [aria-hidden="true"]') !== null) continue
      const r = parent.getBoundingClientRect()
      if (r.width === 0 && r.height === 0) continue // not visible
      // left to right: about 0.6 ms per pixel across the region
      const at = start + Math.max(0, r.left - left) * 0.6
      const final = node.data
      const counter = NUMBER.test(final) ? Number(final.replace(/[^\d]/g, '')) : null
      const settle = Array.from(final).map((_, i) => at + i * 18 + Math.random() * 60)
      const job: Job = { node, final, written: node.data, start: at, settle, counter }
      write(job, counter !== null ? final.replace(/\d/g, '0') : final.replace(/\S/g, ' '))
      jobs.push(job)
      open.add(job)
    }
  }
  if (jobs.length === 0) return
  // by this time every character has settled and every counter has rolled; after it each text
  // stands as written, whatever the frames did in between
  const end = Math.max(1500, ...jobs.map((j) => Math.max(j.start, ...j.settle))) + 60
  const tick = (): void => {
    const now = uiClock.now() - t0
    let busy = 0
    for (const j of jobs) {
      if (!open.has(j)) continue // settled, or put back by a later run
      if (j.node.data !== j.written) {
        open.delete(j) // React has written it: leave it alone
        continue
      }
      if (now >= end) {
        write(j, j.final)
        open.delete(j)
        continue
      }
      if (j.counter !== null) {
        // the counter rolls from 0 to its value, 800–1500 ms, easing out
        const u = Math.min(1, Math.max(0, (now - 800) / 700))
        const v = Math.round(j.counter * (1 - Math.pow(1 - u, 3)))
        const s = j.final.includes(',') ? v.toLocaleString('en-US') : String(v)
        write(j, u >= 1 ? j.final : j.final.replace(/\d[\d,]*/, s))
        if (u < 1) busy++
        else open.delete(j)
        continue
      }
      const flip = Math.floor(now / 30)
      let out = ''
      let settled = true
      const chars = Array.from(j.final)
      for (let i = 0; i < chars.length; i++) {
        const ch = chars[i] ?? ''
        if (ch.trim() === '' || now >= (j.settle[i] ?? 0)) {
          out += ch
          continue
        }
        settled = false
        out += now < j.start ? ' ' : (CHARS[(flip * 31 + i * 17 + j.final.length) % CHARS.length] ?? '#')
      }
      write(j, out)
      if (settled) open.delete(j)
      else busy++
    }
    if (busy > 0) window.requestAnimationFrame(tick)
  }
  window.requestAnimationFrame(tick)
}
