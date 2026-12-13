// GPU particle simulation, WebGL2 ping-pong path (09 §1.5–1.8).
// State: position (xyz, w = current alpha; twinkle phase comes from hash(oid)) and velocity (xyz, w = brightness impulse) in RGBA32F textures,
// 1024 particles per row. One fragment pass per substep writes both via MRT.
import {
  bindTex,
  framebuffer,
  FULLSCREEN_VS,
  program,
  texBytes,
  texture,
  uploadTexels,
  type Program,
  type Tex,
} from '../gl'
import { NOISE_GLSL } from './noise'
import { PATH_GLSL, PATH_N } from './paths'

export const TEX_W = 1024
export const MAX_PARTICLES = 1024 * 256

/** Spring presets of 09 §1.6 (m = 1, c = 2ζ√k). */
export const SPRINGS = {
  hold: { k: 60, zeta: 0.9 },
  morph: { k: 120, zeta: 0.72 },
  snap: { k: 400, zeta: 0.8 },
  shock: { k: 90, zeta: 0.55 },
  pop: { k: 300, zeta: 0.6 },
  soft: { k: 30, zeta: 1.0 },
} as const
export type SpringName = keyof typeof SPRINGS
export const damping = (s: { k: number; zeta: number }): number => 2 * s.zeta * Math.sqrt(s.k)

