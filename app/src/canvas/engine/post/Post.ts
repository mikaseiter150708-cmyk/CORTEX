// Post chain (09 §1.13): HDR RGBA16F target → bloom (13-tap down, tent up, mip chain from half
// resolution) → DOF (3D only, half resolution, 12-tap Poisson gather) → composite (soft clip, bloom add,
// radial chromatic offset, glitch bands, grain) → canvas. Auto exposure reads a fine bloom mip.
//
// Memory (spec 20 §3.3): a target exists only while a pass reads it. The HDR target's alpha is the sum
// of the point alphas — the weight of the DOF's mean depth — so the weighted depth needs one channel
// (R16F) instead of two, and only while the DOF runs. The bloom chain is R11G11B10F (half the bytes;
// no pass reads its alpha). The HDR target stays RGBA16F: it needs the alpha, and R11G11B10F loses
// light under additive blending (measured: 2–12 % of the sum, up to 17 steps of 255 after the tone
// curve, docs/RAM.md ram-gpu). The depth texture exists only while the tissue layer is drawn, the DOF target only while
// the aperture is open, the bloom chain only while bloom shows. `release()` frees them all (window
// hidden); the next `prepare()` builds what the frame needs again, in that frame.
import {
  bindTex,
  framebuffer,
  FULLSCREEN_VS,
  program,
  texBytes,
  texture,
  type Program,
  type Tex,
} from '../gl'
import { TONE_GLSL } from '../../layouts/anatomyFx'

/** The trail's light as the picture adds it: `uTrailGain` × the trail, with a soft shoulder where many
 *  comets cross (a long exposure's), so a single comet passes almost unchanged and a dense bundle
 *  never burns the form out to white. */
const TRAIL_GLSL = /* glsl */ `
uniform sampler2D uTrail;
uniform float uTrailGain;   // 0 = no trails this frame
uniform float uTrailSat;    // the trail light where the shoulder halves it
vec4 trailAt(vec2 uv) {
  if (uTrailGain <= 0.0) return vec4(0.0);
  vec4 t = texture(uTrail, uv) * uTrailGain;
  float lum = dot(t.rgb, vec3(0.2126, 0.7152, 0.0722));
  return t * (uTrailSat / (uTrailSat + lum));
}
`

const DOWN_FS = /* glsl */ `#version 300 es
precision highp float;
uniform sampler2D uSrc;
uniform vec2 uTexel;
in vec2 vUv;
out vec4 o;
${TRAIL_GLSL}
// 13-tap downsample (Jimenez 2014)
void main() {
  vec2 t = uTexel;
  vec3 a = texture(uSrc, vUv + t * vec2(-2.0, 2.0)).rgb;
  vec3 b = texture(uSrc, vUv + t * vec2(0.0, 2.0)).rgb;
  vec3 c = texture(uSrc, vUv + t * vec2(2.0, 2.0)).rgb;
  vec3 d = texture(uSrc, vUv + t * vec2(-2.0, 0.0)).rgb;
  vec3 e = texture(uSrc, vUv).rgb;
  vec3 f = texture(uSrc, vUv + t * vec2(2.0, 0.0)).rgb;
  vec3 g = texture(uSrc, vUv + t * vec2(-2.0, -2.0)).rgb;
  vec3 h = texture(uSrc, vUv + t * vec2(0.0, -2.0)).rgb;
  vec3 i = texture(uSrc, vUv + t * vec2(2.0, -2.0)).rgb;
  vec3 j = texture(uSrc, vUv + t * vec2(-1.0, 1.0)).rgb;
  vec3 k = texture(uSrc, vUv + t * vec2(1.0, 1.0)).rgb;
  vec3 l = texture(uSrc, vUv + t * vec2(-1.0, -1.0)).rgb;
  vec3 m = texture(uSrc, vUv + t * vec2(1.0, -1.0)).rgb;
  vec3 col = e * 0.125 + (a + c + g + i) * 0.03125 + (b + d + f + h) * 0.0625 + (j + k + l + m) * 0.125;
  // the first pass also takes the trails (half resolution, the size of this mip): they glow too
  col += trailAt(vUv).rgb;
  o = vec4(col, 1.0);
}`

