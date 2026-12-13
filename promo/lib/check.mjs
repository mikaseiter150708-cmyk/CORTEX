// `cortex promo check <video>` (spec 18 §2.5, tests 5–8, 14): black frames, duplicate frames (stutter at
// 60 fps), text in the platforms' unsafe zones, loudness (−14 LUFS ±1), length, and every cut and text
// card on a beat ±1 frame. The video alone is enough for black frames, duplicates, loudness, length and
// the detected cuts; the render's sidecar (`<video>.json`) adds the beat grid and the text boxes.
import { existsSync, readFileSync } from 'node:fs'
import { ffmpegLog, loudness, probe } from './ff.mjs'
import { frameHashesOf } from './hash.mjs'
import { PROFILES } from './overlay.mjs'

/** Frames that are (almost) pure black: blackdetect over every frame, no minimum length. */
export function blackFrames(video) {
  const log = ffmpegLog(['-i', video, '-map', '0:v:0', '-vf', 'blackdetect=d=0:pix_th=0.03:pic_th=0.995', '-an', '-f', 'null', '-'])
  return [...log.matchAll(/black_start:([\d.]+) black_end:([\d.]+)/g)].map((m) => ({ start: Number(m[1]), end: Number(m[2]) }))
}


/** The mean luma difference of every frame to the one before (signalstats YDIF). */
export function frameDiffs(video) {
  const log = ffmpegLog(['-i', video, '-map', '0:v:0', '-vf', 'signalstats,metadata=print:key=lavfi.signalstats.YDIF', '-an', '-f', 'null', '-'])
  return [...log.matchAll(/lavfi\.signalstats\.YDIF=([\d.]+)/g)].map((m) => Number(m[1]))
}

/** Frames whose scene-change score is high: the hard cuts the eye sees. */
export function sceneCuts(video, threshold = 0.1) {
  const log = ffmpegLog(['-i', video, '-map', '0:v:0', '-vf', `select='gt(scene\\,${threshold})',showinfo`, '-an', '-f', 'null', '-'])
  return [...log.matchAll(/n:\s*\d+\s+pts:\s*\d+\s+pts_time:([\d.]+)/g)].map((m) => Number(m[1]))
}

/**
 * Check a video. Returns { ok, checks: [{ name, ok, detail }] }. `opts.profile` picks the platform
 * profile (default: the first of the format).
 */