const SIM_FS = /* glsl */ `#version 300 es
precision highp float; precision highp int; precision highp usampler2D;
uniform highp sampler2D uPos, uVel, uTA, uTB;
uniform highp usampler2D uMeta;
uniform float uH, uTime, uMorphT0, uK, uC, uFriction;
uniform float uRestAmp, uRestFreq, uRestTime, uMorphAmp, uMorphFreq, uMorphTime, uCurlSign;
uniform vec4 uMouse;            // xyz world, w = strength (+ attract, - repel)
uniform float uMouseRadius;
uniform vec3 uMouseDir;         // view direction: the magnet acts on a cylinder along the ray (09 §9.6)
uniform int uShockCount;
uniform vec4 uShocks[8];        // xyz centre, w = start time
uniform vec4 uShockParams[8];   // x final radius R, y push, z band width, w duration (09 §9.5)
uniform float uSpringScale;     // boot: springs ramp 0 -> 1 after the burst (09 §9.1)
uniform float uBreath;          // crown scale factor (Anatomy breathing), 1 = off
uniform vec3 uBreathCenter;
uniform float uSway;            // pendulum amplitude scale of cord and branches (Full 1, Calm 0.4, Off 0)
uniform float uSwaySpeed;       // MOTION → Speed
uniform float uOmega;           // morph anchor rate (Full 9/s, Calm 6/s: 900 ms, 09 §8.5)
uniform float uBow;             // swarm bow of the flight path (Full 0.06, Calm 0)
uniform float uGlow;            // light in flight: alpha × (1 + uGlow · sin πa) mid-morph (critic 5A item 10)
uniform float uFlowAmt;         // Flow (VIEW → MOTION): 0 off, up to 1 strong; Calm scales it, Off is 0
uniform float uFlowLen;         // how far a point travels along the flow before it fades and starts again
uniform float uFlowSpeed;       // world units per second along the flow
uniform float uFlowShare;       // the share of points that travel (the rest hold the form)
uniform int uFlowMode;          // 0 currents (curl), 1 around the centre, 2 along x, 3 anatomy, 4 up y
uniform vec3 uFlowCenter;       // the form's centre (its home view's target)
uniform highp sampler2D uFlowP; // per particle: x = flow path + 1 (0 = none), y = arc length of its place
uniform highp sampler2D uPaths; // the form's flow paths (paths.ts), PATH_N texels per row
uniform int uPathsOn;           // 1 while the form has paths
layout(location = 0) out vec4 oPos;
layout(location = 1) out vec4 oVel;
${NOISE_GLSL}
${PATH_GLSL}
const float PI = 3.14159265;

vec3 anchorOf(vec4 tA, vec4 tB, uint oid, float delay, out float tau, out float aOut) {
  tau = max(0.0, (uTime - uMorphT0) - delay);
  float a = 1.0 - (1.0 + uOmega * tau) * exp(-uOmega * tau);    // 09 §3.4
  aOut = a;
  vec3 anchor = mix(tA.xyz, tB.xyz, a);
  if (a < 0.999 && uBow > 0.0) {
    // a shared field with only a little per-particle jitter: neighbours bend together into visible swarms
    // (a fully random seed per particle scattered them into fog; critic round 3)
    vec3 seed = vec3(5.3, 1.7, 9.1) + vec3(hash01(oid), hash01(oid ^ 0x9e37u), hash01(oid ^ 0x85ebu)) * 0.15;
    vec3 l = curlNoise(tA.xyz * 0.9 + seed);
    anchor += uBow * l / max(length(l), 1e-4) * sin(PI * a);
  }
  return anchor;
}

// Flow (09 §1.6, F_signature): the direction a point travels along its form. Rings turn about the
// centre, time bands run along x, columns rise, the spinal cord carries points up and the nerves out,
// the crown swirls; every other form drifts in curl-noise currents (neighbours move together).
vec3 flowDir(vec3 at, uint flags) {
  if (uFlowMode == 1) {
    vec2 d = at.xy - uFlowCenter.xy;
    return normalize(vec3(-d.y, d.x, 0.0) + vec3(1e-5, 0.0, 0.0));
  }
  if (uFlowMode == 2) return vec3(1.0, 0.0, 0.0);
  if (uFlowMode == 4) return vec3(0.0, 1.0, 0.0);
  if (uFlowMode == 3) {
    if ((flags & 64u) != 0u) {
      const vec3 pivot = vec3(0.45, -1.05, 0.0);
      vec2 d = at.xy - pivot.xy;
      // the cord: straight up into the brain stem; the nerve branches: out from the junction
      if (abs(d.x) < 0.09) return vec3(0.0, 1.0, 0.0);
      return normalize(vec3(d, 0.0));
    }
    vec3 d = at - uFlowCenter;
    vec3 swirl = normalize(vec3(-d.z, 0.0, d.x) + vec3(1e-5, 0.0, 0.0));
    vec3 cur = curlNoise(at * 1.4 + vec3(uTime * 0.03));
    return normalize(swirl + 0.6 * cur / max(length(cur), 1e-4));
  }
  vec3 cur = curlNoise(at * 1.2 + vec3(uTime * 0.04));
  return cur / max(length(cur), 1e-4);
}

// a point moved s along the flow from at: rings turn about the centre (an arc, so the point stays on
// its ring); every other direction is a short straight step
vec3 flowMove(vec3 at, vec3 dir, float s) {
  if (uFlowMode == 1) {
    vec2 d = at.xy - uFlowCenter.xy;
    float ang = s / max(length(d), 0.05);
    float c = cos(ang), sn = sin(ang);
    return vec3(uFlowCenter.xy + vec2(c * d.x - sn * d.y, sn * d.x + c * d.y), at.z);
  }
  return at + dir * s;
}

void main() {
  ivec2 c = ivec2(gl_FragCoord.xy);
  vec4 pos = texelFetch(uPos, c, 0);
  vec4 vel = texelFetch(uVel, c, 0);
  uvec4 m = texelFetch(uMeta, c, 0);
  vec4 tA = texelFetch(uTA, c, 0);
  vec4 tB = texelFetch(uTB, c, 0);
  float delay = unpackHalf2x16(m.z).y;
  float tau;
  float a;
  vec3 anchor = anchorOf(tA, tB, m.x, delay, tau, a);
  uint flags = m.y >> 16;
  // Flow: a few signals travel on the form, each on its own phase and pace; the rest hold it
  float flowFade = 1.0;
  int ride = 0;
  vec3 rideVel = vec3(0.0);
  if (uFlowAmt > 0.0 && tB.w > 0.0 && (flags & 1024u) == 0u && hash01(m.x ^ 0x7a31u) < uFlowShare) {
    // a tracer (a few percent of the points): a signal that travels ON its form — along its path (the
    // cord up into the brainstem, each nerve out to a tip, the cortex's contour, a band along time, a
    // column upwards), around its group's centre (a sphere, a cluster, a shell) or around the ring —
    // lit like a comet, and starts again where its way began. Every other point holds the form (D-115).
    vec2 fp = uPathsOn == 1 ? texelFetch(uFlowP, c, 0).xy : vec2(0.0);
    int mode = fp.x > 0.5 ? 10 : fp.x < -0.5 ? 11 : uFlowMode;
    // without paths (the engine lab) the old directions; a form that has none holds still
    bool travels = mode >= 10 || mode == 1 || (uPathsOn == 0 && (mode == 2 || mode == 4 || (mode == 3 && (flags & 64u) != 0u)));
    if (travels) {
      float W = uFlowLen;
      float L = 0.0;
      int p = int(abs(fp.x) + 0.5) - 1;
      float pace = 0.85 + 0.3 * hash01(m.x ^ 0x51edu);
      float spd = pace * uFlowSpeed;
      vec3 ctr, ax, scl, od;
      float orr = 1.0;
      if (mode == 10) {
        L = texelFetch(uPaths, ivec2(PATH_N - 1, p), 0).w;
        W = min(uFlowLen, L);
      } else if (mode == 11) {
        ctr = texelFetch(uPaths, ivec2(0, p), 0).xyz;
        ax = texelFetch(uPaths, ivec2(1, p), 0).xyz;
        scl = max(texelFetch(uPaths, ivec2(2, p), 0).xyz, vec3(1e-3));
        od = (anchor - ctr) / scl;
        orr = max(length((od - ax * dot(od, ax)) * scl), 0.05);
        // a small group turns calmly: at most a quarter turn per comet, at most 1 rad/s at the same pace
        W = min(uFlowLen, 1.6 * orr);
        spd *= min(1.0, 2.0 * orr / max(uFlowLen, 1e-3));
      }
      float rate = spd / max(W, 1e-3);
      float ph = hash01(m.x ^ 0x2c1bu);
      float life = fract(ph + uTime * rate);
      float before = fract(ph + (uTime - uH) * rate);
      vec3 dir;
      if (mode == 10) {
        // a window of the path that holds the point's place; the point moves by the path's displacement
        float w0 = clamp(fp.y - 0.5 * W, 0.0, max(0.0, L - W));
        vec3 d0;
        vec3 base = pathAt(p, fp.y, d0);
        anchor += pathAt(p, w0 + life * W, dir) - base;
      } else if (mode == 11) {
        // around its group's centre, about the group's axis, on its own ellipsoid shell (the group's
        // extent: a sphere, a cluster, the cortex), so it never leaves the form's silhouette
        vec3 d = od;
        float th = (life - 0.5) * W / orr;
        vec2 sector = texelFetch(uPaths, ivec2(3, p), 0).xy;
        if (sector.y > 0.0) {
          // a ring's sector (Wheel, Chord, Clock): the signal stays inside its own group's arc
          float rel = atan(d.y, d.x) - sector.x;
          rel -= 6.2831853 * floor((rel + 3.14159265) / 6.2831853);
          float wa = min(W / orr, 2.0 * sector.y);
          float st = clamp(rel - 0.5 * wa, -sector.y, sector.y - wa);
          th = st + life * wa - rel;
        }
        float cs = cos(th), sn = sin(th);
        vec3 rot = d * cs + cross(ax, d) * sn + ax * dot(ax, d) * (1.0 - cs);
        anchor = ctr + rot * scl;
        dir = normalize(cross(ax, rot) * scl + vec3(1e-6, 0.0, 0.0));
      } else {
        dir = flowDir(anchor, flags);
        anchor = flowMove(anchor, dir, (life - 0.5) * W);
      }
      // thin and bright: the signal is lit up to 2.2× while it runs, and fades in and out at its ends
      flowFade = mix(1.0, smoothstep(0.0, 0.08, life) * (1.0 - smoothstep(0.75, 1.0, life)) * 2.2, uFlowAmt);
      ride = a >= 0.999 ? (life < before ? 2 : 1) : 0;
      rideVel = dir * spd;
    }
  }

  // the sway and the breathing act on the moved anchor, so a signal follows its branch as it swings
  if ((flags & 64u) != 0u) {
    // cord and nerve branches swing about the brain stem like a tentacle (09 §5.1.5): amplitude grows
    // from 2.5° at the top to 6° at the tip, a phase lag of 0.35 per segment sends a wave down
    const vec3 pivot = vec3(0.45, -1.05, 0.0);
    float k = clamp((pivot.y - anchor.y) / 0.6, 0.0, 7.0);
    float amp = radians(2.5 + k * 0.7) * uSway;
    float t = uTime * uSwaySpeed;
    float phi = amp * (sin(6.2831853 * t / 7.5 - 0.35 * k) + 0.3 * snoiseGrad(vec3(t * 0.1 + k, 1.7, 0.0)).w);
    vec2 d = anchor.xy - pivot.xy;
    float c = cos(phi), s = sin(phi);
    anchor.xy = pivot.xy + vec2(c * d.x - s * d.y, s * d.x + c * d.y);
  } else {
    // breathing of the crown: scale about its centre
    anchor = uBreathCenter + (anchor - uBreathCenter) * uBreath;
  }


  // the new start: on a settled form the signal is placed there at once with the flow's speed (no
  // flight back through the picture); else it rides its anchor closely (on the spring alone it lagged
  // a third of a second behind and cut every bend of a branch); in a morph the spring carries it
  if (ride == 2) {
    pos.xyz = anchor;
    vel.xyz = rideVel;
  } else if (ride == 1) {
    pos.xyz = mix(pos.xyz, anchor, 0.6);
    vel.xyz = mix(vel.xyz, rideVel, 0.6);
  }

  vec3 f = -uK * uSpringScale * (pos.xyz - anchor) - uC * sqrt(uSpringScale) * vel.xyz;
  // ambient life plus the morph flow with its envelope (09 §1.7, §3.4)
  float env = pow(sin(PI * clamp(tau / 0.7, 0.0, 1.0)), 1.5);
  f += uRestAmp * curlNoise(pos.xyz * uRestFreq + vec3(uTime * uRestTime));
  if (env > 0.001) {
    f += uCurlSign * uMorphAmp * env * curlNoise(pos.xyz * uMorphFreq + vec3(uTime * uMorphTime));
  }
  // mouse magnetism (09 §9.6)
  if (uMouse.w != 0.0) {
    vec3 d = uMouse.xyz - pos.xyz;
    d -= uMouseDir * dot(d, uMouseDir);
    float r = length(d);
    // (1 - d/R)^2 inside the radius (09 §9.6); negative strength repels
    float fall = pow(max(0.0, 1.0 - r / uMouseRadius), 2.0);
    f += uMouse.w * fall * d / max(r, 1e-3);
  }
  // shock waves (09 §9.5): a ring that pushes outward as it passes
  for (int s = 0; s < 8; s++) {
    if (s >= uShockCount) break;
    vec4 sh = uShocks[s];
    vec4 sp = uShockParams[s];
    float age = uTime - sh.w;
    if (age < 0.0 || age > sp.w) continue;
    vec3 d = pos.xyz - sh.xyz;
    float r = length(d);
    float front = sp.x * (1.0 - exp(-age / 0.14));   // r(t) = R (1 - e^{-t/140 ms})
    float band = exp(-pow((r - front) / sp.z, 2.0));
    float fade = 1.0 - age / sp.w;
    f += sp.y * band * fade * d / max(r, 1e-3);
  }
  vec3 v = (vel.xyz + uH * f) * exp(-uH * uFriction);
  // w carries the current alpha, so a redirect (copy pos -> targetA) keeps the fade state
  // a particle in flight carries a little more light, so a spread swarm never reads as a dim haze
  oPos = vec4(pos.xyz + uH * v, mix(tA.w, tB.w, a) * (1.0 + uGlow * sin(PI * a)) * flowFade);
  oVel = vec4(v, vel.w * exp(-uH * 3.0));
}`

