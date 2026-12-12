// Promo Studio: the music engine, the timeline, the type punch, the framing, the app commands and
// `promo check` on small synthetic videos (spec 18 tests 4–9, 14).
import { execFileSync } from 'node:child_process'
import { existsSync, mkdtempSync, readdirSync, rmSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { afterAll, describe, expect, it } from 'vitest'
import { beatsOf, master, parseArrangement, renderTrack, rng, wav } from '../lib/music.mjs'
import { punch, SIZES, TYPE, PROFILES } from '../lib/overlay.mjs'
import { punchCrop, windowBox } from '../lib/compose.mjs'
import { commandJs } from '../lib/record.mjs'
import { loadScript, neededFrames, timeline } from '../lib/script.mjs'
import { check } from '../lib/check.mjs'
import { frameHashesOf } from '../lib/hash.mjs'
import { loudness } from '../lib/ff.mjs'

const SCRIPTS = ['brain-edit', 'nervous-system', 'never-again']
const scriptPath = (n) => join(import.meta.dirname, '..', 'scripts', `${n}.yaml`)
const tmp = mkdtempSync(join(tmpdir(), 'cxpromo-test-'))
afterAll(() => rmSync(tmp, { recursive: true, force: true }))

describe('music engine', () => {
  const opts = { seed: 7, bpm: 144, arrangement: 'build:1 drop:2 outro:1', tail: 0.5 }
  it('is deterministic: the same seed gives the same samples, another seed others', () => {
    const a = renderTrack(opts)
    const b = renderTrack(opts)
    const c = renderTrack({ ...opts, seed: 8 })
    expect(Buffer.from(a.left.buffer).equals(Buffer.from(b.left.buffer))).toBe(true)
    expect(Buffer.from(a.right.buffer).equals(Buffer.from(b.right.buffer))).toBe(true)
    expect(Buffer.from(a.left.buffer).equals(Buffer.from(c.left.buffer))).toBe(false)
    const wa = wav(...Object.values(master(a.left, a.right, 1)).slice(0, 2), 7)
    const wb = wav(...Object.values(master(b.left, b.right, 1)).slice(0, 2), 7)
    expect(wa.equals(wb)).toBe(true)
  })
  it('puts every beat on the tempo grid and knows its sections', () => {
    const g = beatsOf(opts)
    expect(g.bars).toBe(4)
    expect(g.beats).toHaveLength(17)
    g.beats.forEach((t, i) => expect(t).toBeCloseTo((i * 60) / 144, 5))
    expect(g.sections.map((s) => [s.kind, s.beat])).toEqual([['build', 0], ['drop', 4], ['outro', 12]])
  })
  it('refuses a bad arrangement', () => {
    expect(() => parseArrangement('drop:2 chorus:1')).toThrow()
    expect(() => parseArrangement('drop:0')).toThrow()
  })
  it('the scripts use 120–150 BPM', () => {
    for (const n of SCRIPTS) {
      const s = loadScript(scriptPath(n))
      expect(s.music.bpm).toBeGreaterThanOrEqual(120)
      expect(s.music.bpm).toBeLessThanOrEqual(150)
    }
  })
  it('the limiter keeps every sample under the ceiling', () => {
    const r = rng(3)
    const l = Float32Array.from({ length: 48000 }, () => (r() * 2 - 1) * 4)
    const m = master(l, l, 2, 0.85)
    expect(Math.max(...m.left.map(Math.abs))).toBeLessThanOrEqual(Math.fround(0.85))
  })
})

describe('kinetic type', () => {
  it('punches 103 % → 100 % in 120 ms without overshoot', () => {
    expect(punch(0)).toBeCloseTo(1.03, 5)
    const s = Array.from({ length: 12 }, (_, k) => punch(k))
    for (let k = 1; k < s.length; k++) expect(s[k]).toBeLessThanOrEqual(s[k - 1])
    expect(s.every((v) => v >= 1)).toBe(true)
    expect(punch(Math.ceil(0.12 * 60))).toBe(1)
  })
  it('sets the type at 7–11 % of the frame height', () => {
    for (const f of Object.keys(TYPE)) {
      expect(TYPE[f]).toBeGreaterThanOrEqual(0.07)
      expect(TYPE[f]).toBeLessThanOrEqual(0.11)
    }
  })
  it('keeps the platform profiles of spec 18 (top ~14 %, bottom ~20 % in 9:16)', () => {
    expect(PROFILES['9x16'].tiktok).toMatchObject({ top: 0.14, bottom: 0.2 })
  })
})

describe('framing', () => {
  it('a 9:16 punch-in scales the 2x source by at most 1.07× at zoom 1', () => {
    const c = punchCrop('9x16', [0.5, 0.5], 1)
    expect(c.w / c.h).toBeCloseTo(9 / 16, 2)
    expect(1920 / c.h).toBeLessThanOrEqual(1.07)
  })
  it('crops stay inside the source', () => {
    for (const f of ['9x16', '16x9', '1x1'])
      for (const focus of [[0, 0], [1, 1], [0.5, 0.5]]) {
        const c = punchCrop(f, focus, 1.3)
        expect(c.x).toBeGreaterThanOrEqual(0)
        expect(c.y).toBeGreaterThanOrEqual(0)
        expect(c.x + c.w).toBeLessThanOrEqual(2880)
        expect(c.y + c.h).toBeLessThanOrEqual(1800)
      }
  })
  it('the window frame matches spec 09 §11.2 (9:16: 1000 px wide, 16:9: 1600 × 1000)', () => {
    expect(windowBox('9x16').w).toBe(1000)
    expect(windowBox('16x9')).toMatchObject({ w: 1600, h: 1000 })
  })
})

describe('timeline', () => {
  for (const n of SCRIPTS)
    for (const f of ['9x16', '16x9'])
      it(`${n} ${f}: every cut and card on a beat, shots back to back, length in range`, () => {
        const s = loadScript(scriptPath(n))
        const tl = timeline(s, f)
        const onBeat = (fr) => tl.beatFrames.some((b) => Math.abs(b - fr) <= 1)
        expect(tl.cuts.every(onBeat)).toBe(true)
        expect(tl.cards.every((c) => onBeat(c.from) && (c.to === tl.total || onBeat(c.to)))).toBe(true)
        tl.shots.forEach((sh, i) => {
          if (i > 0) expect(sh.from).toBe(tl.shots[i - 1].to)
        })
        expect(tl.shots.at(-1).to).toBe(tl.total)
        expect(tl.glitches.every((g) => g.frames <= 4 && onBeat(g.from))).toBe(true)
        const [lo, hi] = s.lengthRange
        expect(tl.total / 60).toBeGreaterThanOrEqual(lo)
        expect(tl.total / 60).toBeLessThanOrEqual(hi)
        const need = neededFrames(s, [f])
        expect(Math.max(...need)).toBeLessThan(s.take.seconds * 60)
      })
  it('refuses shots whose beats do not reach the next one', () => {
    const s = loadScript(scriptPath('brain-edit'))
    s.shots[0] = { ...s.shots[0], beats: 3 }
    expect(() => timeline(s, '9x16')).toThrow()
  })
})

describe('app commands', () => {
  it('maps the script words to the app’s own actions, and refuses unknown words', () => {
    expect(commandJs({ cmd: 'form clusters' })).toContain('setForm("clusters")')
    expect(commandJs({ cmd: 'turning 0.4' })).toContain('camera.turning = 0.4')
    expect(commandJs({ cmd: 'demo seal' })).toContain('runDemo("seal"')
    expect(() => commandJs({ cmd: 'upload tiktok' })).toThrow()
  })
})

// spec 18 test 14 (and 5–8 on the plain video): a clean synthetic clip passes, a black frame, a
// quiet track and a stalled frame are each caught
describe('promo check', () => {
  const make = (name, vf, af = 'volume=1') => {
    const out = join(tmp, `${name}.mp4`)
    execFileSync('ffmpeg', [
      '-hide_banner', '-loglevel', 'error', '-y',
      '-f', 'lavfi', '-i', 'testsrc2=s=270x480:r=60:d=6',
      '-f', 'lavfi', '-i', 'sine=frequency=220:sample_rate=48000:duration=6',
      '-vf', vf, '-af', af, '-c:v', 'libx264', '-pix_fmt', 'yuv420p', '-c:a', 'aac', '-shortest', out,
    ])
    return out
  }
  // the sine at the right level: measure once, then set the gain so the clean clip is at −14 LUFS
  let gain = 0
  const clean = () => {
    const probeFile = make('probe', 'null')
    gain = -14 - loudness(probeFile).integrated
    return make('clean', 'null', `volume=${gain}dB`)
  }
  it('passes a clean clip', async () => {
    const r = await check(clean())
    const bad = r.checks.filter((c) => !c.ok)
    expect(bad).toEqual([])
  })
  it('catches one black frame', async () => {
    const v = make('black', "drawbox=x=0:y=0:w=iw:h=ih:color=black:t=fill:enable='eq(n,90)'", `volume=${gain}dB`)
    const r = await check(v)
    expect(r.checks.find((c) => c.name === 'no black frames').ok).toBe(false)
  })
  it('catches a track that is too quiet', async () => {
    const v = make('quiet', 'null', `volume=${gain - 10}dB`)
    const r = await check(v)
    expect(r.checks.find((c) => c.name.startsWith('loudness')).ok).toBe(false)
  })
  it('catches a stalled frame (one frame shown twice at 60 fps)', async () => {
    const v = make('stall', 'loop=loop=1:size=1:start=120,setpts=N/60/TB', `volume=${gain}dB`)
    const r = await check(v)
    expect(r.checks.find((c) => c.name === 'no duplicate frames').ok).toBe(false)
  })
  it('frame hashes are stable: the same file gives the same list twice', () => {
    const v = join(tmp, 'clean.mp4')
    expect(frameHashesOf(v)).toEqual(frameHashesOf(v))
  })
})

// spec 18 tests 10 and 11 for the words we add: no numbers and no product names in any text card
describe('honest words', () => {
  const BRANDS = /claude|chatgpt|openai|gpt|gemini|cursor|codex|copilot|windsurf|anthropic|google|apple|tiktok|instagram|youtube/i
  const all = readdirSync(join(import.meta.dirname, '..', 'scripts')).filter((f) => f.endsWith('.yaml'))
  it('every script loads and has an end card without a waitlist line', () => {
    expect(all.length).toBeGreaterThanOrEqual(9)
    for (const f of all) {
      const s = loadScript(join(import.meta.dirname, '..', 'scripts', f))
      expect(s.end?.line, f).toBeTruthy()
      expect(/waitlist|wait list/i.test(s.end.line), f).toBe(false)
    }
  })
  it('no text card carries a number or a product name', () => {
    for (const f of all) {
      const s = loadScript(join(import.meta.dirname, '..', 'scripts', f))
      for (const t of [...(s.cards ?? []).map((c) => c.text), s.end.line]) {
        expect(/\d/.test(t), `${f}: "${t}"`).toBe(false)
        expect(BRANDS.test(t), `${f}: "${t}"`).toBe(false)
      }
    }
  })
  it('every take hides the canvas labels (the demo corpus names its sources after products)', () => {
    for (const f of all) {
      const s = loadScript(join(import.meta.dirname, '..', 'scripts', f))
      expect((s.take.before ?? []).some((b) => /"labels":\s*"none"/.test(b.cmd)), f).toBe(true)
    }
  })
})

// spec 18 test 3: the recorder refuses a service that is not on the demo record (a stand-in page and
// status, never the real record)
describe('demo record only', () => {
  it('refuses to record when the service does not say demo: true', async () => {
    const { createServer } = await import('node:http')
    const srv = createServer((req, res) => {
      if (req.url.startsWith('/api/status')) {
        res.setHeader('content-type', 'application/json')
        res.end(JSON.stringify({ service: 'ready', demo: false }))
        return
      }
      res.setHeader('content-type', 'text/html')
      res.end('<!doctype html><script>window.__cortexStep=async()=>{};window.__cortexEngine={simTime:0,layout:{dataCount:1}};window.__cortexReady=true</script><body>stand-in</body>')
    })
    await new Promise((r) => srv.listen(0, '127.0.0.1', r))
    const port = srv.address().port
    try {
      const { recordTake } = await import('../lib/record.mjs')
      await expect(
        recordTake({ take: { seconds: 0.1, settle: 0 }, need: new Set([0]), dir: join(tmp, 'refuse'), base: `http://127.0.0.1:${port}/` }),
      ).rejects.toThrow(/not on the demo record/)
      expect(existsSync(join(tmp, 'refuse', 't-00000.jpg'))).toBe(false)
    } finally {
      srv.close()
    }
  })
})
