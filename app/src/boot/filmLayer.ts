// The start film's layer (spec 21 §6): code characters, the nodes where paths meet, the fibres between
// the brain's hubs and the impulses hopping along them, sparks, the welcome and its side streams — all
// instances of one buffer, drawn with one instanced call into the engine's HDR scene (additive, like the
// points; bloom and grain apply) and one more onto the finished picture for the welcome lettering,
// which must stay crisp (no bloom). The
// vertex shader evaluates each character's Catmull-Rom path from a texture of control points and finds
// its place, size and turn on screen itself; there is no CPU loop per character per frame. Glyphs come
// from a signed distance field atlas (scripts/build_glyphs.mjs). Everything here is released after act E
// (`dispose`), and `bytes()` says what it holds until then (spec 20).
import type { SceneFrame } from '../canvas/engine/Engine'
import { program, type Program } from '../canvas/engine/gl'
import { STRIDE, type BrainPaths, type GlyphMeta, type Instances, type PathPlan } from './filmPlan'

const VS = /* glsl */ `#version 300 es
precision highp float; precision highp int;
layout(location = 0) in vec4 aA;
layout(location = 1) in vec4 aB;
layout(location = 2) in vec4 aC;
uniform highp sampler2D uPaths;   // 2 texels per control point: position, normal (1024 wide)
uniform highp sampler2D uInfo;    // 2 texels per path: (first, count, spacing, advance), (start, speed, flags, length)
uniform mat4 uViewProj;
uniform vec3 uEye, uCamRight, uCenter;
uniform vec2 uViewport;           // device px
uniform float uDpr, uTime, uRadius, uNear, uGlow, uMode;
uniform vec2 uCollapse;           // act B: when the characters start to turn into nodes, over how long (outside in)
uniform vec4 uPanel;              // the sign-in window, CSS px
uniform vec3 uSparkFade;          // when the landed sparks fade, the alpha they keep, over how long
uniform vec4 uWelcome;            // text origin x, anchor y, size (CSS px), act D start (nominal s)
uniform vec4 uCursor;             // characters, seconds per character, goes out at, (unused)
uniform float uWelcomeA, uImpulseA, uLayerA, uLoading, uFibreA, uHubA;
uniform float uPass;              // 0: into the HDR scene (bloom applies); 1: onto the finished picture (crisp)
uniform vec4 uBreath;             // the crown's breathing centre and scale (node lights sit on the nodes)
uniform float uSparkLine;         // brightness of a landed wordmark spark
uniform float uLineStrong;        // the real window frame's brightness (--line-strong): the pen draws it
uniform vec4 uWord;               // the wordmark's box above the window, CSS px (sparks build it)
uniform vec4 uAtlasInfo;          // columns, cells, cell width and height in uv
uniform float uScr[11];           // glyphs of the scramble's code characters
uniform vec3 uText, uText3;
out vec2 vUv;
out vec2 vLocal;
flat out vec3 vMask;
out vec4 vColor;
out float vDot;

const float PI = 3.14159265;
vec2 CORNER;

vec4 fetchP(float idx, int k) {
  int i = int(idx) * 2 + k;
  return texelFetch(uPaths, ivec2(i & 1023, i >> 10), 0);
}
void curve(vec4 i0, float u, out vec3 pos, out vec3 tang, out vec3 nrm) {
  float cnt = i0.y;
  float f = clamp(u, 0.0, cnt - 1.0001);
  float i = floor(f);
  float t = f - i;
  vec3 p0 = fetchP(i0.x + max(i - 1.0, 0.0), 0).xyz;
  vec3 p1 = fetchP(i0.x + i, 0).xyz;
  vec3 p2 = fetchP(i0.x + min(i + 1.0, cnt - 1.0), 0).xyz;
  vec3 p3 = fetchP(i0.x + min(i + 2.0, cnt - 1.0), 0).xyz;
  vec3 b = -p0 + p2;
  vec3 c = 2.0 * p0 - 5.0 * p1 + 4.0 * p2 - p3;
  vec3 d = -p0 + 3.0 * p1 - 3.0 * p2 + p3;
  pos = 0.5 * (2.0 * p1 + b * t + c * t * t + d * t * t * t);
  tang = 0.5 * (b + 2.0 * c * t + 3.0 * d * t * t);
  nrm = mix(fetchP(i0.x + i, 1).xyz, fetchP(i0.x + min(i + 1.0, cnt - 1.0), 1).xyz, t);
}
vec2 toPx(vec4 clip) { return clip.xy / clip.w * 0.5 * uViewport; }
vec2 cssPx(vec2 c) { return vec2(c.x * uDpr - 0.5 * uViewport.x, 0.5 * uViewport.y - c.y * uDpr); }
float hash(float x) { return fract(sin(x * 12.9898 + 4.1414) * 43758.5453); }
void cull() { gl_Position = vec4(2.0, 2.0, 2.0, 1.0); vColor = vec4(0.0); }

// how much of a path point shows: the near hemisphere faces the camera, the far one stays faint
float facing(vec3 pos, vec3 nrm, float flags) {
  float vis = 1.0;
  if (dot(nrm, nrm) > 0.01) vis = smoothstep(-0.25, 0.35, dot(normalize(nrm), normalize(uEye - pos)));
  int side = (int(flags) >> 1) & 3;
  if ((side == 1 && uNear < 0.0) || (side == 2 && uNear > 0.0)) vis *= 0.2;
  return vis;
}

// a glyph quad around an anchor (px), turned to dir, size em (px); col: 0 glyph … 1 a dot of size dot
void glyphQuad(vec2 anchor, vec2 dir, float em, float g, float col, float dotPx) {
  vec2 perp = vec2(-dir.y, dir.x);
  float w = mix(0.9 * em, dotPx, col);
  float y0 = mix(-0.75 * em, -0.5 * dotPx, col);
  float y1 = mix(0.85 * em, 0.5 * dotPx, col);
  vec2 px = anchor + dir * (CORNER.x - 0.5) * w + perp * mix(y0, y1, CORNER.y);
  gl_Position = vec4(px / (0.5 * uViewport), 0.0, 1.0);
  float cell = mod(g, uAtlasInfo.y);
  float ch = floor(g / uAtlasInfo.y);
  float col0 = mod(cell, uAtlasInfo.x);
  float row = floor(cell / uAtlasInfo.x);
  vUv = vec2((col0 + CORNER.x) * uAtlasInfo.z, (row + 1.0 - CORNER.y) * uAtlasInfo.w);
  vMask = vec3(ch < 0.5 ? 1.0 : 0.0, ch > 0.5 && ch < 1.5 ? 1.0 : 0.0, ch > 1.5 ? 1.0 : 0.0);
  vLocal = CORNER * 2.0 - 1.0;
  vDot = col;
}
void dotQuad(vec2 c, vec2 dir, float len, float wid, float kind) {
  vec2 perp = vec2(-dir.y, dir.x);
  vec2 px = c + dir * (CORNER.x - 0.5) * len + perp * (CORNER.y - 0.5) * wid;
  gl_Position = vec4(px / (0.5 * uViewport), 0.0, 1.0);
  vLocal = CORNER * 2.0 - 1.0;
  vUv = vec2(0.0);
  vMask = vec3(0.0);
  vDot = kind;
}
// act B: characters and nodes turn into the template's nodes from the outside in, released over
// 0–350 ms by their distance from the centre (0 … 1 over 0.42 s each)
float collapse(vec3 pos, float jit) {
  float r = clamp(length(pos - uCenter) / uRadius, 0.0, 1.0);
  float tc = uCollapse.x + uCollapse.y * (1.0 - r) + jit * 0.04;
  return clamp((uTime - tc) / 0.42, 0.0, 1.0);
}
// the morph's spring (critically damped): fast off the mark, settling onto its goal, 0 … 1
float spring(float x) {
  float t = clamp(x, 0.0, 1.0);
  return (1.0 - (1.0 + 5.0 * t) * exp(-5.0 * t)) / (1.0 - 6.0 * exp(-5.0));
}
// a node of the template where the engine draws it (it breathes about the crown's centre)
vec3 br(vec3 p) { return uBreath.xyz + (p - uBreath.xyz) * uBreath.w; }
float ease(float x) { float t = clamp(x, 0.0, 1.0); return t * t * (3.0 - 2.0 * t); }
// a fibre is a tract, not a chord (critic round 5: straight lines read as a stock plexus): a Catmull-Rom
// curve from hub A through a midpoint pushed out towards the brain's surface (8–15 % of the link's
// length, the same for the fibre and the impulses that run along it) to hub B
vec3 tractMid(vec3 A, vec3 B) {
  vec3 mid = 0.5 * (A + B);
  vec3 n = normalize(mid - uCenter + 1e-4);
  float k = 0.08 + 0.07 * hash(dot(A + B, vec3(12.9898, 78.233, 37.719)));
  return mid + n * k * length(B - A);
}
vec3 tract(vec3 A, vec3 M, vec3 B, float s) {
  vec3 p0 = A;
  vec3 p1 = s < 0.5 ? A : M;
  vec3 p2 = s < 0.5 ? M : B;
  vec3 p3 = B;
  float t = s < 0.5 ? 2.0 * s : 2.0 * s - 1.0;
  return 0.5 * (2.0 * p1 + (-p0 + p2) * t + (2.0 * p0 - 5.0 * p1 + 4.0 * p2 - p3) * t * t
    + (-p0 + 3.0 * p1 - 3.0 * p2 + p3) * t * t * t);
}
// a streak whose head is at q, along its motion from q0: the trail is the way it came
void streak(vec2 q0, vec2 q, float minLen, float maxLen, float wid) {
  vec2 d = q - q0;
  float l = length(d);
  vec2 dir = l > 1e-3 ? d / l : vec2(1.0, 0.0);
  float len = clamp(l, minLen, maxLen);
  dotQuad(q - dir * 0.5 * len, dir, len, wid, 2.0);
}
// the point at distance d (device px) clockwise along the window's 1-px frame from its top left corner
vec2 framePoint(float d) {
  vec4 r = vec4(uPanel.xy + 0.5, uPanel.zw - 1.0) * uDpr;
  vec2 p;
  if (d < r.z) p = vec2(r.x + d, r.y);
  else if (d < r.z + r.w) p = vec2(r.x + r.z, r.y + d - r.z);
  else if (d < 2.0 * r.z + r.w) p = vec2(r.x + r.z - (d - r.z - r.w), r.y + r.w);
  else p = vec2(r.x, r.y + r.w - (d - 2.0 * r.z - r.w));
  vec2 dp = floor(p) + 0.5;
  return vec2(dp.x - 0.5 * uViewport.x, 0.5 * uViewport.y - dp.y);
}
vec2 sparkTarget(float sel, out vec2 outward) {
  vec2 c = uPanel.xy + 0.5 * uPanel.zw;
  // the window's 1-px frame, its pixel centres (the border lies inside the rectangle)
  vec4 r = vec4(uPanel.xy + 0.5, uPanel.zw - 1.0);
  float L = 2.0 * (r.z + r.w);
  float d = fract(sel) * L;
  vec2 p;
  if (d < r.z) p = vec2(r.x + d, r.y);
  else if (d < r.z + r.w) p = vec2(r.x + r.z, r.y + d - r.z);
  else if (d < 2.0 * r.z + r.w) p = vec2(r.x + r.z - (d - r.z - r.w), r.y + r.w);
  else p = vec2(r.x, r.y + r.w - (d - 2.0 * r.z - r.w));
  outward = d < r.z ? vec2(0.0, 1.0) : d < r.z + r.w ? vec2(1.0, 0.0) : d < 2.0 * r.z + r.w ? vec2(0.0, -1.0) : vec2(-1.0, 0.0);
  vec2 dp = floor(p * uDpr) + 0.5;
  return vec2(dp.x - 0.5 * uViewport.x, 0.5 * uViewport.y - dp.y);
}
// a spark's way: nearly straight along the ray from the window's centre (its source is chosen on the
// same ray), with a slight bend the same way for all: one flow, no crossing paths
vec2 sparkPath(vec2 P0, vec2 P3, float bend, float e) {
  vec2 ch = P3 - P0;
  vec2 n = vec2(-ch.y, ch.x);
  vec2 P1 = P0 + ch * 0.3 + n * bend;
  vec2 P2 = P3 - ch * 0.25 + n * bend * 0.4;
  float ie = 1.0 - e;
  return ie * ie * ie * P0 + 3.0 * ie * ie * e * P1 + 3.0 * ie * e * e * P2 + e * e * e * P3;
}

void main() {
  CORNER = vec2(float(gl_VertexID & 1), float(gl_VertexID >> 1));
  int kind = int(aA.x + 0.5);
  // the lettering of act D is drawn onto the finished picture (crisp, no bloom); the rest into the scene
  bool over = kind >= 3 && kind <= 6;
  if (over != (uPass > 0.5)) { cull(); return; }
  float glow = uGlow;
  if (kind == 9) {
    // ---------- one piece of a fibre between two hubs: the tract draws itself from A to B (act B) ----------
    float g = ease((uTime - aB.w) / 0.35);
    if (uFibreA <= 0.0 || g <= 0.0) { cull(); return; }
    float s0 = aC.y / aC.z;
    float s1 = min((aC.y + 1.0) / aC.z, g);
    if (s1 <= s0) { cull(); return; }
    vec3 M = tractMid(aA.yzw, aB.xyz);
    vec3 A = br(tract(aA.yzw, M, aB.xyz, s0));
    vec3 B = br(tract(aA.yzw, M, aB.xyz, s1));
    vec4 c0 = uViewProj * vec4(A, 1.0);
    vec4 c1 = uViewProj * vec4(B, 1.0);
    if (c0.w <= 0.0 || c1.w <= 0.0) { cull(); return; }
    vec2 q0 = toPx(c0);
    vec2 q1 = toPx(c1);
    vec2 d = q1 - q0;
    float l = length(d);
    vec3 mid = br(M) - uCenter;
    float near = 0.4 + 0.6 * smoothstep(-0.5, 0.6, dot(normalize(mid + 1e-4), normalize(uEye - uCenter)));
    dotQuad(0.5 * (q0 + q1), l > 1e-3 ? d / l : vec2(1.0, 0.0), l + uDpr, 1.4 * uDpr, 3.0);
    vColor = vec4(uText, 0.34 * aC.x * near * uFibreA * uLayerA);
    return;
  }
  if (kind == 8) {
    // ---------- a thought impulse: it hops along a fibre from hub to hub, the hub flashes ----------
    if (uTime < aB.w || uImpulseA <= 0.0) { cull(); return; }
    float s = mod(uTime - aB.w, aC.y) / aC.x;
    if (s > 1.7) { cull(); return; }
    vec3 M = tractMid(aA.yzw, aB.xyz);
    vec3 B = br(aB.xyz);
    float a = uImpulseA * uLayerA * aC.w;
    if (s <= 1.0) {
      // it runs along the fibre's curve
      vec4 ch = uViewProj * vec4(br(tract(aA.yzw, M, aB.xyz, s)), 1.0);
      vec4 ct = uViewProj * vec4(br(tract(aA.yzw, M, aB.xyz, max(0.0, s - 0.14))), 1.0);
      if (ch.w <= 0.0 || ct.w <= 0.0) { cull(); return; }
      streak(toPx(ct), toPx(ch), 3.0 * uDpr, 24.0 * uDpr, 2.2 * uDpr);
      vColor = vec4(uText * 2.6, a * smoothstep(0.0, 0.15, s));
    } else {
      vec4 cb = uViewProj * vec4(B, 1.0);
      if (cb.w <= 0.0) { cull(); return; }
      float f = 1.0 - (s - 1.0) / 0.7;
      float sz = (4.0 + 5.0 * f) * uDpr;
      dotQuad(toPx(cb), vec2(1.0, 0.0), sz, sz, 1.0);
      vColor = vec4(uText * 2.2, a * f * f);
    }
    return;
  }
  if (kind == 10) {
    // ---------- a slow twinkle on a hub (act B and the sign-in hold) ----------
    if (uHubA <= 0.0) { cull(); return; }
    float w = sin(6.2831853 * (uTime / aB.y + aB.x));
    float tw = pow(max(0.0, w), 4.0);
    if (tw < 0.01) { cull(); return; }
    vec4 cp = uViewProj * vec4(br(aA.yzw), 1.0);
    if (cp.w <= 0.0) { cull(); return; }
    float sz = aB.w * (0.8 + 0.5 * tw) * uDpr;
    dotQuad(toPx(cp), vec2(1.0, 0.0), sz, sz, 1.0);
    vColor = vec4(uText * 1.8, uHubA * uLayerA * aB.z * tw);
    return;
  }
  if (kind == 0 || kind == 1) {
    // ---------- on a path: a character, a node ----------
    int p = int(aA.y + 0.5);
    vec4 i0 = texelFetch(uInfo, ivec2(p * 2, 0), 0);
    vec4 i1 = texelFetch(uInfo, ivec2(p * 2 + 1, 0), 0);
    if (i0.y < 2.0) { cull(); return; }
    float u;
    float age;
    float k = aA.z;
    if (kind == 0) {
      age = uTime - (i1.x + k / i1.y);
      u = (k + 0.5) * i0.w / i0.z;
    } else {
      age = uTime - aB.x;
      u = aA.z < 0.0 ? i0.y - 1.0 : aA.z;
    }
    if (age < 0.0) { cull(); return; }
    vec3 pos, tang, nrm;
    curve(i0, u, pos, tang, nrm);
    float col = collapse(pos, aB.y);
    if (col >= 1.0) { cull(); return; }
    float vis = facing(pos, nrm, i1.z);
    vec4 clip = uViewProj * vec4(pos, 1.0);
    if (clip.w <= 0.0 || vis <= 0.003) { cull(); return; }
    vec2 px = toPx(clip);
    vec2 dir = toPx(uViewProj * vec4(pos + normalize(tang + 1e-6) * 0.01, 1.0)) - px;
    dir = length(dir) > 1e-4 ? normalize(dir) : vec2(1.0, 0.0);
    if (kind == 0) {
      // act B: the character shrinks into a particle (the first 30 %), which then flies onto the hub it
      // becomes, along a short arc, drawn as a streak along its way (critic: glyphs must visibly fly)
      float shed = smoothstep(0.0, 0.3, col);
      float fly = clamp((col - 0.3) / 0.7, 0.0, 1.0);
      if (fly > 0.0 && dot(aC.xyz, aC.xyz) > 0.0) {
        vec3 to = br(aC.xyz);
        vec3 bow = normalize(pos - uCenter + 1e-4) * 0.06 * uRadius;
        // pulled to its node on the morph's spring; a short comet (≤ 6 px), not a streak of dust
        float e1 = spring(fly);
        float e0 = spring(fly - 0.06);
        vec4 c1 = uViewProj * vec4(mix(pos, to, e1) + bow * sin(PI * e1), 1.0);
        vec4 c0 = uViewProj * vec4(mix(pos, to, e0) + bow * sin(PI * e0), 1.0);
        if (c1.w <= 0.0 || c0.w <= 0.0) { cull(); return; }
        streak(toPx(c0), toPx(c1), 2.0 * uDpr, 6.0 * uDpr, 1.8 * uDpr);
        // it gives its light to the hub as it goes: no pile of light on the hubs, no dip after it
        vColor = vec4(uText * 1.25, max(vis, 0.35) * uLayerA * (1.0 - 0.65 * e1) * (1.0 - smoothstep(0.88, 1.0, col)));
        return;
      }
      if (mod(floor(i1.z / 256.0), 2.0) > 0.5) dir = -dir; // laid backwards: upright, read left to right
      float em = clamp(length(toPx(uViewProj * vec4(pos + uCamRight * i0.w, 1.0)) - px) / 0.6, 6.5 * uDpr, 13.0 * uDpr);
      float head = (uTime - i1.x) * i1.y;
      float behind = max(0.0, head - k - 1.0);
      vec3 c = 1.3 * mix(uText, uText3, clamp(behind / 40.0, 0.0, 1.0));
      float hot = 1.0 + glow * 1.1 * clamp(1.0 - behind / 3.0, 0.0, 1.0);
      float pop = 1.0 + 0.3 * glow * exp(-age / 0.05);
      glyphQuad(px, dir, em * pop * (1.0 - 0.5 * shed), aA.w, shed, 2.6 * uDpr);
      // the particle is brighter than the character it leaves
      vColor = vec4(mix(c * hot, uText * 1.9, shed), vis * uLayerA);
    } else {
      float flash = 1.0 - smoothstep(0.08, 0.16, age);
      float s = 3.0 * aA.w * uDpr * (1.0 + 0.7 * flash);
      dotQuad(px, dir, s, s, 1.0);
      vColor = vec4(uText * (1.0 + 1.5 * flash), vis * uLayerA * (1.0 - smoothstep(0.55, 1.0, col)));
    }
    return;
  }
  if (kind == 11) {
    // ---------- the pen: one bright head runs clockwise round the window's frame and draws the 1-px
    // line behind it in one stroke (critic round 4: the frame stood dotted in pieces while sparks
    // raced elsewhere); the sparks pour into the head ----------
    float u = (uTime - aB.x) / aB.y;
    if (u <= 0.0) { cull(); return; }
    vec4 r = vec4(uPanel.xy + 0.5, uPanel.zw - 1.0) * uDpr;
    float L = 2.0 * (r.z + r.w);
    float d = clamp(u, 0.0, 1.0) * L;
    float fade = mix(1.0, uSparkFade.y, smoothstep(uSparkFade.x, uSparkFade.x + uSparkFade.z, uTime));
    int e = int(aA.y + 0.5);
    if (e == 4) {
      // the head: bright while it runs, it goes out where the stroke closes
      float on = 1.0 - smoothstep(1.0, 1.12, u);
      if (on <= 0.0) { cull(); return; }
      // one bright point, 3 px, about twice the hot line behind it (critic round 5)
      float sz = 3.0 * uDpr;
      dotQuad(framePoint(min(d, L - 0.5)), vec2(1.0, 0.0), sz, sz, 1.0);
      vColor = vec4(uText * 1.8, on * uLayerA);
      return;
    }
    float s0 = e == 0 ? 0.0 : e == 1 ? r.z : e == 2 ? r.z + r.w : 2.0 * r.z + r.w;
    float s1 = e == 0 ? r.z : e == 1 ? r.z + r.w : e == 2 ? 2.0 * r.z + r.w : L;
    if (d <= s0) { cull(); return; }
    float s = min(d, s1);
    vec2 a0 = framePoint(s0);
    vec2 a1 = framePoint(max(s0, s - 0.5));
    vec2 dv = a1 - a0;
    float l = length(dv);
    vec2 dir = l > 1e-3 ? dv / l : vec2(1.0, 0.0);
    // a hairline: one device pixel across, its ends square on the corners
    dotQuad(0.5 * (a0 + a1), dir, l + 1.0, 2.0, 4.0);
    // a little brighter just behind the head, settling to the real frame's light
    float hot = 1.0 + 1.4 * exp(-max(0.0, d - s) / (40.0 * uDpr)) * (1.0 - smoothstep(1.0, 1.2, u));
    vColor = vec4(uText * uLineStrong * hot, fade * uLayerA);
    return;
  }
  if (kind == 2) {
    // ---------- a spark: from the brain to the window's frame or a letter of the wordmark (act C), or
    // back from the frame into the brain (act D). Every spark follows one gentle arc that bends the same
    // way as all the others — one flow towards the window, not snow — and is drawn as a streak along its
    // own motion, long while it is fast, a point when it lands (critic round 2). ----------
    vec2 outward;
    vec2 tgt;
    bool word = aB.z >= 10.0;
    if (word) {
      // a spark of the wordmark: it lands on a pixel of the letters (sampled from the real wordmark)
      vec2 c = uWord.xy + aC.yz * uWord.zw;
      vec2 dp = floor(c * uDpr) + 0.5;
      tgt = vec2(dp.x - 0.5 * uViewport.x, 0.5 * uViewport.y - dp.y);
      outward = vec2(0.0, 1.0);
    } else tgt = sparkTarget(aB.z, outward);
    vec2 pw;
    bool near = word || aC.w > 0.5;
    if (near) {
      // the wordmark's sparks gather from a little cloud round their own letter pixel, the frame's
      // from just outside the frame behind the pen: no long rays across the screen (critic round 4: a
      // bow-tie spray at the wordmark, a bristle bundle bottom left)
      pw = tgt + vec2(aA.y, -aA.z) * uDpr;
    } else {
      vec4 cw = uViewProj * vec4(br(aA.yzw), 1.0);
      if (cw.w <= 0.0) { cull(); return; }
      pw = toPx(cw);
    }
    bool back = aC.x > 0.5;
    if (!back && uTime < aB.x) { cull(); return; }
    float dur = max(1e-3, aB.y - aB.x);
    float s = clamp((uTime - aB.x) / dur, 0.0, 1.0);
    float a = uLayerA;
    // the frame's sparks run straight along the stroke into the pen's head (no curl near the head)
    float bend = (near && !word) ? 0.0 : 0.05 + 0.05 * hash(aB.w * 37.0);
    if (!back && uTime >= aB.y) {
      // landed: one pixel of the frame at the real frame's brightness, a short small flash on arrival
      float age = uTime - aB.y;
      float bright = (word ? uSparkLine * 2.6 : 0.0) + (word ? 0.5 : 0.9) * glow * exp(-age / 0.06);
      a *= mix(1.0, uSparkFade.y, smoothstep(uSparkFade.x, uSparkFade.x + uSparkFade.z, uTime));
      // a frame spark only flashes where it lands: the pen's stroke is the line
      if (!word) a *= 1.0 - smoothstep(0.05, 0.22, age);
      if (a <= 0.002) { cull(); return; }
      float sz = (word ? 1.5 : 1.6) * uDpr;
      dotQuad(tgt, vec2(1.0, 0.0), sz, sz, 1.0);
      vColor = vec4(uText * bright, a);
      return;
    }
    vec2 P0 = back ? tgt : pw;
    vec2 P3 = back ? pw : tgt;
    float e1 = ease(s);
    float e0 = ease(s - 0.045 / dur);
    vec2 q1 = sparkPath(P0, P3, bend, e1);
    vec2 q0 = sparkPath(P0, P3, bend, e0);
    if (back) a *= 1.0 - smoothstep(0.75, 1.0, s);
    // they come out of the dark and brighten as they near the frame or their letter
    a *= back ? smoothstep(0.0, 0.08, s) : smoothstep(0.0, 0.3, s) * (0.25 + 0.75 * s * s);
    // short comets, never straws (critic round 4: straw at the wordmark and bottom left)
    streak(q0, q1, 1.6 * uDpr, (word ? 3.0 : back ? 24.0 : 4.0) * uDpr, 1.4 * uDpr);
    vColor = vec4(uText * (1.0 + 0.3 * glow), a);
    return;
  }
  float t = uTime - uWelcome.w;
  if (kind == 3 || kind == 4) {
    // ---------- "Welcome, {name}": scramble, lock, then each letter flies into the brain ----------
    float size = uWelcome.z;
    if (t < aB.x) { cull(); return; }
    float k = aA.y;
    vec2 anchor = cssPx(vec2(uWelcome.x + (k + 0.5) * 0.6 * size, uWelcome.y));
    float g = aA.w;
    vec3 c = uText;
    float a = uWelcomeA * uLayerA;
    if (kind == 4) {
      // the block cursor runs with the head, stands with the finished line and goes out once
      float written = clamp(floor((t - aB.x) / uCursor.y) + 1.0, 0.0, uCursor.x);
      anchor = cssPx(vec2(uWelcome.x + (written + 0.5) * 0.6 * size, uWelcome.y));
      // solid while the line writes and stands, then out once, for good (no stutter)
      if (t > uCursor.z) a = 0.0;
      glyphQuad(anchor, vec2(1.0, 0.0), size * uDpr, g, 0.0, 2.0 * uDpr);
      vColor = vec4(uText * 0.8, a);
      return;
    }
    if (t < aB.y) {
      float step_ = floor((t - aB.x) / 0.045);
      g = uScr[int(mod(floor(hash(aB.z * 13.0 + step_) * 11.0), 11.0))];
      c = uText * 0.5;
    } else {
      c = uText * (0.92 + 0.15 * glow * exp(-(t - aB.y) / 0.08));
    }
    if (t > aC.w) {
      float d = clamp((t - aC.w) / 0.46, 0.0, 1.0);
      if (uMode > 0.5) {
        a *= 1.0 - smoothstep(0.0, 1.0, d);
      } else {
        // the letter leaves at once on a curve into its node in the brain, shrinking as it flies, and
        // becomes a streak of light for the last part of the way
        float shed = smoothstep(0.0, 0.45, d);
        float fl = smoothstep(0.0, 1.0, d);
        vec4 cw = uViewProj * vec4(br(aC.xyz), 1.0);
        vec2 P3 = cw.w > 0.0 ? toPx(cw) : anchor;
        vec2 P1 = anchor + vec2((hash(aB.z * 17.0) - 0.5) * 80.0, 70.0) * uDpr;
        vec2 P2 = P3 + vec2(0.0, 110.0) * uDpr;
        float e1 = ease(fl);
        float e0 = ease(fl - 0.1);
        float i1 = 1.0 - e1;
        float i0 = 1.0 - e0;
        vec2 q1 = i1 * i1 * i1 * anchor + 3.0 * i1 * i1 * e1 * P1 + 3.0 * i1 * e1 * e1 * P2 + e1 * e1 * e1 * P3;
        vec2 q0 = i0 * i0 * i0 * anchor + 3.0 * i0 * i0 * e0 * P1 + 3.0 * i0 * e0 * e0 * P2 + e0 * e0 * e0 * P3;
        a *= 1.0 - smoothstep(0.88, 1.0, d);
        if (shed >= 1.0) {
          streak(q0, q1, 3.0 * uDpr, 40.0 * uDpr, 2.4 * uDpr);
          vColor = vec4(uText * 1.6, a);
          return;
        }
        glyphQuad(q1, vec2(1.0, 0.0), size * uDpr * (1.0 - 0.85 * shed), g, 0.0, 3.0 * uDpr);
        vColor = vec4(mix(c, uText * 1.3, shed), a);
        return;
      }
    }
    glyphQuad(anchor, vec2(1.0, 0.0), size * uDpr, g, 0.0, 2.2 * uDpr);
    vColor = vec4(c, a);
    return;
  }
  if (kind == 7) {
    // ---------- dust of a dissolving welcome character: small sharp particles curving into the brain ----------
    float d = clamp((t - aB.x) / 0.42, 0.0, 1.0);
    if (t < aB.x || d >= 1.0 || uMode > 0.5) { cull(); return; }
    float size = uWelcome.z;
    vec2 P0 = cssPx(vec2(uWelcome.x + (aA.y + 0.5 + aA.z * 0.6) * 0.6 * size, uWelcome.y + aA.w * 0.5 * size));
    vec4 cw = uViewProj * vec4(br(aC.xyz), 1.0);
    vec2 P3 = cw.w > 0.0 ? toPx(cw) : P0;
    // up first, then down into the brain: a curve, not a drift
    vec2 P1 = P0 + vec2((hash(aB.y * 17.0) - 0.5) * 60.0, 40.0 + 50.0 * hash(aB.y * 29.0)) * uDpr;
    vec2 P2 = P3 + vec2(0.0, 70.0) * uDpr;
    float e1 = ease(d);
    float e0 = ease(d - 0.08);
    float i1 = 1.0 - e1;
    float i0 = 1.0 - e0;
    vec2 q1 = i1 * i1 * i1 * P0 + 3.0 * i1 * i1 * e1 * P1 + 3.0 * i1 * e1 * e1 * P2 + e1 * e1 * e1 * P3;
    vec2 q0 = i0 * i0 * i0 * P0 + 3.0 * i0 * i0 * e0 * P1 + 3.0 * i0 * e0 * e0 * P2 + e0 * e0 * e0 * P3;
    streak(q0, q1, 2.0 * uDpr, 20.0 * uDpr, 1.6 * uDpr);
    vColor = vec4(uText * 1.6, uWelcomeA * uLayerA * smoothstep(0.0, 0.06, d) * (1.0 - smoothstep(0.85, 1.0, d)));
    return;
  }
  if (kind == 5) {
    // ---------- side streams: thin lines of real code passing behind the welcome ----------
    float x = aB.x + aB.y * t + (aA.y + 0.5) * 6.0;
    vec2 anchor = cssPx(vec2(x, aA.z));
    float env = smoothstep(0.2, 0.45, t) * (1.0 - smoothstep(1.1, 1.35, t));
    float half_ = 0.5 * uCursor.x * 0.6 * uWelcome.z + 40.0;
    float cx = uWelcome.x + half_ - 40.0;
    float clear = smoothstep(half_, half_ + 90.0, abs(x - cx));
    float edge = smoothstep(0.0, 60.0, x) * smoothstep(0.0, 60.0, uViewport.x / uDpr - x);
    glyphQuad(anchor, vec2(1.0, 0.0), 10.0 * uDpr, aA.w, 0.0, 0.0);
    vColor = vec4(uText * 0.5, env * clear * edge * uWelcomeA * uLayerA);
    return;
  }
  if (kind == 6) {
    // ---------- "Living files are loading." above the brain while the record still arrives ----------
    float w = aB.x * 0.6 * 11.0;
    vec2 anchor = cssPx(vec2(0.5 * uViewport.x / uDpr - 0.5 * w + (aA.y + 0.5) * 6.6, 40.0));
    glyphQuad(anchor, vec2(1.0, 0.0), 11.0 * uDpr, aA.w, 0.0, 0.0);
    vColor = vec4(uText * 0.62, uLoading * uLayerA);
    return;
  }
  cull();
}`