export async function check(video, opts = {}) {
  const checks = []
  const add = (name, ok, detail) => checks.push({ name, ok, detail })
  const side = `${video.replace(/\.mp4$/, '')}.json`
  const meta = existsSync(side) ? JSON.parse(readFileSync(side, 'utf8')) : null
  const p = probe(video)
  const v = p.streams.find((s) => s.codec_type === 'video')
  const a = p.streams.find((s) => s.codec_type === 'audio')
  const [num, den] = String(v?.r_frame_rate ?? '0/1').split('/').map(Number)
  const fps = num / den
  const duration = Number(p.format.duration)
  add('video stream', v !== undefined && v.codec_name === 'h264', `${v?.codec_name} ${v?.width}x${v?.height} @ ${fps.toFixed(2)} fps`)
  add('frame rate 60', Math.abs(fps - 60) < 0.01, `${fps.toFixed(3)} fps`)
  // length: the style's range from the sidecar, else 5–60 s
  const [lo, hi] = meta?.lengthRange ?? [5, 60]
  add('length', duration >= lo && duration <= hi + 0.05, `${duration.toFixed(2)} s (allowed ${lo}–${hi} s)`)
  // black frames
  const black = blackFrames(video)
  add('no black frames', black.length === 0, black.length === 0 ? 'none' : black.map((b) => `${b.start.toFixed(3)}–${b.end.toFixed(3)} s`).join(', '))
  // duplicates: a frame (almost) equal to the one before is a stall at 60 fps, measured as the mean
  // luma difference to the previous frame (signalstats YDIF, 0–255)
  const hashes = frameHashesOf(video)
  const ydif = frameDiffs(video)
  const dups = []
  // a repeat: under 0.02 (an encoded repeat of the same picture measures about 0.01), or under 0.05
  // while the frames around it move four times as much (a single stall inside motion); a slow pan over
  // a nearly black picture measures 0.03-0.05 on every frame and is motion, not a stall
  const median = (a) => [...a].sort((x, z) => x - z)[a.length >> 1] ?? 0
  // "around" stays inside the frame's own shot when the sidecar knows the cuts: next to a hard cut the
  // other shot's motion (or the cut itself) says nothing about a stall in this one
  const cutList = meta?.cuts ?? []
  const shotOf = (i) => cutList.filter((c) => c <= i).length
  for (let i = 1; i < ydif.length; i++) {
    const same = (k) => k !== i && k >= 1 && k < ydif.length && shotOf(k) === shotOf(i) && !cutList.includes(k)
    const win = []
    for (let k = i - 5; k <= i + 5; k++) if (same(k)) win.push(ydif[k])
    const around = median(win)
    if (ydif[i] < 0.02 || (ydif[i] < 0.05 && ydif[i] < 0.25 * around)) dups.push(i)
  }
  const minDif = Math.min(...ydif.slice(1))
  add('no duplicate frames', dups.length === 0, dups.length === 0 ? `${hashes.length} frames, each differs from the one before (smallest mean difference ${minDif.toFixed(3)})` : `${dups.length} repeated: frames ${dups.slice(0, 12).join(', ')}${dups.length > 12 ? ' …' : ''}`)
  // loudness (a cut made for a sound added in the app has no audio stream at all; a quiet bed is
  // mastered to its own target, the sidecar says which)
  const target = meta?.music?.lufs ?? -14
  if (meta?.audio === 'none') add('no sound (for a sound added in the app)', a === undefined, a === undefined ? 'no audio stream' : `an audio stream (${a.codec_name}) is in the file`)
  else if (a === undefined) add('loudness', false, 'no audio stream')
  else {
    const lu = loudness(video)
    add(`loudness ${target} LUFS ±1`, Math.abs(lu.integrated - target) <= 1, `${lu.integrated} LUFS integrated, true peak ${lu.truePeak} dBTP, LRA ${lu.range} LU`)
    add('true peak ≤ −1 dBTP', lu.truePeak <= -1, `${lu.truePeak} dBTP`)
  }
  if (meta === null) {
    add('sidecar', true, 'no render sidecar: beat and safe-zone checks skipped')
    return { ok: checks.every((c) => c.ok), checks, frames: hashes.length }
  }
  // safe zones: every text box of every card inside the profile's free area
  const [W, H] = [v.width, v.height]
  const profiles = PROFILES[meta.format] ?? {}
  for (const [pname, z] of Object.entries(profiles)) {
    if (opts.profile && opts.profile !== pname) continue
    const bad = meta.cards.filter((c) => {
      const b = c.box
      if (b === null) return true
      return b.y0 < z.top * H || b.y1 > (1 - z.bottom) * H || b.x0 < z.side * W || b.x1 > (1 - z.side) * W
    })
    add(`text in safe zones (${pname})`, bad.length === 0, bad.length === 0 ? `${meta.cards.length} cards inside top ${z.top * 100} %, bottom ${z.bottom * 100} %, sides ${z.side * 100} %` : bad.map((c) => `"${c.text}" ${JSON.stringify(c.box)}`).join('; '))
  }
  // type size: 7–11 % of the frame height (spec 18 §4), or the template's own measured range (the
  // window + quote template: the references' small quote)
  const [tlo, thi] = meta.typeRange ?? [0.07, 0.11]
  // the comment cards of format B carry their own small type (TikTok's), not the quote's
  const sizes = meta.cards.filter((c) => c.style !== 'end' && c.style !== 'line' && c.style !== 'mark' && c.style !== 'comments').map((c) => c.px / H)
  const pc = (x) => `${(x * 100).toFixed(1)} %`
  add(`type ${pc(tlo)}–${pc(thi)} of height`, sizes.every((s) => s >= tlo - 1e-9 && s <= thi + 1e-9), sizes.map(pc).join(', '))
  if (meta.cutSeconds) {
    const [clo, chi] = meta.cutSeconds
    const lens = meta.shots.map((x) => (x.to - x.from) / fps)
    const bad = lens.filter((l) => l < clo - 1e-6 || l > chi + 1e-6)
    add(`a cut every ${clo}–${chi} s`, bad.length === 0, `${lens.length} shots, ${Math.min(...lens).toFixed(2)}–${Math.max(...lens).toFixed(2)} s${bad.length ? `; outside: ${bad.map((l) => l.toFixed(2)).join(', ')}` : ''}`)
  }
  // beats: the planned cuts and card starts, and the cuts the video shows
  const onBeat = (frame) => meta.beatFrames.some((bf) => Math.abs(bf - frame) <= 1.01)
  const planned = [...meta.cuts.map((f) => ['cut', f]), ...meta.cards.map((c) => ['card', c.from]), ...meta.cards.map((c) => ['card end', c.to])]
  const off = planned.filter(([, f]) => f < hashes.length && !onBeat(f))
  add('cuts and cards on the beat ±1 frame', off.length === 0, off.length === 0 ? `${planned.length} cut/card frames on the ${meta.bpm} BPM grid${meta.grid ? ` (${meta.grid})` : ''}` : off.map(([k, f]) => `${k} at frame ${f}`).join(', '))
  // a glitch and the frames it lets go of (its release shows as a change on a light theme)
  const glitchy = (f) => meta.glitches.some((g) => f >= g.from - 1 && f <= g.from + g.frames + 3)
  const seen = sceneCuts(video).map((t) => Math.round(t * fps)).filter((f) => !glitchy(f))
  // a hard cut can show on two frames (the cut and the first frame of its kick): the frame right
  // after a planned cut belongs to that cut
  const planned2 = [...meta.cuts, ...meta.cards.map((c) => c.from)]
  const seenOff = seen.filter((f) => !onBeat(f) && !planned2.some((c) => f - c >= 0 && f - c <= 2))
  add('detected cuts on the beat ±1 frame', seenOff.length === 0, seenOff.length === 0 ? `${seen.length} hard cuts detected, all on a beat` : `off the beat: frames ${seenOff.join(', ')}`)
  const glitchOk = meta.glitches.every((g) => g.frames <= 4)
  add('glitch ≤ 4 frames', glitchOk, meta.glitches.map((g) => `${g.frames} at ${g.from}`).join(', ') || 'none')
  return { ok: checks.every((c) => c.ok), checks, frames: hashes.length }
}
