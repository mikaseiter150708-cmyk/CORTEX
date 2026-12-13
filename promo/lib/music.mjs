// The Promo Studio's own music (spec 18 §5, D-108): a small procedural engine that turns a seed into a
// short, dark electronic track — kick, clap, hats, a sidechained bass, a short lead, a riser and an
// impact before the drop, a pad in the quiet parts. No samples, no known song: every sound is computed
// here from sine, saw and noise. The same seed and arrangement give the same samples, bit for bit.
//
// The beat grid is known by construction (the engine plays on it), so no beat detector is needed:
// `beatsOf()` returns the beat times that every cut and text card snaps to.

export const RATE = 48000

/** mulberry32: a small, fast, seeded PRNG (the same seed gives the same numbers on every machine). */
export function rng(seed) {
  let a = seed >>> 0
  return () => {
    a = (a + 0x6d2b79f5) >>> 0
    let t = a
    t = Math.imul(t ^ (t >>> 15), t | 1)
    t ^= t + Math.imul(t ^ (t >>> 7), t | 61)
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296
  }
}

const midiHz = (m) => 440 * 2 ** ((m - 69) / 12)

/**
 * Parse an arrangement like "intro:2 build:1 drop:4 break:1 drop:2 outro:1" into sections of bars.
 * Section kinds: intro, build, drop, break, outro.
 */
export function parseArrangement(s) {
  const out = []
  for (const part of s.trim().split(/\s+/)) {
    const [kind, n] = part.split(':')
    const bars = Number(n)
    if (!['intro', 'build', 'drop', 'break', 'outro'].includes(kind) || !(bars > 0))
      throw new Error(`bad arrangement part "${part}"`)
    out.push({ kind, bars })
  }
  return out
}

/** The beat grid of a track: every beat (quarter note) from 0 to the end of the last bar. */
export function beatsOf({ bpm, arrangement }) {
  const sections = parseArrangement(arrangement)
  const bars = sections.reduce((n, s) => n + s.bars, 0)
  const spb = 60 / bpm
  const beats = []
  for (let i = 0; i <= bars * 4; i++) beats.push(+(i * spb).toFixed(6))
  const sectionStarts = []
  let bar = 0
  for (const s of sections) {
    sectionStarts.push({ kind: s.kind, bar, beat: bar * 4, at: +(bar * 4 * spb).toFixed(6) })
    bar += s.bars
  }
  return { bpm, spb, bars, beats, downbeats: beats.filter((_, i) => i % 4 === 0), sections: sectionStarts }
}

// ---- small DSP pieces ----

/** A state-variable filter (Chamberlin, two-times oversampled for stability at high cutoffs). */
function svf() {
  let low = 0
  let band = 0
  return (x, cutoff, q) => {
    const f = 2 * Math.sin((Math.PI * Math.min(cutoff, RATE * 0.22)) / (RATE * 2))
    const damp = 1 / q
    let high = 0
    for (let k = 0; k < 2; k++) {
      low += f * band
      high = x - low - damp * band
      band += f * high
    }
    return { low, band, high }
  }
}

/** Add `src` into the stereo buffers at sample `at` with gain and pan (-1 … 1). */
function mix(L, R, src, at, gain, pan = 0) {
  const gl = gain * Math.cos(((pan + 1) * Math.PI) / 4)
  const gr = gain * Math.sin(((pan + 1) * Math.PI) / 4)
  for (let i = 0; i < src.length; i++) {
    const j = at + i
    if (j < 0 || j >= L.length) continue
    L[j] += src[i] * gl
    R[j] += src[i] * gr
  }
}

function kick(rand, punch) {
  const n = Math.round(RATE * 0.42)
  const out = new Float32Array(n)
  let ph = 0
  for (let i = 0; i < n; i++) {
    const t = i / RATE
    const f = 44 + 120 * Math.exp(-t * 32) + 40 * Math.exp(-t * 180)
    ph += (2 * Math.PI * f) / RATE
    const amp = Math.exp(-t * 7.5) * (t < 0.002 ? t / 0.002 : 1)
    const click = (rand() * 2 - 1) * Math.exp(-t * 900) * 0.35
    out[i] = Math.tanh((Math.sin(ph) * amp + click) * punch) * 0.95
  }
  return out
}