export interface SimUniforms {
  time: number
  morphT0: number
  k: number
  c: number
  friction: number
  restAmp: number
  restFreq: number
  restTime: number
  morphAmp: number
  morphFreq: number
  morphTime: number
  curlSign: number
  mouse: [number, number, number, number]
  mouseRadius: number
  shocks: Float32Array // 8 × vec4
  shockParams: Float32Array // 8 × vec4
  shockCount: number
  breath: number
  breathCenter: [number, number, number]
  sway: number
  swaySpeed: number
  springScale: number
  omega: number
  bow: number
  /** light in flight (0 = none): alpha × (1 + glow · sin πa) while a particle morphs */
  glow: number
  /** unit view direction (zero: spherical magnet) */
  mouseDir: [number, number, number]
  /** Flow strength 0–1 (absent or 0 = none), travel length and speed in world units, mode (see
   *  `flowDir`), form centre */
  flowAmt?: number
  flowLen?: number
  flowSpeed?: number
  flowMode?: number
  flowCenter?: [number, number, number]
  /** share of the points that travel (0–1) */
  flowShare?: number
  /** WebGPU and CPU reference: the form's flow paths apply (the WebGL2 path keeps this on the Sim) */
  pathsOn?: boolean
}

const ZERO4 = new Float32Array(4)

