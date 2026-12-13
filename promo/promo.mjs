#!/usr/bin/env node
// Promo Studio (spec 18): `cortex promo list | render <script.yaml> [--format 9x16|16x9|1x1] |
// check <video.mp4>`. Records the REAL app on the invented demo record in film mode, cuts it on the
// beats of its own procedural music, puts kinetic type on top and writes promo/out/<name>_<format>.mp4
// with a poster frame and a caption suggestion. Nothing is uploaded anywhere.
//
// The app must be served by the dev server against a service on the demo record (promo/studio.sh):
//   CORTEX_UI_URL (default http://localhost:5285/).  --keep keeps the take frames in promo/work/.
import { existsSync, mkdirSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { join, resolve, basename } from 'node:path'
import { loadavg } from 'node:os'
import { check } from './lib/check.mjs'
import { compose, poster } from './lib/compose.mjs'
import { buildTrack } from './lib/ff.mjs'
import { renderOverlay, SIZES } from './lib/overlay.mjs'
import { recordTake } from './lib/record.mjs'
import { loadScript, neededFrames, timeline } from './lib/script.mjs'
import { bandBox, MEASURED, quotePx, WQ_SIZES, wqCompose, wqNeeded, wqOverlay, wqTimeline } from './lib/windowquote.mjs'

const ROOT = resolve(import.meta.dirname)
const args = process.argv.slice(2)
const action = args[0]
const opt = (k, d) => {
  const i = args.indexOf(`--${k}`)
  return i >= 0 ? args[i + 1] : d
}
const flag = (k) => args.includes(`--${k}`)
const say = (...m) => console.error('[promo]', ...m)

async function list() {
  const dir = join(ROOT, 'scripts')
  for (const f of readdirSync(dir).filter((x) => x.endsWith('.yaml')).sort()) {
    const s = loadScript(join(dir, f))
    console.log(`${s.style}  ${s.name.padEnd(16)} ${s.title ?? ''}  (${(s.formats ?? ['9x16', '16x9']).join(', ')})  promo/scripts/${f}`)
  }
}

function printCheck(video, r) {
  console.log(`check ${basename(video)}: ${r.ok ? 'PASS' : 'FAIL'}`)
  for (const c of r.checks) console.log(`  ${c.ok ? 'ok  ' : 'FAIL'} ${c.name}: ${c.detail}`)
}

async function render(file) {
  const s = loadScript(file)
  if (s.template === 'window-quote') return renderWindowQuote(file, s)
  const formats = opt('format', null) ? [opt('format')] : (s.formats ?? ['9x16', '16x9'])
  for (const f of formats) if (!SIZES[f]) throw new Error(`unknown format ${f}`)
  const out = resolve(opt('out', join(ROOT, 'out')))
  const work = resolve(opt('work', join(ROOT, 'work', s.name)))
  const base = process.env.CORTEX_UI_URL ?? 'http://localhost:5285/'
  mkdirSync(out, { recursive: true })
  // --reuse-take: compose again from the take frames a --keep render left (no new recording)
  const reuse = flag('reuse-take') && existsSync(join(work, 'take')) && existsSync(join(out, `${s.name}_take.json`))
  if (!reuse) rmSync(work, { recursive: true, force: true })
  mkdirSync(work, { recursive: true })
  const t0 = Date.now()
  // 1. the music: own procedural track, mastered to −14 LUFS; its beat grid is beats.json
  const wav = join(work, `${s.name}.wav`)
  const track = buildTrack(s.music, wav)
  writeFileSync(join(out, `${s.name}_beats.json`), JSON.stringify({ source: 'procedural (promo/lib/music.mjs)', ...s.music, ...track.beats, loudness: track.loudness }, null, 1))
  say(`music: ${s.music.bpm} BPM, ${track.beats.bars} bars, ${track.loudness.integrated} LUFS, true peak ${track.loudness.truePeak} dBTP`)
  // 2. the take: the real app, frame by frame, only the frames the edit uses are written
  const need = neededFrames(s, formats)
  const takeDir = join(work, 'take')
  say(`recording the app: ${s.take.seconds} s take, ${need.size} frames to write`)
  const rec = reuse ? JSON.parse(readFileSync(join(out, `${s.name}_take.json`), 'utf8')) : await recordTake({
    take: s.take,
    need,
    dir: takeDir,
    base,
    seed: s.seed ?? 0xc0c7e,
    onProgress: (f, n, w) => say(`  take frame ${f}/${n}, ${w} written, load ${loadavg()[0].toFixed(1)}`),
  })
  if (!reuse) {
    const takeLog = { script: `promo/scripts/${basename(file)}`, seed: s.seed, ...rec }
    writeFileSync(join(out, `${s.name}_take.json`), JSON.stringify(takeLog, null, 1))
  }
  say(`take done: ${rec.written} frames, step median ${rec.stepMs.median} ms p95 ${rec.stepMs.p95} ms, load ${rec.load1}`)
  // 3. per format: type layer, composition, poster, caption, sidecar, check
  const results = []
  for (const format of formats) {
    const tl = timeline(s, format)
    const odir = join(work, `overlay-${format}`)
    const ov = await renderOverlay({ format, frames: tl.total, cards: tl.cards, glitches: tl.glitches, dir: odir })
    const video = join(out, `${s.name}_${format}.mp4`)
    await compose({ format, shots: tl.shots, frames: tl.total, takeDir, overlayDir: odir, glitches: tl.glitches, audio: wav, out: video, work })
    const posterFrame = Math.round((s.poster ?? 0) * tl.grid.spb * 60)
    poster(video, posterFrame, join(out, `${s.name}_${format}.png`))
    const [W, H] = SIZES[format]
    writeFileSync(
      join(out, `${s.name}_${format}.json`),
      JSON.stringify(
        {
          name: s.name,
          style: s.style,
          format,
          size: [W, H],
          fps: tl.fps,
          frames: tl.total,
          lengthRange: s.lengthRange ?? [5, 60],
          bpm: tl.bpm,
          beatFrames: tl.beatFrames,
          cuts: tl.cuts,
          shots: tl.shots.map((x) => ({ from: x.from, to: x.to, src: x.src, frame: x.frame })),
          cards: tl.cards.map((c, i) => ({ text: c.text, style: c.style ?? 'word', from: c.from, to: c.to, px: Math.round(H * (format === '9x16' ? 0.072 : format === '16x9' ? 0.092 : 0.085) * (c.size ?? 1)), box: ov.boxes[i] })),
          glitches: tl.glitches.map((g) => ({ from: g.from, frames: g.frames })),
          music: { ...s.music, loudness: track.loudness },
          take: `promo/out/${s.name}_take.json`,
        },
        null,
        1,
      ),
    )
    writeFileSync(join(out, `${s.name}_${format}.txt`), captionText(s, format))
    const r = await check(video)
    printCheck(video, r)
    results.push({ video, ok: r.ok })
  }
  if (!flag('keep')) rmSync(work, { recursive: true, force: true })
  say(`done in ${((Date.now() - t0) / 1000).toFixed(0)} s`)
  if (results.some((r) => !r.ok)) process.exitCode = 1
}

// The "window + one quote" template (format A of the owner's references): one take of the app, per
// format a video without sound and one with the project's own quiet track, a sidecar for each.
async function renderWindowQuote(file, s) {
  const formats = opt('format', null) ? [opt('format')] : (s.formats ?? ['9x16', 'wide'])
  for (const f of formats) if (!WQ_SIZES[f]) throw new Error(`the window-quote template renders 9x16 or wide, not ${f}`)
  const out = resolve(opt('out', join(ROOT, 'out')))
  const work = resolve(opt('work', join(ROOT, 'work', s.name)))
  const base = process.env.CORTEX_UI_URL ?? 'http://localhost:5285/'
  const win = s.take.window ?? [1440, 900]
  mkdirSync(out, { recursive: true })
  const tl = wqTimeline(s)
  const reuse = flag('reuse-take') && existsSync(join(work, 'take')) && existsSync(join(out, `${s.name}_take.json`))
  if (!reuse) rmSync(work, { recursive: true, force: true })
  mkdirSync(work, { recursive: true })
  const t0 = Date.now()
  const wav = join(work, `${s.name}.wav`)
  const track = buildTrack(s.music, wav, s.music.lufs ?? -14)
  writeFileSync(join(out, `${s.name}_beats.json`), JSON.stringify({ source: 'procedural (promo/lib/music.mjs)', ...s.music, ...track.beats, loudness: track.loudness }, null, 1))
  say(`music: ${s.music.bpm} BPM, ${track.beats.bars} bars (a loop), ${track.loudness.integrated} LUFS`)
  const takeDir = join(work, 'take')
  const need = wqNeeded(tl)
  say(`recording the app: ${tl.seconds} s take, ${tl.shots.length} views, ${need.size} frames to write`)
  const take = { ...s.take, seconds: tl.seconds, frames: tl.takeFrames, events: tl.events }
  const rec = reuse
    ? JSON.parse(readFileSync(join(out, `${s.name}_take.json`), 'utf8'))
    : await recordTake({ take, need, dir: takeDir, base, seed: s.seed ?? 0xc0c7e, onProgress: (f, n, w) => say(`  take frame ${f}/${n}, ${w} written, load ${loadavg()[0].toFixed(1)}`) })
  if (!reuse) writeFileSync(join(out, `${s.name}_take.json`), JSON.stringify({ script: `promo/scripts/${basename(file)}`, seed: s.seed, ...rec }, null, 1))
  say(`take done: ${rec.written} frames, step median ${rec.stepMs.median} ms p95 ${rec.stepMs.p95} ms, load ${rec.load1}`)
  const results = []
  for (const format of formats) {
    const odir = join(work, `overlay-${format}`)
    const ov = await wqOverlay({ format, tl, win, dir: odir })
    const silent = join(out, `${s.name}_${format}.mp4`)
    const music = join(out, `${s.name}_${format}_music.mp4`)
    await wqCompose({ format, tl, win, takeDir, overlayDir: odir, work, out: silent, outMusic: music, audio: wav })
    poster(silent, Math.round((s.poster ?? 0) * tl.spb * 60), join(out, `${s.name}_${format}.png`))
    const [W, H] = WQ_SIZES[format]
    const box = bandBox(format, win)
    // the quote is measured against the app picture (4.7 % of its height in ref8 and ref9), ±10 %
    const typeRange = [(quotePx(format, win) * 0.9) / H, (quotePx(format, win) * 1.1) / H]
    const side = (audio) => ({
      name: s.name,
      style: s.style,
      template: 'window-quote',
      format,
      size: [W, H],
      band: box,
      fps: tl.fps,
      frames: tl.total,
      lengthRange: s.lengthRange ?? [12, 15],
      bpm: tl.bpm,
      grid: 'eighth notes',
      beatFrames: tl.beatFrames,
      cuts: tl.cuts,
      cutSeconds: MEASURED.cutSeconds,
      shots: tl.shots.map((x) => ({ from: x.from, to: x.to, src: x.src, view: x.view })),
      cards: tl.cards.map((c, i) => ({ text: c.text, style: c.style, from: c.from, to: c.to, px: ov.held[i]?.px ?? null, box: ov.held[i]?.box ?? null })),
      typeRange,
      glitches: [],
      audio,
      // the track the music cut carries (the silent cut names it too: the same seed and grid)
      music: { ...s.music, loudness: track.loudness },
      take: `promo/out/${s.name}_take.json`,
    })
    writeFileSync(silent.replace(/\.mp4$/, '.json'), JSON.stringify(side('none'), null, 1))
    writeFileSync(music.replace(/\.mp4$/, '.json'), JSON.stringify(side('music'), null, 1))
    writeFileSync(join(out, `${s.name}_${format}.txt`), captionText(s, format))
    for (const v of [silent, music]) {
      const r = await check(v)
      printCheck(v, r)
      results.push({ video: v, ok: r.ok })
    }
  }
  if (!flag('keep')) rmSync(work, { recursive: true, force: true })
  say(`done in ${((Date.now() - t0) / 1000).toFixed(0)} s`)
  if (results.some((r) => !r.ok)) process.exitCode = 1
}

function captionText(s, format) {
  return [
    `Suggestion only - nothing is posted. Posting needs the owner's OK per video and platform.`,
    `Video: ${s.name}_${format}.mp4 (${s.title ?? s.name}, style ${s.style})`,
    '',
    s.caption ?? '',
    '',
    (s.hashtags ?? []).map((h) => `#${h}`).join(' '),
    '',
    'Shown: the real app on an invented demo record (no real person, no real data). Music: generated by the project.',
    '',
  ].join('\n')
}

try {
  if (action === 'list') await list()
  else if (action === 'render' && args[1]) await render(resolve(args[1]))
  else if (action === 'check' && args[1]) {
    if (!existsSync(args[1])) throw new Error(`no such file: ${args[1]}`)
    const r = await check(resolve(args[1]), { profile: opt('profile', undefined) })
    printCheck(args[1], r)
    if (!r.ok) process.exitCode = 1
  } else {
    console.error('usage: promo.mjs list | render <script.yaml> [--format 9x16|16x9|1x1] [--keep] | check <video.mp4> [--profile p]')
    process.exitCode = 2
  }
} catch (e) {
  console.error(`promo: ${e instanceof Error ? e.message : e}`)
  process.exitCode = 1
}