const UP_FS = /* glsl */ `#version 300 es
precision highp float;
uniform sampler2D uSrc;
uniform vec2 uTexel;
uniform float uRadius;
in vec2 vUv;
out vec4 o;
// 3×3 tent upsample, added onto the next larger mip
void main() {
  vec2 t = uTexel * uRadius;
  vec3 s = texture(uSrc, vUv + vec2(-t.x, t.y)).rgb + texture(uSrc, vUv + vec2(t.x, t.y)).rgb
         + texture(uSrc, vUv + vec2(-t.x, -t.y)).rgb + texture(uSrc, vUv + vec2(t.x, -t.y)).rgb;
  s += 2.0 * (texture(uSrc, vUv + vec2(0.0, t.y)).rgb + texture(uSrc, vUv + vec2(0.0, -t.y)).rgb
            + texture(uSrc, vUv + vec2(-t.x, 0.0)).rgb + texture(uSrc, vUv + vec2(t.x, 0.0)).rgb);
  s += 4.0 * texture(uSrc, vUv).rgb;
  o = vec4(s / 16.0, 1.0);
}`

const DOF_FS = /* glsl */ `#version 300 es
precision highp float;
uniform sampler2D uHdr, uDepth;
uniform vec2 uTexel;        // full-resolution texel
uniform float uAperture, uFocus, uMaxCoc;
in vec2 vUv;
out vec4 o;
// circle of confusion in full-resolution px from the weighted mean depth (09 §1.10): Σ depth·α in
// uDepth.r over Σ α in the HDR target's alpha
float cocOf(float depthSum, float weight) {
  if (weight < 1e-3) return 0.0;
  float z = depthSum / weight;
  return min(uMaxCoc, uAperture * 18.0 * abs(z - uFocus) / max(z, 1e-3));
}
const vec2 TAPS[12] = vec2[12](
  vec2(-0.326, -0.406), vec2(-0.840, -0.074), vec2(-0.696, 0.457), vec2(-0.203, 0.621),
  vec2(0.962, -0.195), vec2(0.473, -0.480), vec2(0.519, 0.767), vec2(0.185, -0.893),
  vec2(0.507, 0.064), vec2(0.896, 0.412), vec2(-0.322, -0.933), vec2(-0.792, -0.598));
void main() {
  vec4 h0 = texture(uHdr, vUv);
  float own = cocOf(texture(uDepth, vUv).r, h0.a);
  vec3 sum = h0.rgb;
  float wsum = 1.0;
  float reach = own;
  // scatter as gather: a tap counts when its own blur circle reaches this pixel, so out-of-focus
  // points spread over the empty space around them instead of ending at a hard edge
  for (int i = 0; i < 12; i++) {
    vec2 off = TAPS[i] * uMaxCoc;
    vec2 uv = vUv + off * uTexel;
    vec4 h = texture(uHdr, uv);
    float c = cocOf(texture(uDepth, uv).r, h.a);
    float dist = length(off);
    float w = clamp(c - dist + 1.0, 0.0, 1.0);
    sum += h.rgb * w;
    wsum += w;
    reach = max(reach, c * w);
  }
  o = vec4(sum / wsum, clamp((reach - 0.5) / 1.5, 0.0, 1.0));
}`

// Trails (D-116): the trail target (half resolution) keeps the flow's tracers like a long exposure.
// Each frame it is multiplied by the decay (blend: dst × constant alpha; this pass writes nothing of its
// own), the tracers are drawn into it as streaks, and the bloom's first pass and the composite add it,
// so the currents glow like the rest of the light (no full-size pass of its own: measured, each
// full-size pass at 2880 × 1800 cost 2–3 ms).
const TRAIL_FADE_FS = /* glsl */ `#version 300 es
precision mediump float;
out vec4 o;
void main() { o = vec4(0.0); }`

