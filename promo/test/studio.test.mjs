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
import { bandBox, continuousPointer, expandPointer, MEASURED, quotePx, wqNeeded, wqTimeline } from '../lib/windowquote.mjs'
import { Cursor, targetJs } from '../lib/cursor.mjs'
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
    // the creep scales the camera's goal (the view keeps its own framing), for a limited time
    const c = commandJs({ cmd: 'creep 1.7 0.92 0.4' })
    expect(c).toContain('camera.goal.frame *= Math.pow(0.92, dt)')
    expect(c).toContain('camera.goal.yaw += 0.4 * dt')
    expect(c).toContain('frameListeners.delete(f)')
    expect(() => commandJs({ cmd: 'creep fast' })).toThrow()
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

// the window + quote template, against the numbers measured on the owner's references (ref8, ref9)
describe('window + quote template', () => {
  const s = loadScript(scriptPath('ref-forgets'))
  const tl = wqTimeline(s)
  it('cuts every 0.6–1.0 s on the eighth-note grid, back to back, a whole number of bars (a loop)', () => {
    tl.shots.forEach((sh, i) => {
      const len = (sh.to - sh.from) / 60
      expect(len).toBeGreaterThanOrEqual(0.6 - 1e-9)
      expect(len).toBeLessThanOrEqual(1.0 + 1e-9)
      if (i > 0) expect(sh.from).toBe(tl.shots[i - 1].to)
      expect(tl.beatFrames).toContain(sh.from)
    })
    expect(tl.shots.at(-1).to).toBe(tl.total)
    expect(tl.total).toBe(Math.round(tl.grid.bars * 4 * tl.spb * 60))
    expect(tl.total / 60).toBeGreaterThanOrEqual(12)
    expect(tl.total / 60).toBeLessThanOrEqual(15)
  })
  it('shows at least twelve different views and the wordmark once, in the middle', () => {
    expect(new Set(tl.shots.map((x) => x.view.match(/(form|page) \S+/g)?.join() ?? x.view)).size).toBeGreaterThanOrEqual(12)
    const marks = tl.cards.filter((c) => c.style === 'mark')
    expect(marks.length).toBe(1)
    const mid = (marks[0].from + marks[0].to) / 2 / tl.total
    expect(mid).toBeGreaterThan(0.4)
    expect(mid).toBeLessThan(0.65)
    expect(tl.cards.filter((c) => c.style === 'quote').every((c) => c.text === s.quote)).toBe(true)
  })
  it('every shot is taken after its view switched (the morph is over), and the take holds every frame', () => {
    const need = wqNeeded(tl)
    expect(Math.max(...need)).toBeLessThan(tl.seconds * 60)
    tl.shots.forEach((sh, i) => {
      expect(sh.src - sh.switchAt).toBeGreaterThanOrEqual(60)
      if (i > 0) expect(sh.switchAt).toBeGreaterThanOrEqual(tl.shots[i - 1].src + (tl.shots[i - 1].to - tl.shots[i - 1].from))
    })
  })
  it('puts the whole window in a band like ref9 and the app over the whole frame like ref8', () => {
    const p = bandBox('9x16', [1440, 900])
    expect(p.x).toBe(14)
    expect(p.w).toBe(1052)
    expect(Math.abs(p.h / 1920 - MEASURED.bandHeightShare.ref9)).toBeLessThan(0.01)
    expect(Math.abs(p.y + p.h / 2 - 960)).toBeLessThanOrEqual(2)
    const w = bandBox('wide', [1440, 900])
    expect(w.w).toBe(1664)
    expect(w.h).toBeGreaterThanOrEqual(1040)
  })
  it('sets the quote at 4.7 % of the app picture: ~31 px in 9:16 (ref9: 30), ~49 px landscape (ref8: 51)', () => {
    expect(Math.abs(quotePx('9x16', [1440, 900]) - 30)).toBeLessThanOrEqual(2)
    expect(Math.abs(quotePx('wide', [1440, 900]) - 51)).toBeLessThanOrEqual(3)
  })
  it('the track loops: exactly its bars long, no tail', () => {
    const t = renderTrack({ ...s.music, arrangement: 'drop:1' })
    expect(t.left.length).toBe(Math.round(4 * (60 / s.music.bpm) * 48000))
  })
})

