// WGSL sources of the WebGPU path (09 §1.2, §1.8): the simulation step as a compute shader with the
// same math as SIM_FS (checked against the CPU reference, test §13.8) and the point sprites.
import { PATH_WGSL } from '../sim/paths'

export const NOISE_WGSL = /* wgsl */ `
fn mod289v3(x: vec3f) -> vec3f { return x - floor(x * (1.0 / 289.0)) * 289.0; }
fn mod289v4(x: vec4f) -> vec4f { return x - floor(x * (1.0 / 289.0)) * 289.0; }
fn permute4(x: vec4f) -> vec4f { return mod289v4(((x * 34.0) + 10.0) * x); }
fn taylorInvSqrt4(r: vec4f) -> vec4f { return 1.79284291400159 - 0.85373472095314 * r; }

// value in w, gradient in xyz (port of the GLSL snoiseGrad)
fn snoiseGrad(v: vec3f) -> vec4f {
  let C = vec2f(1.0 / 6.0, 1.0 / 3.0);
  let D = vec4f(0.0, 0.5, 1.0, 2.0);
  var i = floor(v + dot(v, vec3f(C.y)));
  let x0 = v - i + dot(i, vec3f(C.x));
  let g = step(x0.yzx, x0.xyz);
  let l = 1.0 - g;
  let i1 = min(g.xyz, l.zxy);
  let i2 = max(g.xyz, l.zxy);
  let x1 = x0 - i1 + vec3f(C.x);
  let x2 = x0 - i2 + vec3f(C.y);
  let x3 = x0 - vec3f(D.y);
  i = mod289v3(i);
  let p = permute4(permute4(permute4(i.z + vec4f(0.0, i1.z, i2.z, 1.0)) + i.y + vec4f(0.0, i1.y, i2.y, 1.0)) + i.x + vec4f(0.0, i1.x, i2.x, 1.0));
  let n_ = 0.142857142857;
  let ns = n_ * D.wyz - D.xzx;
  let j = p - 49.0 * floor(p * ns.z * ns.z);
  let x_ = floor(j * ns.z);
  let y_ = floor(j - 7.0 * x_);
  let x = x_ * ns.x + vec4f(ns.y);
  let y = y_ * ns.x + vec4f(ns.y);
  let h = 1.0 - abs(x) - abs(y);
  let b0 = vec4f(x.xy, y.xy);
  let b1 = vec4f(x.zw, y.zw);
  let s0 = floor(b0) * 2.0 + 1.0;
  let s1 = floor(b1) * 2.0 + 1.0;
  let sh = -step(h, vec4f(0.0));
  let a0 = b0.xzyw + s0.xzyw * sh.xxyy;
  let a1 = b1.xzyw + s1.xzyw * sh.zzww;
  var p0 = vec3f(a0.xy, h.x);
  var p1 = vec3f(a0.zw, h.y);
  var p2 = vec3f(a1.xy, h.z);
  var p3 = vec3f(a1.zw, h.w);
  let norm = taylorInvSqrt4(vec4f(dot(p0, p0), dot(p1, p1), dot(p2, p2), dot(p3, p3)));
  p0 *= norm.x; p1 *= norm.y; p2 *= norm.z; p3 *= norm.w;
  let m = max(0.5 - vec4f(dot(x0, x0), dot(x1, x1), dot(x2, x2), dot(x3, x3)), vec4f(0.0));
  let m2 = m * m;
  let m4 = m2 * m2;
  let pdotx = vec4f(dot(p0, x0), dot(p1, x1), dot(p2, x2), dot(p3, x3));
  let temp = m2 * m * pdotx;
  var grad = -8.0 * (temp.x * x0 + temp.y * x1 + temp.z * x2 + temp.w * x3);
  grad += m4.x * p0 + m4.y * p1 + m4.z * p2 + m4.w * p3;
  return vec4f(grad * 105.0, 105.0 * dot(m4, pdotx));
}

fn curlNoise(p: vec3f) -> vec3f {
  let gx = snoiseGrad(p).xyz;
  let gy = snoiseGrad(p + vec3f(31.416, -47.853, 12.793)).xyz;
  let gz = snoiseGrad(p + vec3f(-233.145, -113.408, -185.31)).xyz;
  return vec3f(gz.y - gy.z, gx.z - gz.x, gy.x - gx.y);
}

fn hashU(x0: u32) -> u32 {
  var x = x0;
  x ^= x >> 16u; x *= 0x7feb352du; x ^= x >> 15u; x *= 0x846ca68bu; x ^= x >> 16u;
  return x;
}
fn hash01(x: u32) -> f32 { return f32(hashU(x) & 0x00FFFFFFu) / 16777216.0; }
`