const COMPOSITE_FS = /* glsl */ `#version 300 es
precision highp float;
uniform sampler2D uHdr, uBloom, uDof;
uniform float uDofOn;
uniform float uBloomOn, uBloomIntensity, uChroma, uGrain, uTime, uExposure;
uniform vec2 uResolution;
uniform vec3 uBg;
uniform int uGlitchCount;
uniform vec4 uGlitch[6];   // y0, y1 (uv), x offset (uv), noise
uniform float uInk;        // 1 = ink (light themes): the HDR target holds premultiplied "over" colour
uniform vec4 uCrt;         // CRT (14 §4.2): scanlines (drawn by the page), curvature, flicker, fringe (px)
uniform float uTone;       // 0 soft clip (token colours exact), 1 the anatomy's AgX-like curve (16 §2.4)
in vec2 vUv;
out vec4 o;
${TRAIL_GLSL}

float ign(vec2 p) { return fract(52.9829189 * fract(dot(p, vec2(0.06711056, 0.00583715)))); }

${TONE_GLSL}
vec3 softClip(vec3 c) {
  // only above 1.0 (09 §1.13): token colours stay exact at normal density
  return mix(c, 1.0 + (c - 1.0) / (1.0 + (c - 1.0) * 1.8), step(1.0, c));
}

void main() {
  vec2 uv = vUv;
  float bezel = 0.0;
  if (uCrt.y > 0.0) {
    // barrel distortion of the tube: the picture bulges, its corners leave the glass
    vec2 c = uv * 2.0 - 1.0;
    c *= 1.0 + uCrt.y * dot(c, c);
    uv = c * 0.5 + 0.5;
    vec2 out2 = max(abs(c) - 1.0, 0.0);
    bezel = clamp(length(out2) * 400.0, 0.0, 1.0);
  }
  float noise = 0.0;
  for (int i = 0; i < 6; i++) {
    if (i >= uGlitchCount) break;
    vec4 g = uGlitch[i];
    if (uv.y >= g.x && uv.y <= g.y) { uv.x += g.z; noise = g.w; }
  }
  vec3 col;
  float chroma = max(uChroma, uCrt.w);
  if (chroma > 0.0) {
    vec2 d = uv - 0.5;
    vec2 off = chroma / uResolution * d * length(d) * 2.0 * 2.0;
    col = vec3(texture(uHdr, uv + off).r, texture(uHdr, uv).g, texture(uHdr, uv - off).b);
  } else {
    col = texture(uHdr, uv).rgb;
  }
  if (uDofOn > 0.5) {
    vec4 b = texture(uDof, uv);
    col = mix(col, b.rgb, b.a);
  }
  vec4 trail = trailAt(uv);
  vec2 px = gl_FragCoord.xy + floor(uTime * 60.0) * vec2(17.0, 31.0);
  float n = ign(px) - 0.5;
  if (uInk > 0.5) {
    // ink "over" the paper (09 §1.9): coverage hides the paper, the exposure fades the ink as a whole
    float cover = clamp(texture(uHdr, uv).a + trail.a, 0.0, 1.0) * uExposure;
    vec3 ink = uBg * (1.0 - cover) + (col + trail.rgb) * uExposure;
    ink *= 1.0 + n * 2.0 * uGrain;
    ink += noise * (ign(px * 1.7) - 0.5) * 0.08;
    o = vec4(ink, 1.0);
  } else {
    col += trail.rgb;
    if (uBloomOn > 0.5) col += texture(uBloom, uv).rgb * uBloomIntensity;
    col *= uExposure;
    col = uTone > 0.001 ? mix(softClip(col), toneAgx(col), uTone) : softClip(col);
    col += col * n * 2.0 * uGrain;
    col += noise * (ign(px * 1.7) - 0.5) * 0.08;
    // dither: triangular noise of about two 8-bit steps wherever the bloom reaches, so its soft halos
    // do not break into concentric bands, also after video compression (critic round 4 of the start
    // film); where there is no light at all the background stays exact
    float tri = ign(px * 1.31 + 7.0) + ign(px * 0.73 + 3.0) - 1.0;
    col += tri * (1.6 / 255.0) * smoothstep(0.0, 0.6 / 255.0, max(col.r, max(col.g, col.b)));
    o = vec4(uBg + col, 1.0);
  }
  if (uCrt.x > 0.0 || uCrt.z > 0.0 || uCrt.y > 0.0) {
    // the scanlines lie over the whole window as one layer (design/themes.css), so the canvas does not
    // draw a second set; here: a slow flicker of the whole tube, a soft vignette, the dark bezel
    float flick = 1.0 - uCrt.z * ign(vec2(floor(uTime * 12.0), 3.0));
    vec2 v = vUv * 2.0 - 1.0;
    float vig = 1.0 - 0.16 * dot(v, v) * (uCrt.y > 0.0 ? 1.0 : 0.6);
    o.rgb *= flick * vig;
    o.rgb = mix(o.rgb, uBg * 0.25, bezel);
  }
}`