const FS = /* glsl */ `#version 300 es
precision highp float;
uniform sampler2D uAtlas;
in vec2 vUv;
in vec2 vLocal;
flat in vec3 vMask;
in vec4 vColor;
in float vDot;
layout(location = 0) out vec4 o;
layout(location = 1) out vec4 oDepthW; // the engine's DOF weight target: the film adds no depth
void main() {
  // sampled before any branch: the mip level needs the derivatives of every pixel of the quad
  float d = dot(texture(uAtlas, vUv).rgb, vMask);
  float w = max(fwidth(d) * 0.7, 0.015);
  float r = length(vLocal);
  float a;
  if (vDot > 3.5) {
    // the pen's hairline: a 2-device-px quad, its middle pixel full
    a = 1.0 - smoothstep(0.45, 0.55, abs(vLocal.y));
  } else if (vDot > 2.5) {
    // a fibre segment: a 1-px line, soft only across
    a = 1.0 - smoothstep(0.4, 1.0, abs(vLocal.y));
  } else if (vDot > 1.5) {
    // a streak: brighter at its head
    a = smoothstep(1.0, 0.3, r) * mix(0.2, 1.0, vLocal.x * 0.5 + 0.5);
  } else {
    float g = smoothstep(0.5 - w, 0.5 + w, d);
    a = mix(g, smoothstep(1.0, 0.35, r), clamp(vDot, 0.0, 1.0));
  }
  a *= vColor.a;
  if (a < 0.002) discard;
  o = vec4(vColor.rgb * a, a);
  oDepthW = vec4(0.0);
}`