function clap(rand) {
  const n = Math.round(RATE * 0.32)
  const out = new Float32Array(n)
  const f = svf()
  let ph = 0
  for (let i = 0; i < n; i++) {
    const t = i / RATE
    // three quick bursts then the tail, like hands a few ms apart
    let env = 0
    for (const d of [0, 0.011, 0.022]) if (t >= d) env = Math.max(env, Math.exp(-(t - d) * 160))
    env = Math.max(env, t > 0.022 ? 0.55 * Math.exp(-(t - 0.022) * 14) : 0)
    const nz = rand() * 2 - 1
    const b = f(nz, 1350, 1.6).band
    ph += (2 * Math.PI * 185) / RATE
    const body = Math.sin(ph) * Math.exp(-t * 40) * 0.35
    out[i] = (b * 1.8 * env + body) * 0.9
  }
  return out
}

function hat(rand, open) {
  const n = Math.round(RATE * (open ? 0.22 : 0.05))
  const out = new Float32Array(n)
  const f = svf()
  for (let i = 0; i < n; i++) {
    const t = i / RATE
    const env = Math.exp(-t * (open ? 16 : 95))
    out[i] = f(rand() * 2 - 1, 8200, 0.9).high * env
  }
  return out
}

/** A riser: filtered noise opening up over `seconds`, a rising tone under it. */
function riser(rand, seconds) {
  const n = Math.round(RATE * seconds)
  const out = new Float32Array(n)
  const f = svf()
  let ph = 0
  for (let i = 0; i < n; i++) {
    const u = i / n
    const cut = 400 + 9000 * u * u
    const nz = f(rand() * 2 - 1, cut, 2.2).band
    ph += (2 * Math.PI * (180 + 700 * u * u)) / RATE
    out[i] = (nz * 0.8 + Math.sin(ph) * 0.18) * u * u
  }
  return out
}

/** The impact on a drop's first beat: a deep falling sine and a noise crack. */
function impact(rand) {
  const n = Math.round(RATE * 1.6)
  const out = new Float32Array(n)
  let ph = 0
  const f = svf()
  for (let i = 0; i < n; i++) {
    const t = i / RATE
    ph += (2 * Math.PI * (32 + 60 * Math.exp(-t * 5))) / RATE
    const crack = f(rand() * 2 - 1, 2500, 0.7).low * Math.exp(-t * 9)
    out[i] = Math.tanh(Math.sin(ph) * Math.exp(-t * 2.2) * 1.4 + crack * 0.6) * 0.9
  }
  return out
}

/**
 * Render a track. `opts`: { seed, bpm, arrangement, tail?, loop? } → { left, right, beats }.
 * The track is the arrangement's bars plus a tail (default 1.2 s) for the last sounds to ring out.
 * With `loop: true` it is exactly the arrangement's bars and plays seamlessly on repeat: no final
 * impact, the last bar leads into the first, and what rings out past the end is folded onto the start.
 */