export interface PostParams {
  bloom: boolean
  bloomIntensity: number
  bloomRadius: number
  bloomMips: number
  chroma: number // peak in px
  grain: number // 0.015 = ±1.5 %
  time: number
  exposure: number
  bg: [number, number, number]
  glitch: Float32Array // 6 × vec4
  glitchCount: number
  /** DOF (3D only): aperture 0 (off) … 0.6, focus = view depth of the camera target */
  aperture: number
  focus: number
  /** ink (light themes): premultiplied "over" onto the background, no bloom (09 §1.9) */
  ink?: boolean
  /** CRT post effects (14 §4.2): scanlines, curvature, flicker, colour fringe in px */
  crt?: [number, number, number, number]
  /** 0 soft clip, 1 the anatomy's AgX-like tone curve (16 §2.4) */
  tone?: number
}

/** What a frame reads besides the HDR colour (spec 20 §3.3: nothing else is allocated). */
export interface PostNeeds {
  /** bloom mip levels (0 = no bloom) */
  mips: number
  /** the DOF pass runs: weighted depth and the half-resolution DOF target */
  dof: boolean
  /** the tissue layer is drawn: a depth buffer the points test against */
  depth: boolean
  /** Trails are on: the trail target (full size, RGBA16F) */
  trail?: boolean
}

/** frames a target stays after its pass last ran (≈ 3 s at 60 fps), so a pause does not churn */
const HOLD_FRAMES = 180

export class Post {
  /** rgb = light, a = Σ point alpha (coverage, and the weight of the DOF's mean depth) */
  hdr: Tex | null = null
  /** Σ depth · alpha (R16F), drawn as the second colour target while the DOF needs it */
  private depthW: Tex | null = null
  /** depth of the tissue layer; null while no tissue is drawn */
  depthTex: WebGLTexture | null = null
  /** the scene framebuffer as last configured (colour, + weighted depth, + depth) */
  private sceneFb: WebGLFramebuffer | null = null
  /** the same colour targets without the depth attachment (particles may sample `depthTex`) */
  private flatFb: WebGLFramebuffer | null = null
  private sceneKey = ''
  private dofTex: Tex | null = null
  private dofFb: WebGLFramebuffer | null = null
  private dofIdle = 0
  private depthIdle = 0
  /** the flow's comet trails (D-116): there while Trails run, freed a while after */
  private trail: Tex | null = null
  private trailFb: WebGLFramebuffer | null = null
  private trailIdle = 0
  private trailFade: Program
  /** the trails' light this frame (0 = none) and its shoulder (see TRAIL_GLSL) */
  trailGain = 0
  trailSat = 0.6
  private dof: Program
  // auto exposure (09 §1.9): async readback of a fine bloom mip, 4 frames late
  private aePbo: WebGLBuffer
  private aeFence: WebGLSync | null = null
  private aeSize: [number, number] = [0, 0]
  private aeAge = 0
  private aePboBytes = 0
  private aeBuf = new Float32Array(0)
  private aeEach = new Float32Array(0)
  /** mean luminance of lit pixels, last measured (diagnostics and calibration) */
  litLuminance = 0
  /** mean luminance of the whole frame (09 §1.9 measures this, target 0.18) */
  meanLuminance = 0
  /** 99.5th percentile of a fine bloom mip's luminance: local density, the burn-out metric */
  peakLuminance = 0
  private mips: Tex[] = []
  private mipFbs: WebGLFramebuffer[] = []
  private down: Program
  private up: Program
  private comp: Program
  private vao: WebGLVertexArrayObject
  /** 1 × 1 stand-in for a sampler whose pass is off this frame (its value is never used) */
  private blank: Tex
  w = 0
  h = 0

  constructor(private gl: WebGL2RenderingContext) {
    this.down = program(gl, FULLSCREEN_VS, DOWN_FS, 'bloom.down')
    this.up = program(gl, FULLSCREEN_VS, UP_FS, 'bloom.up')
    this.comp = program(gl, FULLSCREEN_VS, COMPOSITE_FS, 'composite')
    this.dof = program(gl, FULLSCREEN_VS, DOF_FS, 'dof')
    this.trailFade = program(gl, FULLSCREEN_VS, TRAIL_FADE_FS, 'trail.fade')
    this.vao = gl.createVertexArray()
    this.blank = texture(gl, 1, 1, 'rgba8', true)
    this.aePbo = gl.createBuffer()
  }