export class Sim {
  readonly rows: number
  readonly capacity: number
  pos: [Tex, Tex]
  vel: [Tex, Tex]
  targetA: Tex
  targetB: Tex
  meta: Tex
  /** per particle: flow path + 1 and arc length (paths.ts); made on the first form with paths */
  flowP: Tex | null = null
  /** the form's flow paths, PATH_N texels per row */
  paths: Tex | null = null
  /** whether the current form has paths (the shader reads them only then) */
  pathsOn = false
  private tailP = new Float32Array(TEX_W * 2)
  /** 1 × 1 stand-in bound while the form has no paths (never read then) */
  private noPaths: Tex
  private fbs: [WebGLFramebuffer, WebGLFramebuffer]
  private prog: Program
  private cur = 0
  readonly vao: WebGLVertexArrayObject

  constructor(
    private gl: WebGL2RenderingContext,
    capacity: number,
  ) {
    this.rows = Math.max(1, Math.ceil(Math.min(capacity, MAX_PARTICLES) / TEX_W))
    this.capacity = this.rows * TEX_W
    const mk = (): Tex => texture(gl, TEX_W, this.rows, 'rgba32f')
    this.pos = [mk(), mk()]
    this.vel = [mk(), mk()]
    this.targetA = mk()
    this.targetB = mk()
    this.meta = texture(gl, TEX_W, this.rows, 'rgba32ui')
    this.fbs = [framebuffer(gl, [this.pos[0], this.vel[0]]), framebuffer(gl, [this.pos[1], this.vel[1]])]
    this.prog = program(gl, FULLSCREEN_VS, SIM_FS, 'sim')
    this.noPaths = texture(gl, 1, 1, 'rgba32f')
    this.vao = gl.createVertexArray()
  }