export function renderTrack(opts) {
  const { seed, bpm } = opts
  const grid = beatsOf(opts)
  const sections = parseArrangement(opts.arrangement)
  const loop = opts.loop === true
  const tail = loop ? 1.2 : (opts.tail ?? 1.2)
  const spb = 60 / bpm
  const total = Math.ceil((grid.bars * 4 * spb + tail) * RATE)
  const L = new Float32Array(total)
  const R = new Float32Array(total)
  const rand = rng(seed)
  // a dark key and a bass figure from the seed: minor-ish root, eight 16th steps per bar
  const roots = [33, 34, 36, 37, 38] // A1 … D2
  const root = roots[Math.floor(rand() * roots.length)]
  const scale = [0, 3, 5, 7, 10, 12, 15]
  const bassSteps = []
  for (let i = 0; i < 16; i++) {
    const on = i % 4 !== 0 && rand() < 0.62
    bassSteps.push(on ? scale[Math.floor(rand() * 3)] + (rand() < 0.15 ? 12 : 0) : null)
  }
  // the lead: a five-note motif in the upper octave, played twice per two bars
  const motif = []
  for (let i = 0; i < 5; i++) motif.push(scale[Math.floor(rand() * scale.length)] + 24 + 12)
  const motifRhythm = [0, 0.75, 1.5, 2, 3]
  const K = kick(rand, 1.6)
  const C = clap(rand)
  const HC = hat(rand, false)
  const HO = hat(rand, true)
  const sec = (b) => Math.round(b * spb * RATE)
  // the bus the kick ducks (bass, pad, lead): a sidechain envelope per sample
  const duck = new Float32Array(total).fill(1)
  const bassBuf = new Float32Array(total)
  const padBuf = new Float32Array(total)
  const leadBuf = new Float32Array(total)
  let bar = 0
  for (let s = 0; s < sections.length; s++) {
    const { kind, bars } = sections[s]
    const next = sections[s + 1]?.kind ?? (loop ? sections[0].kind : undefined)
    for (let b = 0; b < bars; b++, bar++) {
      const beat0 = bar * 4
      const lastBarOfSection = b === bars - 1
      const full = kind === 'drop'
      for (let q = 0; q < 4; q++) {
        const at = sec(beat0 + q)
        // kick: four on the floor in drops, only the downbeats in a build, none in intro/break/outro
        const kickOn = full || (kind === 'build' && q % 2 === 0) || (kind === 'outro' && b === 0 && q === 0)
        if (kickOn) {
          mix(L, R, K, at, 0.95)
          for (let i = 0; i < RATE * 0.3 && at + i < total; i++) {
            const t = i / RATE
            duck[at + i] = Math.min(duck[at + i], 1 - 0.85 * Math.exp(-t * 11))
          }
        }
        if (full && (q === 1 || q === 3)) mix(L, R, C, at, 0.55, 0.05)
        // hats: 8ths in drops and builds (open on the offbeat in drops), 16ths in the last drop bar
        if (full || kind === 'build' || kind === 'intro') {
          const div = full && lastBarOfSection && next !== 'drop' ? 4 : 2
          for (let h = 0; h < div; h++) {
            const off = h / div
            const hatAt = sec(beat0 + q + off)
            const isOff = off === 0.5
            if (kind === 'intro' && !isOff) continue
            const open = full && isOff && q % 2 === 1
            mix(L, R, open ? HO : HC, hatAt, (open ? 0.22 : 0.16) * (0.8 + 0.4 * rand()), isOff ? 0.35 : -0.25)
          }
        }
      }
      // bass: 16th steps of the figure in drops; long root notes in intro/build/break
      const bassVoice = (startBeat, beats, note, amp) => {
        const a = sec(startBeat)
        const n = sec(startBeat + beats) - a
        const f1 = midiHz(note)
        const filt = svf()
        let p1 = 0
        let p2 = 0.37
        for (let i = 0; i < n && a + i < total; i++) {
          const t = i / RATE
          p1 = (p1 + f1 / RATE) % 1
          p2 = (p2 + (f1 * 1.006) / RATE) % 1
          const saw = p1 * 2 - 1 + (p2 * 2 - 1)
          const env = Math.min(1, t / 0.004) * Math.exp(-t * (beats < 0.5 ? 6 : 1.2))
          const cut = 140 + 900 * Math.exp(-t * 14) + (full ? 300 : 0)
          const y = filt(saw * 0.5, cut, 3.2).low
          const sub = Math.sin(2 * Math.PI * (f1 / 2) * t) * 0.6
          bassBuf[a + i] += (y + sub) * env * amp
        }
      }
      if (full) {
        for (let st = 0; st < 16; st++) {
          const note = bassSteps[st]
          if (note !== null) bassVoice(beat0 + st / 4, 0.25, root + note, 0.5)
        }
      } else if (kind === 'build' || kind === 'break' || kind === 'intro') {
        bassVoice(beat0, 4, root, kind === 'intro' ? 0.18 : 0.3)
      }
      // pad: a dark minor chord, detuned saws through a low filter, in intro, break, outro and builds
      if (kind !== 'drop') {
        const a = sec(beat0)
        const n = sec(beat0 + 4) - a
        const notes = [root + 24, root + 27, root + 31, root + 34]
        const filt = svf()
        const ph = notes.map(() => rand())
        for (let i = 0; i < n && a + i < total; i++) {
          const t = i / RATE
          let v = 0
          notes.forEach((m, k) => {
            ph[k] = (ph[k] + (midiHz(m) * (1 + 0.003 * (k - 1.5))) / RATE) % 1
            v += ph[k] * 2 - 1
          })
          const swell = Math.min(1, t / 0.6) * (kind === 'outro' ? Math.exp(-t * 0.6) : 1)
          padBuf[a + i] += filt(v * 0.12, kind === 'build' ? 600 + 2400 * (t / (n / RATE)) : 700, 1.4).low * swell
        }
      }
      // lead: the motif in drops (every other bar answered an octave down); one stab ends the outro
      if (full) {
        motifRhythm.forEach((r, k) => {
          const a = sec(beat0 + r)
          const n = Math.round(RATE * 0.16)
          const m = motif[k] - (b % 2 === 1 ? 12 : 0)
          const f1 = midiHz(m)
          const filt = svf()
          let p = 0
          for (let i = 0; i < n && a + i < total; i++) {
            const t = i / RATE
            p = (p + f1 / RATE) % 1
            const sq = p < 0.5 ? 1 : -1
            const env = Math.exp(-t * 22)
            leadBuf[a + i] += filt(sq, 1200 + 3000 * env, 2).low * env * 0.2
          }
        })
      }
      // a riser over a build's last bar into the drop, and the impact on the drop's first beat
      if (kind === 'build' && lastBarOfSection && next === 'drop') mix(L, R, riser(rand, 4 * spb), sec(beat0), 0.32)
      if (kind === 'drop' && b === 0) mix(L, R, impact(rand), sec(beat0), 0.6)
    }
  }
  // the final note rings out: an impact and a low stab at the start of the tail (not in a loop)
  if (!loop) mix(L, R, impact(rand), sec(grid.bars * 4), 0.5)
  // the sidechained bus, the lead through a ping-pong delay of a dotted eighth
  const dly = Math.round(spb * 0.75 * RATE)
  for (let i = 0; i < total; i++) {
    const d = duck[i]
    const b = bassBuf[i] * d
    const p = padBuf[i] * (0.4 + 0.6 * d)
    const l = leadBuf[i] * (0.6 + 0.4 * d)
    const echoL = i >= dly ? leadBuf[i - dly] * 0.35 : 0
    const echoR = i >= 2 * dly ? leadBuf[i - 2 * dly] * 0.22 : 0
    L[i] += b + p + l + echoL
    R[i] += b + p + l * 0.9 + echoR
  }
  if (loop) {
    // fold the ring-out onto the start: on repeat the last bar's echoes sound under the first
    const n = sec(grid.bars * 4)
    for (let i = n; i < total; i++) {
      L[i - n] += L[i]
      R[i - n] += R[i]
    }
    return { left: L.slice(0, n), right: R.slice(0, n), beats: grid, key: root }
  }
  // a short fade at the very end so the file never ends on a click
  const fade = Math.round(RATE * 0.25)
  for (let i = 0; i < fade; i++) {
    const g = i / fade
    L[total - 1 - i] *= g
    R[total - 1 - i] *= g
  }
  return { left: L, right: R, beats: grid, key: root }
}