// the live cut of the template (the owner's second correction: "it looks like screenshots"): a visible
// pointer clicks the lens, every shot is cut while the points still fly, the app runs sped up
describe('window + quote, live', () => {
  const s = loadScript(scriptPath('ref-correct'))
  const tl = wqTimeline(s)
  const MORPH = 1.6 // the engine's morph in seconds (Engine.ts, motion full)
  it('expands the pointer words into glides, clicks and a menu choice around the switch', () => {
    expect(expandPointer(['tap Wheel'])).toEqual(['-0.32 move Wheel 0.3', 'click'])
    expect(expandPointer(['+0.5 tap Ranks'])).toEqual(['+0.18 move Ranks 0.3', '+0.5 click'])
    expect(expandPointer(['pick Clusters by > Source'])).toEqual(['-0.32 move sel:Clusters by 0.3', 'menu Clusters by', '+0.1 move opt:Source 0.32', '+0.5 choose Source'])
    expect(expandPointer(['form clock', '+1.0 creep 1.7 0.94'])).toEqual(['form clock', '+1.0 creep 1.7 0.94'])
  })
  it('runs the app sped up and cuts every shot in the middle of its change, never on a settled view', () => {
    expect(tl.speed).toBeGreaterThanOrEqual(1.5)
    expect(tl.speed).toBeLessThanOrEqual(2)
    tl.shots.forEach((sh) => {
      const len = sh.to - sh.from
      const startApp = ((sh.src - sh.switchAt) * tl.speed) / 60
      const endApp = ((sh.src + len - sh.switchAt) * tl.speed) / 60
      // the shot starts at most 0.3 s (app time) around its click and ends before the morph has landed
      expect(Math.abs(startApp)).toBeLessThanOrEqual(0.3)
      expect(endApp).toBeLessThan(MORPH + 0.5)
    })
    // a pointer word in (almost) every shot, and every click happens inside the picture
    const clicks = tl.events.filter((e) => e.cmd === 'click' || e.cmd.startsWith('menu ')).map((e) => Math.round((e.at * 60) / tl.speed))
    expect(clicks.length).toBeGreaterThanOrEqual(15)
    for (const f of clicks) expect(tl.shots.some((sh) => f >= sh.src && f < sh.src + (sh.to - sh.from))).toBe(true)
    expect(Math.max(...wqNeeded(tl))).toBeLessThan(tl.takeFrames)
  })
  it('keeps what the owner accepted: 12–15 s, a loop of whole bars, one quote, the wordmark once, one palette', () => {
    expect(tl.total / 60).toBeGreaterThanOrEqual(12)
    expect(tl.total / 60).toBeLessThanOrEqual(15)
    expect(tl.shots.at(-1).to).toBe(tl.total)
    expect(tl.cards.filter((c) => c.style === 'mark').length).toBe(1)
    expect(new Set(tl.cards.filter((c) => c.style === 'quote').map((c) => c.text))).toEqual(new Set([s.quote]))
    expect(new Set(tl.shots.map((x) => x.view.match(/(tap|pick) [^·]+/g)?.join() ?? x.view)).size).toBeGreaterThanOrEqual(12)
    const palettes = (s.take.before ?? []).map((b) => b.cmd.match(/"palette":"([^"]+)"/)?.[1]).filter(Boolean)
    expect(palettes).toEqual(['lava'])
  })
  it('the pointer finds buttons, dropdowns, menu rows and canvas points, and knows its words', () => {
    for (const t of ['Wheel', 'sel:Clusters by', 'opt:Source', 'at:0.5,0.4']) expect(typeof targetJs(t)).toBe('string')
    expect(targetJs('at:0.5,0.4')).toContain('0.5')
    for (const w of ['move', 'click', 'menu', 'choose', 'sweep', 'hide', 'show']) expect(Cursor.WORDS.has(w)).toBe(true)
    expect(Cursor.WORDS.has('form')).toBe(false)
    const c = new Cursor(null, { fps: 60, speed: 1.6 })
    expect(c.frames(1.6)).toBe(60)
  })
})