  get posTex(): Tex {
    return this.pos[this.cur] as Tex
  }
  get velTex(): Tex {
    return this.vel[this.cur] as Tex
  }

  /** one zero-padded row for the last, partial row of an upload (no padded copy of the whole array) */
  private tailF = new Float32Array(TEX_W * 4)
  private tailU = new Uint32Array(TEX_W * 4)

  /** GPU bytes of the particle state (spec 20: counted, see `Engine.memory`). */
  bytes(): number {
    const own = [...this.pos, ...this.vel, this.targetA, this.targetB, this.meta]
    if (this.flowP !== null) own.push(this.flowP)
    if (this.paths !== null) own.push(this.paths)
    return own.reduce((a, t) => a + texBytes(t), 0)
  }

  /** Write initial state (positions and velocities, 4 floats per particle); `vel` null = at rest. */
  writeState(pos: Float32Array, vel: Float32Array | null): void {
    const gl = this.gl
    for (const i of [0, 1]) {
      uploadTexels(gl, this.pos[i] as Tex, pos, pos.length / 4, 4, this.tailF)
      if (vel !== null) uploadTexels(gl, this.vel[i] as Tex, vel, vel.length / 4, 4, this.tailF)
      else {
        // zero velocities without a zero-filled array of the whole state
        gl.bindFramebuffer(gl.FRAMEBUFFER, this.fbs[i] as WebGLFramebuffer)
        gl.clearBufferfv(gl.COLOR, 1, ZERO4)
      }
    }
    if (vel === null) gl.bindFramebuffer(gl.FRAMEBUFFER, null)
  }