/**
 * Master the bus: gain, a soft saturation and a look-ahead peak limiter to `ceiling` (linear).
 * Deterministic; the caller measures loudness with ffmpeg's EBU R128 scanner and sets the gain.
 */
export function master(left, right, gain, ceiling = 0.85) {
  const n = left.length
  const L = new Float32Array(n)
  const R = new Float32Array(n)
  for (let i = 0; i < n; i++) {
    L[i] = Math.tanh(left[i] * gain * 0.9) / 0.9
    R[i] = Math.tanh(right[i] * gain * 0.9) / 0.9
  }
  // look-ahead limiter: the gain needed for the loudest peak in the next 2 ms, released over 80 ms
  const look = Math.round(RATE * 0.002)
  const rel = Math.exp(-1 / (RATE * 0.08))
  const need = new Float32Array(n)
  for (let i = 0; i < n; i++) {
    const p = Math.max(Math.abs(L[i]), Math.abs(R[i]))
    need[i] = p > ceiling ? ceiling / p : 1
  }
  // the minimum over the look-ahead window (a simple sliding minimum over a short window)
  let g = 1
  for (let i = 0; i < n; i++) {
    let m = 1
    for (let k = 0; k <= look && i + k < n; k++) m = Math.min(m, need[i + k])
    g = m < g ? m : m + (g - m) * rel
    L[i] = Math.max(-ceiling, Math.min(ceiling, L[i] * g))
    R[i] = Math.max(-ceiling, Math.min(ceiling, R[i] * g))
  }
  return { left: L, right: R }
}

/** 16-bit PCM WAV bytes of a stereo track (dithered with the seeded PRNG, so it stays deterministic). */
export function wav(left, right, seed = 1) {
  const n = left.length
  const buf = Buffer.alloc(44 + n * 4)
  buf.write('RIFF', 0)
  buf.writeUInt32LE(36 + n * 4, 4)
  buf.write('WAVE', 8)
  buf.write('fmt ', 12)
  buf.writeUInt32LE(16, 16)
  buf.writeUInt16LE(1, 20)
  buf.writeUInt16LE(2, 22)
  buf.writeUInt32LE(RATE, 24)
  buf.writeUInt32LE(RATE * 4, 28)
  buf.writeUInt16LE(4, 32)
  buf.writeUInt16LE(16, 34)
  buf.write('data', 36)
  buf.writeUInt32LE(n * 4, 40)
  const r = rng(seed ^ 0x5eed)
  const q = (v) => Math.max(-32768, Math.min(32767, Math.round(v * 32767 + (r() - r()) * 0.5)))
  for (let i = 0; i < n; i++) {
    buf.writeInt16LE(q(left[i]), 44 + i * 4)
    buf.writeInt16LE(q(right[i]), 46 + i * 4)
  }
  return buf
}
