// The promo script format (spec 18 §2.1): `promo/scripts/<name>.yaml` → a timeline in frames.
//
//   name, title, style (A–I), lengthRange [s, s], formats [9x16, 16x9], seed (recording seed)
//   music:  { seed, bpm, arrangement: "build:1 drop:4 …", tail }        → own procedural track
//   take:   { clock, settle, seconds, hash, before: [cmd], events: [{ at: s, cmd }] }  → the app take
//   shots:  [{ beat, beats, src: s, frame: punch|window, focus: [x, y], zoom, kick,
//              f9x16: { …overrides }, f16x9: { … } }]                     → hard cuts on beats
//   cards:  [{ beat, beats, text, style: word|quote|accent|line, dim, size }]
//   end:    { beat, line }   the end card (wordmark + one line) to the end of the video
//   glitch: [{ beat, frames }]   (≤ 4 frames)
//   poster: beat              caption: text, hashtags: [..]
import { readFileSync } from 'node:fs'
import { createRequire } from 'node:module'
import { resolve } from 'node:path'
import { beatsOf } from './music.mjs'

const require = createRequire(resolve(import.meta.dirname, '../../app/package.json'))
const yaml = require('js-yaml')

export function loadScript(file) {
  const s = yaml.load(readFileSync(file, 'utf8'))
  for (const k of ['name', 'style', 'music', 'take', 'shots']) if (s[k] === undefined) throw new Error(`${file}: "${k}" is missing`)
  return s
}

/**
 * The timeline of a script for one format, in frames at `fps`: beat frames, shots with their source
 * take frames, cards, glitches, the end card, the total length.
 */
export function timeline(s, format, fps = 60) {
  const grid = beatsOf(s.music)
  const spb = grid.spb
  const fr = (beat) => Math.round(beat * spb * fps)
  const total = Math.round((grid.bars * 4 * spb + (s.music.tail ?? 1.2)) * fps)
  const shots = s.shots.map((sh, i) => {
    const o = { ...(s.defaults?.[`f${format}`] ?? {}), ...sh, ...(sh[`f${format}`] ?? {}) }
    const from = fr(o.beat)
    const next = s.shots[i + 1]
    const to = next === undefined ? total : fr(next.beat)
    if (o.beats !== undefined && fr(o.beat + o.beats) !== to) throw new Error(`shot ${i} at beat ${o.beat}: its beats do not reach the next shot`)
    return { i, from, to, src: Math.round(o.src * fps), frame: o.frame ?? 'punch', focus: o.focus ?? [0.5, 0.5], zoom: o.zoom ?? 1, kick: o.kick === true, drift: o.drift ?? s.drift ?? 1, split: o.split }
  })
  if (shots[0]?.from !== 0) throw new Error('the first shot must start at beat 0')
  const cards = (s.cards ?? []).map((c) => ({ ...c, dim: c.dim ?? s.cardDim, from: fr(c.beat), to: fr(c.beat + c.beats) }))
  if (s.end) cards.push({ style: 'end', line: s.end.line, text: 'cortex', from: fr(s.end.beat), to: total, dim: s.end.dim ?? 0.55 })
  const glitches = (s.glitch ?? []).map((g, i) => ({ from: fr(g.beat), frames: g.frames ?? 3, seed: (s.seed ?? 1) * 31 + i }))
  return {
    fps,
    total,
    bpm: s.music.bpm,
    beatFrames: grid.beats.map((b) => b * fps),
    shots,
    cuts: shots.slice(1).map((x) => x.from),
    cards,
    glitches,
    grid,
  }
}

/** Every take frame some format's edit uses (the recorder writes only these). */
export function neededFrames(s, formats, fps = 60) {
  const need = new Set()
  for (const f of formats) {
    for (const sh of timeline(s, f, fps).shots) {
      for (let k = 0; k < sh.to - sh.from; k++) need.add(sh.src + k)
      if (sh.split) for (const p of sh.split) for (let k = 0; k < sh.to - sh.from; k++) need.add(Math.round(p.src * fps) + k)
    }
  }
  return need
}