  writeTargets(which: 'A' | 'B', data: Float32Array): void {
    uploadTexels(this.gl, which === 'A' ? this.targetA : this.targetB, data, data.length / 4, 4, this.tailF)
  }

  writeMeta(data: Uint32Array): void {
    uploadTexels(this.gl, this.meta, data, data.length / 4, 4, this.tailU)
  }

  /** The form's flow paths (paths.ts): per particle (path + 1, arc length), and the paths themselves;
   *  null = the form has none (the shader skips them). The textures are made on the first use. */
  writePaths(flowP: Float32Array | null, paths: Float32Array | null): void {
    const gl = this.gl
    if (flowP === null || paths === null || paths.length < PATH_N * 4) {
      this.pathsOn = false
      return
    }
    this.flowP ??= texture(gl, TEX_W, this.rows, 'rg32f')
    const all = new Float32Array(TEX_W * this.rows * 2)
    all.set(flowP.subarray(0, Math.min(flowP.length, all.length)))
    uploadTexels(gl, this.flowP, all, TEX_W * this.rows, 2, this.tailP)
    const rows = Math.floor(paths.length / (PATH_N * 4))
    if (this.paths === null || this.paths.h < rows) {
      if (this.paths !== null) gl.deleteTexture(this.paths.tex)
      this.paths = texture(gl, PATH_N, rows, 'rgba32f')
    }
    uploadTexels(
      gl,
      this.paths,
      paths.subarray(0, rows * PATH_N * 4),
      rows * PATH_N,
      4,
      new Float32Array(PATH_N * 4),
    )
    this.pathsOn = true
  }

  /** Delete everything this object made (the engine is disposed). */
  dispose(): void {
    const gl = this.gl
    for (const t of [...this.pos, ...this.vel, this.targetA, this.targetB, this.meta]) gl.deleteTexture(t.tex)
    if (this.flowP !== null) gl.deleteTexture(this.flowP.tex)
    if (this.paths !== null) gl.deleteTexture(this.paths.tex)
    gl.deleteTexture(this.noPaths.tex)
    for (const f of this.fbs) gl.deleteFramebuffer(f)
    gl.deleteProgram(this.prog.prog)
    gl.deleteVertexArray(this.vao)
  }

  /** Copy the current positions into targetA (redirect of a running morph, 09 §3.6). */
  positionsToTargetA(): void {
    const gl = this.gl
    const read = this.fbs[this.cur] as WebGLFramebuffer
    gl.bindFramebuffer(gl.READ_FRAMEBUFFER, read)
    gl.readBuffer(gl.COLOR_ATTACHMENT0)
    gl.bindTexture(gl.TEXTURE_2D, this.targetA.tex)
    gl.copyTexSubImage2D(gl.TEXTURE_2D, 0, 0, 0, 0, 0, TEX_W, this.rows)
    gl.bindFramebuffer(gl.READ_FRAMEBUFFER, null)
  }

  /** Read the current state back (tests only: synchronous readPixels). */
  readState(): { pos: Float32Array; vel: Float32Array } {
    const gl = this.gl
    const out = (att: number): Float32Array => {
      const buf = new Float32Array(TEX_W * this.rows * 4)
      gl.bindFramebuffer(gl.READ_FRAMEBUFFER, this.fbs[this.cur] as WebGLFramebuffer)
      gl.readBuffer(gl.COLOR_ATTACHMENT0 + att)
      gl.readPixels(0, 0, TEX_W, this.rows, gl.RGBA, gl.FLOAT, buf)
      gl.bindFramebuffer(gl.READ_FRAMEBUFFER, null)
      return buf
    }
    return { pos: out(0), vel: out(1) }
  }