// test 3 (the owner's third correction): the camera stands still, the particles flow, the pointer
// never jumps — it travels to its button inside the shot before the click, on the film's clock
describe('window + quote, flow (fixed camera, continuous pointer)', () => {
  const s = loadScript(scriptPath('ref-every'))
  const tl = wqTimeline(s)
  const frameOf = (e) => Math.round((e.at * 60) / tl.speed)
  const inShot = (f) => tl.shots.find((sh) => f >= sh.src && f < sh.src + (sh.to - sh.from))
  it('keeps the camera fixed and turns the Flow on (Strong), with no camera words in any shot', () => {
    expect(s.take.camera).toBe('fixed')
    expect(s.take.each).toBeUndefined()
    expect(s.take.before.some((b) => /"flow":"strong"/.test(b.cmd) && /"turning":false/.test(b.cmd))).toBe(true)
    for (const e of tl.events) expect(/^(creep|fly|camera|turning|home|fixed)\b/.test(e.cmd)).toBe(false)
  })
  it('makes every glide inside a shown shot and lets it end before that shot ends; clicks land in shots', () => {
    const moves = tl.events.filter((e) => e.cmd.startsWith('move ') && !e.cmd.endsWith(' 0.01'))
    expect(moves.length).toBeGreaterThanOrEqual(15)
    for (const m of moves) {
      const sh = inShot(frameOf(m))
      expect(sh, m.cmd).toBeTruthy()
      const secs = Number(m.cmd.split(' ').at(-1))
      // the glide runs on the film clock from its start: it must end inside the same shot
      expect(frameOf(m) - sh.src + Math.round(secs * 60)).toBeLessThanOrEqual(sh.to - sh.from)
    }
    for (const e of tl.events.filter((x) => x.cmd === 'click' || x.cmd.startsWith('menu '))) expect(inShot(frameOf(e)), e.cmd).toBeTruthy()
  })
  it('turns "tap X" into a glide in the shot before and a click here', () => {
    const out = continuousPointer([{ cmd: ['fire a'] }, { cmd: ['tap Wheel'] }, { cmd: ['pick Clusters by > Source'] }, { cmd: ['tap Stream'] }])
    expect(out[0].cmd).toContain('+0.25 move Wheel 0.42')
    expect(out[1].cmd).toEqual(['click', '+0.25 move sel:Clusters by 0.42'])
    expect(out[2].cmd.slice(0, 3)).toEqual(['menu Clusters by', '+0.1 move opt:Source 0.2', '+0.55 choose Source'])
    expect(out[2].cmd).toContain('+0.62 move Stream 0.26')
  })
})

// spec 18 tests 10 and 11 for the words we add: no numbers and no product names in any text card
describe('honest words', () => {
  const BRANDS = /claude|chatgpt|openai|gpt|gemini|cursor|codex|copilot|windsurf|anthropic|google|apple|tiktok|instagram|youtube/i
  const all = readdirSync(join(import.meta.dirname, '..', 'scripts')).filter((f) => f.endsWith('.yaml'))
  it('every script loads and has an end card without a waitlist line (the window + quote loops: none)', () => {
    expect(all.length).toBeGreaterThanOrEqual(9)
    for (const f of all) {
      const s = loadScript(join(import.meta.dirname, '..', 'scripts', f))
      if (s.template === 'window-quote') {
        expect(s.end, f).toBeUndefined()
        continue
      }
      expect(s.end?.line, f).toBeTruthy()
      expect(/waitlist|wait list/i.test(s.end.line), f).toBe(false)
    }
  })
  it('no text card carries a number or a product name', () => {
    for (const f of all) {
      const s = loadScript(join(import.meta.dirname, '..', 'scripts', f))
      for (const t of [...(s.cards ?? []).map((c) => c.text), s.end?.line, s.quote].filter((x) => x !== undefined)) {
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

// series 1 (phase 12 trails): six films in the window + quote frame, each 12–15 s, cut every 0.6–1.0 s,
// one with the comment cards of format B (invented comments, initials only)
describe('series 1', () => {
  const names = ['s1-forgets', 's2-idea', 's3-searchable', 's4-remembers', 's5-once', 's6-haters']
  it('every film is 12–15 s, cuts on the grid every 0.6–1.0 s, and shows the wordmark once', () => {
    for (const n of names) {
      const tl = wqTimeline(loadScript(scriptPath(n)))
      expect(tl.total / 60).toBeGreaterThanOrEqual(12)
      expect(tl.total / 60).toBeLessThanOrEqual(15)
      for (const sh of tl.shots) {
        expect((sh.to - sh.from) / 60).toBeGreaterThanOrEqual(0.6 - 1e-9)
        expect((sh.to - sh.from) / 60).toBeLessThanOrEqual(1.0 + 1e-9)
      }
      expect(tl.cards.filter((c) => c.style === 'mark').length).toBe(1)
    }
  })
  it('the reply film opens with two or three comment cards, initials only, then the quote', () => {
    const s = loadScript(scriptPath('s6-haters'))
    const tl = wqTimeline(s)
    const cards = tl.cards.filter((c) => c.style === 'comments')
    expect(cards[0].from).toBe(0)
    expect(cards.at(-1).items.length).toBeGreaterThanOrEqual(2)
    expect(cards.at(-1).items.length).toBeLessThanOrEqual(3)
    for (const c of cards.at(-1).items) expect(c.name).toMatch(/^[A-Z]\.$/)
    const q = tl.cards.find((c) => c.style === 'quote')
    expect(q.from).toBe(cards.at(-1).to)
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
      res.end('<!doctype html><script>window.__cortexStep=async()=>{};window.__cortexEngine={simTime:0,step(){},layout:{dataCount:1}};window.__cortexReady=true</script><body>stand-in</body>')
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