  /** Make the targets this frame reads exist at `w × h`; free what no pass has read for a while. */
  prepare(w: number, h: number, need: PostNeeds): void {
    const gl = this.gl
    if (w !== this.w || h !== this.h) {
      this.release()
      this.w = w
      this.h = h
    }
    this.hdr ??= texture(gl, w, h, 'rgba16f', true)
    // weighted depth and DOF target: there while the aperture is open, held a moment after it shut
    this.dofIdle = need.dof ? 0 : this.dofIdle + 1
    if (need.dof) {
      this.depthW ??= texture(gl, w, h, 'r16f', true)
      if (this.dofTex === null) {
        this.dofTex = texture(gl, Math.max(1, w >> 1), Math.max(1, h >> 1), 'rgba16f', true)
        this.dofFb = framebuffer(gl, [this.dofTex])
      }
    } else if (this.dofIdle > HOLD_FRAMES) this.freeDof()
    this.trailIdle = need.trail === true ? 0 : this.trailIdle + 1
    if (need.trail === true && this.trail === null) {
      this.trail = texture(gl, Math.max(1, w >> 1), Math.max(1, h >> 1), 'rgba16f', true)
      this.trailFb = framebuffer(gl, [this.trail])
    } else if (this.trailIdle > HOLD_FRAMES) this.freeTrail()
    this.depthIdle = need.depth ? 0 : this.depthIdle + 1
    if (need.depth) this.depthTex ??= Post.depthTexture(gl, w, h)
    else if (this.depthIdle > HOLD_FRAMES && this.depthTex !== null) {
      gl.deleteTexture(this.depthTex)
      this.depthTex = null
    }
    // scene framebuffers follow the attachments that exist
    const key = `${this.depthW === null ? 'c' : 'cw'}${this.depthTex === null ? '' : 'd'}`
    if (key !== this.sceneKey || this.sceneFb === null) {
      if (this.sceneFb !== null) gl.deleteFramebuffer(this.sceneFb)
      if (this.flatFb !== null) gl.deleteFramebuffer(this.flatFb)
      const colour = this.depthW === null ? [this.hdr] : [this.hdr, this.depthW]
      this.flatFb = framebuffer(gl, colour)
      this.sceneFb = framebuffer(gl, colour)
      if (this.depthTex !== null) {
        gl.bindFramebuffer(gl.FRAMEBUFFER, this.sceneFb)
        gl.framebufferTexture2D(gl.FRAMEBUFFER, gl.DEPTH_ATTACHMENT, gl.TEXTURE_2D, this.depthTex, 0)
        gl.bindFramebuffer(gl.FRAMEBUFFER, null)
      }
      this.sceneKey = key
    }
    if (need.mips !== this.mips.length) {
      this.freeMips()
      let mw = Math.max(1, w >> 1)
      let mh = Math.max(1, h >> 1)
      for (let i = 0; i < need.mips; i++) {
        const t = texture(gl, mw, mh, 'r11g11b10f', true)
        this.mips.push(t)
        this.mipFbs.push(framebuffer(gl, [t]))
        mw = Math.max(1, mw >> 1)
        mh = Math.max(1, mh >> 1)
      }
    }
  }

  private freeDof(): void {
    const gl = this.gl
    if (this.dofTex === null && this.depthW === null) return
    if (this.dofTex !== null) gl.deleteTexture(this.dofTex.tex)
    if (this.dofFb !== null) gl.deleteFramebuffer(this.dofFb)
    if (this.depthW !== null) gl.deleteTexture(this.depthW.tex)
    this.dofTex = null
    this.dofFb = null
    this.depthW = null
  }

  private freeTrail(): void {
    if (this.trail === null) return
    this.gl.deleteTexture(this.trail.tex)
    if (this.trailFb !== null) this.gl.deleteFramebuffer(this.trailFb)
    this.trail = null
    this.trailFb = null
  }

  /** Switch to the trail target and let what it holds fade: × `keep` (0 clears it, 1 keeps it).
   *  False when there is no trail target this frame. */
  beginTrail(keep: number): boolean {
    const gl = this.gl
    if (this.trail === null || this.trailFb === null) return false
    gl.bindFramebuffer(gl.FRAMEBUFFER, this.trailFb)
    gl.viewport(0, 0, this.trail.w, this.trail.h)
    if (keep <= 0) {
      gl.clearColor(0, 0, 0, 0)
      gl.clear(gl.COLOR_BUFFER_BIT)
    } else if (keep < 1) {
      gl.enable(gl.BLEND)
      gl.blendFunc(gl.ZERO, gl.CONSTANT_ALPHA)
      gl.blendColor(0, 0, 0, keep)
      gl.useProgram(this.trailFade.prog)
      this.fullscreen()
      gl.bindVertexArray(null)
      gl.disable(gl.BLEND)
    }
    return true
  }