  step(h: number, u: SimUniforms, activeRows: number): void {
    const gl = this.gl
    const p = this.prog
    const next = 1 - this.cur
    gl.bindFramebuffer(gl.FRAMEBUFFER, this.fbs[next] as WebGLFramebuffer)
    gl.viewport(0, 0, TEX_W, Math.max(1, Math.min(activeRows, this.rows)))
    gl.disable(gl.BLEND)
    gl.useProgram(p.prog)
    bindTex(gl, 0, this.pos[this.cur] as Tex, p.u['uPos'])
    bindTex(gl, 1, this.vel[this.cur] as Tex, p.u['uVel'])
    bindTex(gl, 2, this.targetA, p.u['uTA'])
    bindTex(gl, 3, this.targetB, p.u['uTB'])
    bindTex(gl, 4, this.meta, p.u['uMeta'])
    const pathsOn = this.pathsOn && this.flowP !== null && this.paths !== null
    gl.activeTexture(gl.TEXTURE5)
    gl.bindTexture(gl.TEXTURE_2D, (pathsOn ? this.flowP : null)?.tex ?? this.noPaths.tex)
    gl.uniform1i(p.u['uFlowP'] ?? null, 5)
    gl.activeTexture(gl.TEXTURE6)
    gl.bindTexture(gl.TEXTURE_2D, (pathsOn ? this.paths : null)?.tex ?? this.noPaths.tex)
    gl.uniform1i(p.u['uPaths'] ?? null, 6)
    gl.uniform1i(p.u['uPathsOn'] ?? null, pathsOn ? 1 : 0)
    gl.uniform1f(p.u['uH'] ?? null, h)
    gl.uniform1f(p.u['uTime'] ?? null, u.time)
    gl.uniform1f(p.u['uMorphT0'] ?? null, u.morphT0)
    gl.uniform1f(p.u['uK'] ?? null, u.k)
    gl.uniform1f(p.u['uC'] ?? null, u.c)
    gl.uniform1f(p.u['uFriction'] ?? null, u.friction)
    gl.uniform1f(p.u['uRestAmp'] ?? null, u.restAmp)
    gl.uniform1f(p.u['uRestFreq'] ?? null, u.restFreq)
    gl.uniform1f(p.u['uRestTime'] ?? null, u.restTime)
    gl.uniform1f(p.u['uMorphAmp'] ?? null, u.morphAmp)
    gl.uniform1f(p.u['uMorphFreq'] ?? null, u.morphFreq)
    gl.uniform1f(p.u['uMorphTime'] ?? null, u.morphTime)
    gl.uniform1f(p.u['uCurlSign'] ?? null, u.curlSign)
    gl.uniform4fv(p.u['uMouse'] ?? null, u.mouse)
    gl.uniform1f(p.u['uMouseRadius'] ?? null, u.mouseRadius)
    gl.uniform1i(p.u['uShockCount'] ?? null, u.shockCount)
    gl.uniform4fv(p.u['uShocks'] ?? null, u.shocks)
    gl.uniform4fv(p.u['uShockParams'] ?? null, u.shockParams)
    gl.uniform1f(p.u['uBreath'] ?? null, u.breath)
    gl.uniform3fv(p.u['uBreathCenter'] ?? null, u.breathCenter)
    gl.uniform1f(p.u['uSway'] ?? null, u.sway)
    gl.uniform1f(p.u['uSpringScale'] ?? null, u.springScale)
    gl.uniform1f(p.u['uSwaySpeed'] ?? null, u.swaySpeed)
    gl.uniform1f(p.u['uOmega'] ?? null, u.omega)
    gl.uniform1f(p.u['uBow'] ?? null, u.bow)
    gl.uniform1f(p.u['uGlow'] ?? null, u.glow)
    gl.uniform3fv(p.u['uMouseDir'] ?? null, u.mouseDir)
    gl.uniform1f(p.u['uFlowAmt'] ?? null, u.flowAmt ?? 0)
    gl.uniform1f(p.u['uFlowLen'] ?? null, u.flowLen ?? 0)
    gl.uniform1f(p.u['uFlowSpeed'] ?? null, u.flowSpeed ?? 0)
    gl.uniform1i(p.u['uFlowMode'] ?? null, u.flowMode ?? 0)
    gl.uniform1f(p.u['uFlowShare'] ?? null, u.flowShare ?? 0)
    gl.uniform3fv(p.u['uFlowCenter'] ?? null, u.flowCenter ?? [0, 0, 0])
    gl.bindVertexArray(this.vao)
    gl.drawArrays(gl.TRIANGLES, 0, 3)
    gl.bindFramebuffer(gl.FRAMEBUFFER, null)
    this.cur = next
  }
}