/** Uniform block as 27 vec4: see `packSimUniforms`. */
export const SIM_WGSL = /* wgsl */ `
struct U {
  a: vec4f,       // h, time, morphT0, k
  b: vec4f,       // c, friction, restAmp, restFreq
  c: vec4f,       // restTime, morphAmp, morphFreq, morphTime
  d: vec4f,       // curlSign, mouseRadius, shockCount, springScale
  mouse: vec4f,   // xyz world, w strength
  breath: vec4f,  // centre xyz, w factor
  e: vec4f,       // sway, swaySpeed, count, glow
  g: vec4f,       // omega, bow, flowAmt, flowMode
  md: vec4f,      // mouse view direction xyz, flowSpeed
  fl: vec4f,      // flow centre xyz, flowLen
  fx: vec4f,      // flowShare, paths on, 0, 0
  shocks: array<vec4f, 8>,
  shockParams: array<vec4f, 8>,
};
@group(0) @binding(0) var<storage, read> srcPos: array<vec4f>;
@group(0) @binding(1) var<storage, read> srcVel: array<vec4f>;
@group(0) @binding(2) var<storage, read_write> dstPos: array<vec4f>;
@group(0) @binding(3) var<storage, read_write> dstVel: array<vec4f>;
@group(0) @binding(4) var<storage, read> tA: array<vec4f>;
@group(0) @binding(5) var<storage, read> tB: array<vec4f>;
@group(0) @binding(6) var<storage, read> metaBuf: array<vec4u>;
@group(0) @binding(7) var<uniform> u: U;
@group(0) @binding(8) var<storage, read> flowP: array<vec2f>;
@group(0) @binding(9) var<storage, read> paths: array<vec4f>;
${NOISE_WGSL}
${PATH_WGSL}
const PI = 3.14159265;

// Flow (same as flowDir in SIM_FS)
fn flowDir(at: vec3f, flags: u32, time: f32) -> vec3f {
  let mode = i32(u.g.w);
  if (mode == 1) {
    let d = at.xy - u.fl.xy;
    return normalize(vec3f(-d.y, d.x, 0.0) + vec3f(1e-5, 0.0, 0.0));
  }
  if (mode == 2) { return vec3f(1.0, 0.0, 0.0); }
  if (mode == 4) { return vec3f(0.0, 1.0, 0.0); }
  if (mode == 3) {
    if ((flags & 64u) != 0u) {
      let d = at.xy - vec2f(0.45, -1.05);
      if (abs(d.x) < 0.09) { return vec3f(0.0, 1.0, 0.0); }
      return normalize(vec3f(d, 0.0));
    }
    let d = at - u.fl.xyz;
    let swirl = normalize(vec3f(-d.z, 0.0, d.x) + vec3f(1e-5, 0.0, 0.0));
    let cur = curlNoise(at * 1.4 + vec3f(time * 0.03));
    return normalize(swirl + 0.6 * cur / max(length(cur), 1e-4));
  }
  let cur = curlNoise(at * 1.2 + vec3f(time * 0.04));
  return cur / max(length(cur), 1e-4);
}

fn flowMove(at: vec3f, dir: vec3f, s: f32) -> vec3f {
  if (i32(u.g.w) == 1) {
    let d = at.xy - u.fl.xy;
    let ang = s / max(length(d), 0.05);
    let c = cos(ang);
    let sn = sin(ang);
    return vec3f(u.fl.xy + vec2f(c * d.x - sn * d.y, sn * d.x + c * d.y), at.z);
  }
  return at + dir * s;
}

@compute @workgroup_size(256)
fn main(@builtin(global_invocation_id) gid: vec3u) {
  let i = gid.x;
  if (i >= u32(u.e.z)) { return; }
  var pos = srcPos[i];
  var vel = srcVel[i];
  let m = metaBuf[i];
  let a4 = tA[i];
  let b4 = tB[i];
  let h = u.a.x;
  let time = u.a.y;
  let delay = unpack2x16float(m.z).y;
  let tau = max(0.0, (time - u.a.z) - delay);
  let a = 1.0 - (1.0 + u.g.x * tau) * exp(-u.g.x * tau);
  var anchor = mix(a4.xyz, b4.xyz, a);
  if (a < 0.999 && u.g.y > 0.0) {
    let seed = vec3f(5.3, 1.7, 9.1) + vec3f(hash01(m.x), hash01(m.x ^ 0x9e37u), hash01(m.x ^ 0x85ebu)) * 0.15;
    let l = curlNoise(a4.xyz * 0.9 + seed);
    anchor += u.g.y * l / max(length(l), 1e-4) * sin(PI * a);
  }
  let flags = m.y >> 16u;
  var flowFade = 1.0;
  var ride = 0;
  var rideVel = vec3f(0.0);
  if (u.g.z > 0.0 && b4.w > 0.0 && (flags & 1024u) == 0u && hash01(m.x ^ 0x7a31u) < u.fx.x) {
    // a signal ON its form (same as SIM_FS): along its path, around its group's centre or the ring
    var fp = vec2f(0.0);
    let pathsOn = u.fx.y > 0.5;
    if (pathsOn) { fp = flowP[i]; }
    var mode = i32(u.g.w);
    if (fp.x > 0.5) { mode = 10; } else if (fp.x < -0.5) { mode = 11; }
    let travels = mode >= 10 || mode == 1 || (!pathsOn && (mode == 2 || mode == 4 || (mode == 3 && (flags & 64u) != 0u)));
    if (travels) {
      var W = u.fl.w;
      var L = 0.0;
      let p = u32(abs(fp.x) + 0.5) - 1u;
      let pace = 0.85 + 0.3 * hash01(m.x ^ 0x51edu);
      var spd = pace * u.md.w;
      var ctr = vec3f(0.0);
      var ax = vec3f(0.0, 0.0, 1.0);
      var scl = vec3f(1.0);
      var od = vec3f(0.0);
      var orr = 1.0;
      if (mode == 10) {
        L = paths[p * PATH_N + PATH_N - 1u].w;
        W = min(u.fl.w, L);
      } else if (mode == 11) {
        ctr = paths[p * PATH_N].xyz;
        ax = paths[p * PATH_N + 1u].xyz;
        scl = max(paths[p * PATH_N + 2u].xyz, vec3f(1e-3));
        od = (anchor - ctr) / scl;
        orr = max(length((od - ax * dot(od, ax)) * scl), 0.05);
        W = min(u.fl.w, 1.6 * orr);
        spd *= min(1.0, 2.0 * orr / max(u.fl.w, 1e-3));
      }
      let rate = spd / max(W, 1e-3);
      let ph = hash01(m.x ^ 0x2c1bu);
      let life = fract(ph + time * rate);
      let before = fract(ph + (time - h) * rate);
      var dir: vec3f;
      if (mode == 10) {
        let w0 = clamp(fp.y - 0.5 * W, 0.0, max(0.0, L - W));
        let base = pathAt(p, fp.y).at;
        let now = pathAt(p, w0 + life * W);
        anchor += now.at - base;
        dir = now.dir;
      } else if (mode == 11) {
        let d = od;
        var th = (life - 0.5) * W / orr;
        let sector = paths[p * PATH_N + 3u].xy;
        if (sector.y > 0.0) {
          var rel = atan2(d.y, d.x) - sector.x;
          rel -= 6.2831853 * floor((rel + 3.14159265) / 6.2831853);
          let wa = min(W / orr, 2.0 * sector.y);
          let st = clamp(rel - 0.5 * wa, -sector.y, sector.y - wa);
          th = st + life * wa - rel;
        }
        let cs = cos(th);
        let sn = sin(th);
        let rot = d * cs + cross(ax, d) * sn + ax * dot(ax, d) * (1.0 - cs);
        anchor = ctr + rot * scl;
        dir = normalize(cross(ax, rot) * scl + vec3f(1e-6, 0.0, 0.0));
      } else {
        dir = flowDir(anchor, flags, time);
        anchor = flowMove(anchor, dir, (life - 0.5) * W);
      }
      flowFade = mix(1.0, smoothstep(0.0, 0.08, life) * (1.0 - smoothstep(0.75, 1.0, life)) * 2.2, u.g.z);
      if (a >= 0.999) {
        if (life < before) { ride = 2; } else { ride = 1; }
      }
      rideVel = dir * spd;
    }
  }
  if ((flags & 64u) != 0u) {
    let pivot = vec3f(0.45, -1.05, 0.0);
    let k = clamp((pivot.y - anchor.y) / 0.6, 0.0, 7.0);
    let amp = radians(2.5 + k * 0.7) * u.e.x;
    let t = time * u.e.y;
    let phi = amp * (sin(6.2831853 * t / 7.5 - 0.35 * k) + 0.3 * snoiseGrad(vec3f(t * 0.1 + k, 1.7, 0.0)).w);
    let d = anchor.xy - pivot.xy;
    let c = cos(phi);
    let s = sin(phi);
    anchor = vec3f(pivot.xy + vec2f(c * d.x - s * d.y, s * d.x + c * d.y), anchor.z);
  } else {
    anchor = u.breath.xyz + (anchor - u.breath.xyz) * u.breath.w;
  }
  if (ride == 2) {
    pos = vec4f(anchor, pos.w);
    vel = vec4f(rideVel, vel.w);
  } else if (ride == 1) {
    pos = vec4f(mix(pos.xyz, anchor, 0.6), pos.w);
    vel = vec4f(mix(vel.xyz, rideVel, 0.6), vel.w);
  }
  let springScale = u.d.w;
  var f = -u.a.w * springScale * (pos.xyz - anchor) - u.b.x * sqrt(springScale) * vel.xyz;
  let env = pow(sin(PI * clamp(tau / 0.7, 0.0, 1.0)), 1.5);
  f += u.b.z * curlNoise(pos.xyz * u.b.w + vec3f(time * u.c.x));
  if (env > 0.001) {
    f += u.d.x * u.c.y * env * curlNoise(pos.xyz * u.c.z + vec3f(time * u.c.w));
  }
  if (u.mouse.w != 0.0) {
    let d = (u.mouse.xyz - pos.xyz) - u.md.xyz * dot(u.mouse.xyz - pos.xyz, u.md.xyz);
    let r = length(d);
    let fall = pow(max(0.0, 1.0 - r / u.d.y), 2.0);
    f += u.mouse.w * fall * d / max(r, 1e-3);
  }
  let shockCount = i32(u.d.z);
  for (var s = 0; s < 8; s++) {
    if (s >= shockCount) { break; }
    let sh = u.shocks[s];
    let sp = u.shockParams[s];
    let age = time - sh.w;
    if (age < 0.0 || age > sp.w) { continue; }
    let d = pos.xyz - sh.xyz;
    let r = length(d);
    let front = sp.x * (1.0 - exp(-age / 0.14));
    let band = exp(-pow((r - front) / sp.z, 2.0));
    let fade = 1.0 - age / sp.w;
    f += sp.y * band * fade * d / max(r, 1e-3);
  }
  let v = (vel.xyz + h * f) * exp(-h * u.b.y);
  dstPos[i] = vec4f(pos.xyz + h * v, mix(a4.w, b4.w, a) * (1.0 + u.e.w * sin(PI * a)) * flowFade);
  dstVel[i] = vec4f(v, vel.w * exp(-h * 3.0));
}
`