  /** Bind the trail target (or a stand-in) on `unit` with this frame's gain and shoulder. */
  private bindTrail(p: Program, unit: number): void {
    const gl = this.gl
    const on = this.trail !== null && this.trailGain > 0
    bindTex(gl, unit, on && this.trail !== null ? this.trail : this.blank, p.u['uTrail'])
    gl.uniform1f(p.u['uTrailGain'] ?? null, on ? this.trailGain : 0)
    gl.uniform1f(p.u['uTrailSat'] ?? null, this.trailSat)
  }

  /** The trail target's size (device px), or null when there is none. */
  get trailSize(): [number, number] | null {
    return this.trail === null ? null : [this.trail.w, this.trail.h]
  }

  private freeMips(): void {
    const gl = this.gl
    for (const m of this.mips) gl.deleteTexture(m.tex)
    for (const f of this.mipFbs) gl.deleteFramebuffer(f)
    this.mips = []
    this.mipFbs = []
    // a readback of a deleted mip is dropped, not read
    if (this.aeFence !== null) {
      gl.deleteSync(this.aeFence)
      this.aeFence = null
    }
  }

  /** Free every sized target (window hidden, spec 20 §3.3); `prepare` builds them again in one frame. */
  release(): void {
    const gl = this.gl
    this.freeDof()
    this.freeMips()
    this.freeTrail()
    if (this.hdr !== null) gl.deleteTexture(this.hdr.tex)
    if (this.depthTex !== null) gl.deleteTexture(this.depthTex)
    if (this.sceneFb !== null) gl.deleteFramebuffer(this.sceneFb)
    if (this.flatFb !== null) gl.deleteFramebuffer(this.flatFb)
    this.hdr = null
    this.depthTex = null
    this.sceneFb = null
    this.flatFb = null
    this.sceneKey = ''
    this.w = 0
    this.h = 0
  }

  /** GPU bytes per target as allocated now (spec 20: the engine counts its own targets). */
  bytes(): Record<string, number> {
    const out: Record<string, number> = {}
    if (this.hdr !== null) out['hdr rgba16f'] = texBytes(this.hdr)
    if (this.depthW !== null) out['weighted depth r16f'] = texBytes(this.depthW)
    if (this.depthTex !== null) out['tissue depth 24'] = this.w * this.h * 4
    if (this.dofTex !== null) out['dof rgba16f (half)'] = texBytes(this.dofTex)
    if (this.trail !== null) out['trail rgba16f (half)'] = texBytes(this.trail)
    if (this.mips.length > 0) out['bloom chain r11g11b10f'] = this.mips.reduce((a, t) => a + texBytes(t), 0)
    return out
  }