export interface FilmUniforms {
  time: number
  center: [number, number, number]
  radius: number
  glow: number
  mode: number
  collapse: [number, number]
  panel: [number, number, number, number]
  sparkFade: [number, number, number]
  welcome: [number, number, number, number]
  cursor: [number, number, number, number]
  welcomeA: number
  impulseA: number
  layerA: number
  loading: number
  fibreA: number
  hubA: number
  /** the crown's breathing: centre and scale (engine.breathCenter, engine.breathNow) */
  breath: [number, number, number, number]
  sparkLine: number
  lineStrong: number
  word: [number, number, number, number]
  text: [number, number, number]
  text3: [number, number, number]
}

export class FilmLayer {
  private prog: Program
  private vao: WebGLVertexArrayObject
  private vbo: WebGLBuffer
  private atlas: WebGLTexture
  private paths: WebGLTexture
  private info: WebGLTexture | null = null
  private count = 0
  private infoBytes = 0
  private vboBytes = 0
  private readonly pathBytes: number
  private readonly scr: Float32Array
  /** code characters in the buffer now (spec 21 test 4: 0 after act B) */
  glyphs = 0

  constructor(
    private gl: WebGL2RenderingContext,
    atlasImage: TexImageSource,
    private meta: GlyphMeta,
    private brain: BrainPaths,
    scramble: number[],
  ) {
    this.prog = program(gl, VS, FS, 'startfilm')
    // the atlas: one RGBA8 texture, three mip levels (smooth at 7 px, no bleeding between the cells)
    const atlas = gl.createTexture()
    gl.bindTexture(gl.TEXTURE_2D, atlas)
    gl.texStorage2D(gl.TEXTURE_2D, 3, gl.RGBA8, meta.atlas, meta.atlas)
    gl.pixelStorei(gl.UNPACK_COLORSPACE_CONVERSION_WEBGL, gl.NONE)
    gl.pixelStorei(gl.UNPACK_PREMULTIPLY_ALPHA_WEBGL, false)
    gl.texSubImage2D(gl.TEXTURE_2D, 0, 0, 0, gl.RGBA, gl.UNSIGNED_BYTE, atlasImage)
    gl.pixelStorei(gl.UNPACK_COLORSPACE_CONVERSION_WEBGL, gl.BROWSER_DEFAULT_WEBGL)
    gl.generateMipmap(gl.TEXTURE_2D)
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.LINEAR_MIPMAP_LINEAR)
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.LINEAR)
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE)
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE)
    this.atlas = atlas
    // the path control points: uploaded once, the CPU copy is the plan's (released with the film)
    const texels = (brain.pts.length / 4) | 0
    const rows = Math.max(1, Math.ceil(texels / 1024))
    const padded = new Float32Array(rows * 1024 * 4)
    padded.set(brain.pts)
    this.paths = this.floatTex(1024, rows, padded)
    this.pathBytes = rows * 1024 * 16
    this.scr = Float32Array.from(scramble)
    this.vbo = gl.createBuffer()
    this.vao = gl.createVertexArray()
    gl.bindVertexArray(this.vao)
    gl.bindBuffer(gl.ARRAY_BUFFER, this.vbo)
    for (let k = 0; k < 3; k++) {
      gl.enableVertexAttribArray(k)
      gl.vertexAttribPointer(k, 4, gl.FLOAT, false, STRIDE * 4, k * 16)
      gl.vertexAttribDivisor(k, 1)
    }
    gl.bindVertexArray(null)
    gl.bindBuffer(gl.ARRAY_BUFFER, null)
  }

  private floatTex(w: number, h: number, data: Float32Array): WebGLTexture {
    const gl = this.gl
    const t = gl.createTexture()
    gl.bindTexture(gl.TEXTURE_2D, t)
    gl.texStorage2D(gl.TEXTURE_2D, 1, gl.RGBA32F, w, h)
    gl.texSubImage2D(gl.TEXTURE_2D, 0, 0, 0, w, h, gl.RGBA, gl.FLOAT, data)
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.NEAREST)
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.NEAREST)
    return t
  }

  /** The planned paths: where each starts, how fast it writes, its advance and whether it is laid
   *  backwards. Paths without a plan stay empty (count 0: nothing on them is drawn). */
  setPlans(plans: PathPlan[]): void {
    const gl = this.gl
    const b = this.brain
    const w = 512
    const rows = Math.max(1, Math.ceil((b.count * 2) / w))
    const d = new Float32Array(rows * w * 4)
    for (const pl of plans) {
      const p = pl.path
      d.set([b.first[p] ?? 0, b.n[p] ?? 0, b.spacing[p] ?? 1, pl.adv], p * 8)
      d.set([pl.start, pl.speed, (b.flags[p] ?? 0) + (pl.rev ? 256 : 0), pl.line.length], p * 8 + 4)
    }
    if (this.info !== null) gl.deleteTexture(this.info)
    this.info = this.floatTex(w, rows, d)
    this.infoBytes = rows * w * 16
  }

  /** A new set of instances (once per act). The CPU array is not kept. */
  setInstances(inst: Instances): void {
    const gl = this.gl
    gl.bindBuffer(gl.ARRAY_BUFFER, this.vbo)
    const v = inst.view()
    gl.bufferData(gl.ARRAY_BUFFER, v.byteLength > 0 ? v : new Float32Array(STRIDE), gl.STATIC_DRAW)
    gl.bindBuffer(gl.ARRAY_BUFFER, null)
    this.count = inst.count
    this.glyphs = inst.glyphs
    this.vboBytes = Math.max(v.byteLength, STRIDE * 4)
  }

  /** Pass 0 draws into the engine's HDR scene (with its bloom), pass 1 onto the finished picture: the
   *  welcome lettering stays crisp there (critic round 2: no bloom halo on the text). */
  /** The theme draws ink on paper (`--particle-blend: normal`): blend "over" instead of adding light. */
  ink = false

  draw(f: SceneFrame, u: FilmUniforms, pass: 0 | 1 = 0): void {
    if (this.count === 0 || this.info === null) return
    const gl = f.gl
    const p = this.prog
    gl.useProgram(p.prog)
    const tex = (unit: number, t: WebGLTexture, name: string): void => {
      gl.activeTexture(gl.TEXTURE0 + unit)
      gl.bindTexture(gl.TEXTURE_2D, t)
      gl.uniform1i(p.u[name] ?? null, unit)
    }
    tex(0, this.paths, 'uPaths')
    tex(1, this.info, 'uInfo')
    tex(2, this.atlas, 'uAtlas')
    const v = f.view
    gl.uniformMatrix4fv(p.u['uViewProj'] ?? null, false, f.viewProj)
    gl.uniform3f(p.u['uEye'] ?? null, f.eye[0], f.eye[1], f.eye[2])
    gl.uniform3f(p.u['uCamRight'] ?? null, v[0] ?? 1, v[4] ?? 0, v[8] ?? 0)
    gl.uniform3fv(p.u['uCenter'] ?? null, u.center)
    gl.uniform2f(p.u['uViewport'] ?? null, f.width, f.height)
    gl.uniform1f(p.u['uDpr'] ?? null, f.dpr)
    gl.uniform1f(p.u['uTime'] ?? null, u.time)
    gl.uniform1f(p.u['uRadius'] ?? null, u.radius)
    gl.uniform1f(p.u['uNear'] ?? null, f.eye[2] >= u.center[2] ? 1 : -1)
    gl.uniform1f(p.u['uGlow'] ?? null, u.glow)
    gl.uniform1f(p.u['uMode'] ?? null, u.mode)
    gl.uniform2fv(p.u['uCollapse'] ?? null, u.collapse)
    gl.uniform4fv(p.u['uPanel'] ?? null, u.panel)
    gl.uniform3fv(p.u['uSparkFade'] ?? null, u.sparkFade)
    gl.uniform1f(p.u['uPass'] ?? null, pass)
    gl.uniform1f(p.u['uHubA'] ?? null, u.hubA)
    gl.uniform4fv(p.u['uBreath'] ?? null, u.breath)
    gl.uniform4fv(p.u['uWelcome'] ?? null, u.welcome)
    gl.uniform4fv(p.u['uCursor'] ?? null, u.cursor)
    gl.uniform1f(p.u['uWelcomeA'] ?? null, u.welcomeA)
    gl.uniform1f(p.u['uImpulseA'] ?? null, u.impulseA)
    gl.uniform1f(p.u['uLayerA'] ?? null, u.layerA)
    gl.uniform1f(p.u['uLoading'] ?? null, u.loading)
    gl.uniform1f(p.u['uFibreA'] ?? null, u.fibreA)
    gl.uniform1f(p.u['uSparkLine'] ?? null, u.sparkLine)
    gl.uniform1f(p.u['uLineStrong'] ?? null, u.lineStrong)
    gl.uniform4fv(p.u['uWord'] ?? null, u.word)
    const m = this.meta
    gl.uniform4f(p.u['uAtlasInfo'] ?? null, m.cols, m.cells, m.cellW / m.atlas, m.cellH / m.atlas)
    gl.uniform1fv(p.u['uScr'] ?? null, this.scr)
    gl.uniform3fv(p.u['uText'] ?? null, u.text)
    gl.uniform3fv(p.u['uText3'] ?? null, u.text3)
    gl.enable(gl.BLEND)
    // light themes draw ink "over" the paper; adding light to the finished paper turned the welcome and
    // the code lines white on white (critic p5 item 8: Paper and Blueprint)
    if (this.ink) gl.blendFunc(gl.ONE, gl.ONE_MINUS_SRC_ALPHA)
    else gl.blendFunc(gl.ONE, gl.ONE)
    gl.bindVertexArray(this.vao)
    gl.drawArraysInstanced(gl.TRIANGLE_STRIP, 0, 4, this.count)
    gl.bindVertexArray(null)
    gl.disable(gl.BLEND)
  }

  /** GPU bytes held: atlas (with its two smaller mip levels), path and plan textures, instance buffer. */
  bytes(): Record<string, number> {
    const a = this.meta.atlas * this.meta.atlas * 4
    return {
      'film glyph atlas rgba8 (3 levels)': Math.round(a * (1 + 1 / 4 + 1 / 16)),
      'film path points rgba32f': this.pathBytes,
      'film path plans rgba32f': this.infoBytes,
      'film instances': this.vboBytes,
    }
  }

  dispose(): void {
    const gl = this.gl
    gl.deleteProgram(this.prog.prog)
    gl.deleteVertexArray(this.vao)
    gl.deleteBuffer(this.vbo)
    gl.deleteTexture(this.atlas)
    gl.deleteTexture(this.paths)
    if (this.info !== null) gl.deleteTexture(this.info)
    this.info = null
    this.count = 0
    this.glyphs = 0
  }
}