/** Point sprites, additive into an rgba16float target; same size, colour and twinkle rules as POINTS_VS. */
export const POINTS_WGSL = /* wgsl */ `
struct P {
  viewProj: mat4x4f,
  a: vec4f,   // viewport xy, dpr, baseSize
  b: vec4f,   // stretch, time, alpha0, focal
  c: vec4f,   // twinkle, flash, sizeScale, 0
};
@group(0) @binding(0) var<storage, read> pos: array<vec4f>;
@group(0) @binding(1) var<storage, read> vel: array<vec4f>;
@group(0) @binding(2) var<storage, read> metaBuf: array<vec4u>;
@group(0) @binding(3) var<storage, read> palette: array<vec4f>;
@group(0) @binding(4) var<uniform> pu: P;
${NOISE_WGSL}

struct VOut { @builtin(position) clip: vec4f, @location(0) uv: vec2f, @location(1) color: vec4f };

@vertex
fn vs(@builtin(vertex_index) vi: u32, @builtin(instance_index) ii: u32) -> VOut {
  var o: VOut;
  var corners = array<vec2f, 6>(vec2f(-1, -1), vec2f(1, -1), vec2f(1, 1), vec2f(-1, -1), vec2f(1, 1), vec2f(-1, 1));
  let corner = corners[vi];
  let q = pos[ii];
  let w = vel[ii];
  let m = metaBuf[ii];
  let flags = m.y >> 16u;
  let sd = unpack2x16float(m.z);
  if ((flags & 16u) != 0u || q.w <= 0.001) { o.clip = vec4f(2.0, 2.0, 2.0, 1.0); return o; }
  let viewport = pu.a.xy;
  let clip = pu.viewProj * vec4f(q.xyz, 1.0);
  let clipPrev = pu.viewProj * vec4f(q.xyz - w.xyz * (1.0 / 60.0), 1.0);
  let sv = (clip.xy / clip.w - clipPrev.xy / clipPrev.w) * 0.5 * viewport;
  let speedPx = length(sv);
  let stretch = 1.0 + min(pu.b.x * speedPx / 8.0, 5.0);
  var dir = vec2f(1.0, 0.0);
  if (speedPx > 0.01) { dir = sv / speedPx; }
  let persp = clamp(pu.b.w / max(clip.w, 1e-4), 0.5, 3.0);
  var sizePx = pu.a.w * max(sd.x, 0.05) * persp * pu.c.z;
  var fade = 1.0;
  if (sizePx < 1.2) { fade = (sizePx / 1.2) * (sizePx / 1.2); sizePx = 1.2; }
  sizePx *= pu.a.z * 0.5;
  let offset = dir * corner.x * sizePx * stretch + vec2f(-dir.y, dir.x) * corner.y * sizePx;
  o.clip = clip + vec4f(offset / viewport * 2.0 * clip.w, 0.0, 0.0);
  o.uv = corner;
  let col = palette[m.y & 255u].rgb;
  let time = pu.b.y;
  let h1 = hash01(m.x);
  let h2 = hash01(m.x ^ 0x5bd1e995u);
  var bright = 1.0 + pu.c.x * sin(time * (0.4 + h1) + h2 * 6.2831853);
  let slot = floor(time + h2);
  if (pu.c.y > 0.0 && hash01(m.x ^ (u32(slot) * 2654435761u)) < pu.c.y && fract(time + h2) < 0.2) { bright *= 2.0; }
  bright += w.w;
  o.color = vec4f(col * bright, pu.b.z * q.w * fade) / stretch;
  return o;
}

@fragment
fn fs(i: VOut) -> @location(0) vec4f {
  let d2 = dot(i.uv, i.uv);
  if (d2 > 1.0) { discard; }
  let a = (exp(-d2 * 9.0) + exp(-d2 * 2.2) * 0.18) * i.color.a;
  return vec4f(i.color.rgb * a, a);
}
`

/** HDR → screen: the composite's soft clip (no bloom in the lab path). */
export const BLIT_WGSL = /* wgsl */ `
@group(0) @binding(0) var hdr: texture_2d<f32>;
struct VOut { @builtin(position) clip: vec4f };
@vertex fn vs(@builtin(vertex_index) vi: u32) -> VOut {
  var xy = array<vec2f, 3>(vec2f(-1, -1), vec2f(3, -1), vec2f(-1, 3));
  var o: VOut;
  o.clip = vec4f(xy[vi], 0.0, 1.0);
  return o;
}
@fragment fn fs(i: VOut) -> @location(0) vec4f {
  let c = textureLoad(hdr, vec2i(i.clip.xy), 0).rgb;
  let bg = vec3f(0.027, 0.024, 0.043);
  let x = c;
  let soft = x / (1.0 + x * 0.6);
  return vec4f(bg + soft, 1.0);
}
`