  private static depthTexture(gl: WebGL2RenderingContext, w: number, h: number): WebGLTexture {
    const t = gl.createTexture()
    gl.bindTexture(gl.TEXTURE_2D, t)
    gl.texImage2D(gl.TEXTURE_2D, 0, gl.DEPTH_COMPONENT24, w, h, 0, gl.DEPTH_COMPONENT, gl.UNSIGNED_INT, null)
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.NEAREST)
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.NEAREST)
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE)
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE)
    return t
  }

  /** Switch to the colour targets without depth (after the tissue pass, after picking). */
  rebind(): void {
    const gl = this.gl
    gl.bindFramebuffer(gl.FRAMEBUFFER, this.flatFb)
    gl.viewport(0, 0, this.w, this.h)
  }

  beginScene(): void {
    const gl = this.gl
    gl.bindFramebuffer(gl.FRAMEBUFFER, this.sceneFb)
    gl.viewport(0, 0, this.w, this.h)
    gl.clearColor(0, 0, 0, 0)
    if (this.depthTex !== null) {
      gl.clearDepth(1)
      gl.depthMask(true)
      gl.clear(gl.COLOR_BUFFER_BIT | gl.DEPTH_BUFFER_BIT)
    } else gl.clear(gl.COLOR_BUFFER_BIT)
  }

  /** Read the smallest bloom mip without stalling: start a readback into a PBO, collect it 4 frames
   *  later. Lit luminance = Σ luminance / texels that carry light (empty sky does not count). */
  private measureExposure(): void {
    const gl = this.gl
    // the finest mip of at most AE_TEXELS texels: fine enough to see a dense core, still a small
    // readback (≈ 300 KB every fifth frame, asynchronous). Chosen by size, not by position in the chain:
    // with fewer mips (a lower quality level) "two steps finer than the smallest" was the 720 × 450
    // mip, and reading and sorting its 324,000 texels took ≈ 45 ms every fifth frame (critic round 3:
    // one frame in ten at ~45 ms in the new-lesson film, Full and Calm)
    const last = aeMip(this.mips)
    const m = this.mips[last]
    if (m === undefined) return
    if (this.aeFence !== null) {
      this.aeAge++
      if (this.aeAge < 4) return
      const st = gl.clientWaitSync(this.aeFence, 0, 0)
      if (st !== gl.ALREADY_SIGNALED && st !== gl.CONDITION_SATISFIED) return
      gl.deleteSync(this.aeFence)
      this.aeFence = null
      const [w, h] = this.aeSize
      // the two work arrays are kept between readbacks (they were ~340 KB of garbage every fifth frame)
      if (this.aeBuf.length !== w * h * 4) {
        this.aeBuf = new Float32Array(w * h * 4)
        this.aeEach = new Float32Array(w * h)
      }
      const buf = this.aeBuf
      gl.bindBuffer(gl.PIXEL_PACK_BUFFER, this.aePbo)
      gl.getBufferSubData(gl.PIXEL_PACK_BUFFER, 0, buf)
      gl.bindBuffer(gl.PIXEL_PACK_BUFFER, null)
      let lum = 0
      let lit = 0
      const each = this.aeEach
      for (let i = 0; i < w * h; i++) {
        const v = 0.2126 * (buf[i * 4] ?? 0) + 0.7152 * (buf[i * 4 + 1] ?? 0) + 0.0722 * (buf[i * 4 + 2] ?? 0)
        each[i] = v
        lum += v
        if (v > 1e-5) lit++
      }
      this.litLuminance = lit > 0 ? lum / lit : 0
      this.meanLuminance = lum / Math.max(1, w * h)
      // the brightest 0.5 % of the mip: where a form is locally dense (D-026: the mean cannot see burn-out)
      each.sort()
      this.peakLuminance = each[Math.min(each.length - 1, Math.floor(each.length * 0.995))] ?? 0
      return
    }
    gl.bindFramebuffer(gl.READ_FRAMEBUFFER, this.mipFbs[last] ?? null)
    gl.bindBuffer(gl.PIXEL_PACK_BUFFER, this.aePbo)
    // the buffer's storage is made once per size and read into again and again. A new `bufferData` per
    // readback left the old storage with the driver: the WebKit GPU process held ≈ 850 of them, 105 MB
    // (docs/RAM.md, breakdown). The fence above guarantees the last readback has been collected.
    if (this.aePboBytes !== m.w * m.h * 16) {
      this.aePboBytes = m.w * m.h * 16
      gl.bufferData(gl.PIXEL_PACK_BUFFER, this.aePboBytes, gl.STREAM_READ)
    }
    gl.readPixels(0, 0, m.w, m.h, gl.RGBA, gl.FLOAT, 0)
    gl.bindBuffer(gl.PIXEL_PACK_BUFFER, null)
    gl.bindFramebuffer(gl.READ_FRAMEBUFFER, null)
    this.aeSize = [m.w, m.h]
    this.aeFence = gl.fenceSync(gl.SYNC_GPU_COMMANDS_COMPLETE, 0)
    this.aeAge = 0
  }

  private fullscreen(): void {
    const gl = this.gl
    gl.bindVertexArray(this.vao)
    gl.drawArrays(gl.TRIANGLES, 0, 3)
  }

  finish(p: PostParams, outW: number, outH: number): void {
    const gl = this.gl
    const hdr = this.hdr
    if (hdr === null) return
    gl.disable(gl.BLEND)
    const useBloom = p.bloom && this.mips.length > 0
    if (useBloom) {
      // down chain
      gl.useProgram(this.down.prog)
      let src: Tex = hdr
      this.bindTrail(this.down, 1)
      this.mips.forEach((m, i) => {
        gl.bindFramebuffer(gl.FRAMEBUFFER, this.mipFbs[i] ?? null)
        gl.viewport(0, 0, m.w, m.h)
        bindTex(gl, 0, src, this.down.u['uSrc'])
        gl.uniform2f(this.down.u['uTexel'] ?? null, 1 / src.w, 1 / src.h)
        // only the first pass takes the trails
        if (i === 1) gl.uniform1f(this.down.u['uTrailGain'] ?? null, 0)
        this.fullscreen()
        src = m
      })
      // up chain, additive onto the next larger mip
      gl.useProgram(this.up.prog)
      gl.enable(gl.BLEND)
      gl.blendFunc(gl.ONE, gl.ONE)
      for (let i = this.mips.length - 1; i > 0; i--) {
        const s = this.mips[i] as Tex
        const d = this.mips[i - 1] as Tex
        gl.bindFramebuffer(gl.FRAMEBUFFER, this.mipFbs[i - 1] ?? null)
        gl.viewport(0, 0, d.w, d.h)
        bindTex(gl, 0, s, this.up.u['uSrc'])
        gl.uniform2f(this.up.u['uTexel'] ?? null, 1 / s.w, 1 / s.h)
        gl.uniform1f(this.up.u['uRadius'] ?? null, p.bloomRadius)
        this.fullscreen()
      }
      gl.disable(gl.BLEND)
      this.measureExposure()
    }
    const dofTex = this.dofTex
    const depthW = this.depthW
    const useDof = p.aperture > 0.01 && dofTex !== null && depthW !== null
    if (useDof) {
      gl.bindFramebuffer(gl.FRAMEBUFFER, this.dofFb)
      gl.viewport(0, 0, dofTex.w, dofTex.h)
      gl.useProgram(this.dof.prog)
      bindTex(gl, 0, hdr, this.dof.u['uHdr'])
      bindTex(gl, 1, depthW, this.dof.u['uDepth'])
      gl.uniform2f(this.dof.u['uTexel'] ?? null, 1 / this.w, 1 / this.h)
      gl.uniform1f(this.dof.u['uAperture'] ?? null, p.aperture)
      gl.uniform1f(this.dof.u['uFocus'] ?? null, p.focus)
      gl.uniform1f(this.dof.u['uMaxCoc'] ?? null, 9 * (this.w / Math.max(1, outW)))
      this.fullscreen()
    }
    gl.bindFramebuffer(gl.FRAMEBUFFER, null)
    gl.viewport(0, 0, outW, outH)
    const c = this.comp
    gl.useProgram(c.prog)
    bindTex(gl, 0, hdr, c.u['uHdr'])
    bindTex(gl, 1, (useBloom ? this.mips[0] : undefined) ?? this.blank, c.u['uBloom'])
    bindTex(gl, 2, useDof ? dofTex : this.blank, c.u['uDof'])
    this.bindTrail(c, 3)
    gl.uniform1f(c.u['uDofOn'] ?? null, useDof ? 1 : 0)
    gl.uniform1f(c.u['uBloomOn'] ?? null, useBloom ? 1 : 0)
    gl.uniform1f(c.u['uBloomIntensity'] ?? null, p.bloomIntensity)
    gl.uniform1f(c.u['uChroma'] ?? null, p.chroma)
    gl.uniform1f(c.u['uGrain'] ?? null, p.grain)
    gl.uniform1f(c.u['uTime'] ?? null, p.time)
    gl.uniform1f(c.u['uExposure'] ?? null, p.exposure)
    gl.uniform2f(c.u['uResolution'] ?? null, outW, outH)
    gl.uniform3fv(c.u['uBg'] ?? null, p.bg)
    gl.uniform1i(c.u['uGlitchCount'] ?? null, p.glitchCount)
    gl.uniform4fv(c.u['uGlitch'] ?? null, p.glitch)
    gl.uniform1f(c.u['uInk'] ?? null, p.ink === true ? 1 : 0)
    gl.uniform4fv(c.u['uCrt'] ?? null, p.crt ?? [0, 0, 0, 0])
    gl.uniform1f(c.u['uTone'] ?? null, p.tone ?? 0)
    this.fullscreen()
    gl.bindVertexArray(null)
  }

  /** Delete everything this object made (the engine is disposed). */
  dispose(): void {
    const gl = this.gl
    this.release()
    gl.deleteTexture(this.blank.tex)
    gl.deleteBuffer(this.aePbo)
    gl.deleteVertexArray(this.vao)
    for (const p of [this.down, this.up, this.comp, this.dof, this.trailFade]) gl.deleteProgram(p.prog)
  }
}

/** Texels the auto exposure reads at most (Q5's 180 × 112 mip of a 2880 × 1800 canvas holds 20,160). */
export const AE_TEXELS = 24_000

/** The mip the auto exposure reads: the finest with at most AE_TEXELS texels, else the smallest. */
export function aeMip(mips: readonly { w: number; h: number }[]): number {
  for (let i = 0; i < mips.length; i++) {
    const m = mips[i]
    if (m !== undefined && m.w * m.h <= AE_TEXELS) return i
  }
  return Math.max(0, mips.length - 1)
}
