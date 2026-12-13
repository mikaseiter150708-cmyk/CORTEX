// Point renderer: one instanced draw of soft sprites, additive into the HDR target (09 §1.8, §1.9).
import { bindTex, program, type Program, type Tex } from '../gl'
import { type Mat4 } from '../math'
import { NOISE_GLSL } from '../sim/noise'
import { EXPLODE_GLSL } from '../../layouts/anatomyFx'

export const FLAG = {
  SELECTED: 1 << 0,
  HOVER: 1 << 1,
  LESSON: 1 << 2,
  DIMMED: 1 << 3,
  HIDDEN: 1 << 4,
  VERIFIED: 1 << 5,
  PROCEDURAL: 1 << 6,
  AGGREGATE: 1 << 7,
  DARK: 1 << 8,
  HUB: 1 << 9,
  NEW: 1 << 12,
  /** the anatomy's fine level (cerebellum folia, fascicles): fades in near (16 §2.4) */
  DETAIL: 1 << 13,
  /** the anatomy's inside (grey and white matter): only on the cut plane (16 §2.5) */
  SECTION: 1 << 14,
} as const

/** Vertices per sprite in the triangle form: one triangle. The GPU keeps a list of every primitive of a
 *  pass until the pass is drawn (a tile-based renderer), and that list was the largest item of the WebKit
 *  GPU process (docs/RAM.md, breakdown: ≈ 0.5 KB per sprite). Measured there: one triangle instead of
 *  two, and plain vertices instead of instances, make it about a quarter smaller. The picking pass and
 *  sprites too large for a point (see `spriteBound`) still use it. */
export const SPRITE_VERTS = 3

/** The point pass is split into this many passes of the GPU, one batch of sprites each: the
 *  primitive list holds one batch at a time instead of all sprites (docs/RAM.md, ram-gpu). The light
 *  is additive, so the order of the sprites does not change the picture. */
export const POINT_PASSES = 4

export const POINTS_VS = /* glsl */ `#version 300 es
precision highp float; precision highp int; precision highp usampler2D;
uniform highp sampler2D uPos, uVel, uTA, uTB, uPalette;
uniform highp usampler2D uMeta;
uniform mat4 uViewProj;
uniform vec2 uViewport;
uniform float uDpr, uBaseSize, uStretch, uTime, uMorphT0, uAlpha0, uFocal, uTwinkle, uFlash, uColorMix;
uniform float uLessonPulse, uSizeScale;
uniform int uHover;                    // oid under the cursor, -1 = none
uniform int uSelected;
uniform highp sampler2D uTissueDepth; // depth of the tissue layer (spec 16 §2.3)
uniform float uTissueOcc;              // tissue opacity: points behind it fade by this much
uniform float uMind;                   // data nodes (entries, notes): visibility
uniform float uStructure;              // structure nodes of the anatomy (flag 1024): visibility
uniform vec2 uSelPop;                 // x size factor (spring pop 1.6 → 1), y brightness impulse (09 §9.5)
uniform float uPickMin;               // ID pass: minimum hit size in px (09 §1.12)
uniform vec4 uPickWindow;             // ID pass: centre (NDC) and scale that blow the read window up to the target
uniform highp sampler2D uHighlight;   // R8: search/recall hit strength (09 §1.5)
uniform vec2 uTimeWindow;             // scrubbing window in corpus days (09 §9.21)
uniform vec2 uTimeWindowPrev;         // the window before the last change
uniform float uWindowMix;             // 0 → 1 over 120 ms after a change
uniform float uWindowMode;            // 0 Full (shrink / pop), 1 Calm (fade), 2 Off (instant)
uniform float uSearchOn;              // 0..1: how far the search state applies (eased where no wave runs)
uniform float uWaveX;                 // search wave front, device px from the left (09 §9.9)
uniform float uWaveOn;
// anatomy polish (phase 6, spec 16 §2.4–2.5): per-node bytes (octahedral normal xy, part | furrow depth,
// region), the eye for the rim, x rim, y furrows, z fine level (LOD), w polish on; the cut plane, its
// fade and slab; the explosion; the region under the cursor
uniform highp sampler2D uAux;
uniform vec3 uEye;
uniform vec4 uAnat;
uniform vec4 uSection;
uniform vec2 uSectionOn;
uniform float uExplode;
uniform int uHoverRegion;
uniform float uZoomGain;               // start distance / distance, 1–3: the fine level's nodes grow near
// Trails (VIEW → MOTION → Trails, D-116): 0 every point; 1 all but the flow's tracers (they go to the
// trail target); 2 only the tracers, each a streak over its way since the last frame (uTrailDt), its
// light spread so a slow or still tracer does not pile up (uTrailFloor = 1 − the trail's decay)
uniform int uTracer;
uniform float uFlowShare;
uniform float uTrailDt;
uniform float uTrailFloor;
#ifdef SPRITE_POINT
// One point per sprite: its square holds the sprite's whole ellipse (half side = radius × stretch), and
// the fragment shader finds the disc coordinate from gl_PointCoord and the axis — the same pixels and
// the same light as the triangle (scripts: cmp harness, docs/RAM.md), one vertex instead of three.
flat out vec3 vAxis;                  // xy streak direction on screen, z = 1 / stretch
#else
// One triangle around the unit disc of a sprite (inradius 1), its corner taken from the vertex number:
// the fragment shader keeps only the disc, so the picture is the one a quad gives.
const vec2 CORNERS[3] = vec2[3](vec2(0.0, 2.0), vec2(-1.7320508, -1.0), vec2(1.7320508, -1.0));
out vec2 vUv;
#endif
out vec4 vColor;
out float vDepth;                     // view depth for the DOF pass (09 §1.8)
flat out vec2 vNeuron;                // x: how far a data node shows as a neuron body (near), y: its turn
#ifdef PICK
flat out uint vOid;
#endif
${NOISE_GLSL}
${EXPLODE_GLSL}
vec3 octDecode(vec2 e) {
  vec2 u = e * 2.0 - 1.0;
  vec3 n = vec3(u, 1.0 - abs(u.x) - abs(u.y));
  if (n.z < 0.0) n.xy = (1.0 - abs(n.yx)) * vec2(n.x >= 0.0 ? 1.0 : -1.0, n.y >= 0.0 ? 1.0 : -1.0);
  return normalize(n);
}

void main() {
#ifdef SPRITE_POINT
  int pid = gl_VertexID;
  gl_PointSize = 1.0;
#else
  int pid = gl_VertexID / 3;
  vec2 aCorner = CORNERS[gl_VertexID - pid * 3];
#endif
  ivec2 c = ivec2(pid & 1023, pid >> 10);
  uvec4 m = texelFetch(uMeta, c, 0);
  uint flags = m.y >> 16;
#ifndef PICK
  if (uTracer != 0) {
    // the same test as the simulation's: a tracer travels with the flow (Sim.ts); first, so a point
    // of the other pass costs two reads
    bool tracer = texelFetch(uTB, c, 0).w > 0.0 && (flags & 1024u) == 0u && hash01(m.x ^ 0x7a31u) < uFlowShare;
    if (tracer != (uTracer == 2)) { gl_Position = vec4(2.0, 2.0, 2.0, 1.0); return; }
  }
#endif
  vec4 pos = texelFetch(uPos, c, 0);
  vec4 vel = texelFetch(uVel, c, 0);
  vec2 sd = unpackHalf2x16(m.z);       // x = size multiplier, y = morph delay
  float alpha = pos.w;                 // current alpha, written by the simulation
  float tday = uintBitsToFloat(m.w);
  // time window (09 §9.21): leaving shrinks to 0 in 120 ms, entering pops 0 → 1.3 → 1 (Calm: fade
  // 120 ms; Off: at once). NaN (structure) compares false and is always inside.
  bool inCur = !(tday < uTimeWindow.x || tday > uTimeWindow.y);
  bool inPrev = !(tday < uTimeWindowPrev.x || tday > uTimeWindowPrev.y);
  float winA = 1.0;
  float winS = 1.0;
  if (inCur != inPrev && uWindowMode < 1.5) {
    float u = clamp(uWindowMix, 0.0, 1.0);
    winA = inCur ? u : 1.0 - u;
    if (uWindowMode < 0.5) {
      winS = inCur ? (u < 0.6 ? 1.3 * u / 0.6 : 1.3 - 0.3 * (u - 0.6) / 0.4) : 1.0 - u;
      winA = inCur ? min(1.0, u * 3.0) : 1.0;
    }
  } else if (!inCur) { gl_Position = vec4(2.0, 2.0, 2.0, 1.0); return; }
  if (winA <= 0.001 || winS <= 0.001) { gl_Position = vec4(2.0, 2.0, 2.0, 1.0); return; }
  if ((flags & 16u) != 0u || alpha <= 0.001) { gl_Position = vec4(2.0, 2.0, 2.0, 1.0); return; }

  // ---- anatomy polish: explosion, cut plane, fine level (16 §2.4–2.5)
  vec4 ax = texelFetch(uAux, c, 0) * 255.0;
  int axz = int(ax.z + 0.5);
  int part = axz & 15;
  float cav = float((axz >> 4) & 15) / 15.0;
  int region = int(ax.w + 0.5);
  bool isStruct = (flags & 1024u) != 0u;
  float anatA = 1.0;
  float edge = 0.0;
  vec3 rest = pos.xyz;
  if ((flags & 16384u) != 0u) {
    // the inside: only within the slab around the cut plane, laid onto it (the cut face)
    float sd = dot(uSection.xyz, rest) - uSection.w;
    if (uSectionOn.x <= 0.001 || abs(sd) > uSectionOn.y) { gl_Position = vec4(2.0, 2.0, 2.0, 1.0); return; }
    rest -= uSection.xyz * (sd + 0.004);
    anatA = uSectionOn.x;
  } else if (uSectionOn.x > 0.001 && part >= 1 && part <= 6) {
    // only the brain is cut (lobes, cerebellum); brainstem, cord and nerves stay whole
    float sd = dot(uSection.xyz, rest) - uSection.w;
    if (sd > 0.0) {
      anatA = 1.0 - uSectionOn.x;
      if (anatA <= 0.001) { gl_Position = vec4(2.0, 2.0, 2.0, 1.0); return; }
    } else {
      edge = exp(-sd * sd / (0.5 * uSectionOn.y * uSectionOn.y)) * uSectionOn.x;
      // what stays of the brain steps back, so the cut face reads in front of it (light adds up)
      anatA = 1.0 - 0.55 * uSectionOn.x * (1.0 - edge);
    }
  }
  if ((flags & 8192u) != 0u) {
    // the fine level: there only as far as the camera is near
    anatA *= uAnat.z;
    if (anatA <= 0.001) { gl_Position = vec4(2.0, 2.0, 2.0, 1.0); return; }
  }
  vec3 wpos = rest + (uExplode > 0.0001 ? explodeOffset(part, pos.z, uExplode) : vec3(0.0));

  vec4 clip = uViewProj * vec4(wpos, 1.0);
  vDepth = clip.w;
  // behind the tissue: fade with its opacity (points on the surface pass, they sit just above it)
  float occ = 1.0;
#ifndef PICK
  if (uTissueOcc > 0.002 && clip.w > 0.0) {
    vec2 spx = (clip.xy / clip.w * 0.5 + 0.5) * uViewport;
    float zt = texelFetch(uTissueDepth, ivec2(clamp(spx, vec2(0.0), uViewport - 1.0)), 0).r;
    float zp = clip.z / clip.w * 0.5 + 0.5;
    if (zp > zt + 0.00002) occ = 1.0 - 0.88 * uTissueOcc;
  }
#endif
  vec4 clipPrev = uViewProj * vec4(wpos - vel.xyz * (1.0 / 60.0), 1.0);
  vec2 sv = (clip.xy / clip.w - clipPrev.xy / clipPrev.w) * 0.5 * uViewport;
  float speedPx = length(sv);
  // streaks at most 3× long: longer ones smeared the flight into haze (critic round 3)
  float stretch = 1.0 + min(uStretch * speedPx / 8.0, 2.0);
  vec2 dir = speedPx > 0.01 ? sv / speedPx : vec2(1.0, 0.0);
  // a tracer in the trail pass: its way since the last frame on screen (device px)
  vec2 trailSv = vec2(0.0);
  if (uTracer == 2) {
    vec4 cp = uViewProj * vec4(wpos - vel.xyz * uTrailDt, 1.0);
    trailSv = (clip.xy / clip.w - cp.xy / max(cp.w, 1e-4)) * 0.5 * uViewport;
    float l = length(trailSv);
    // a jump (a restart of the comet, a cut of the camera) is not a way travelled
    if (l > 120.0 * uDpr) trailSv = vec2(0.0);
    dir = l > 0.01 ? trailSv / l : vec2(1.0, 0.0);
    stretch = 1.0;
  }

  // size (09 §1.9): base × attribute × perspective; below 1.2 px fade instead of shrinking
  float persp = clamp(uFocal / max(clip.w, 1e-4), 0.5, 3.0);
  float sizePx = uBaseSize * max(sd.x, 0.05) * persp * uSizeScale * winS;
  int oid = int(m.x);
  // near, a data node of the anatomy is a neuron body with short dendrites (16 §2.4): its sprite grows
  // to hold them, the body itself keeps its size (Points FS)
  vNeuron = vec2(isStruct ? 0.0 : uAnat.z * uAnat.w, hash01(m.x ^ 0x27d4eb2du) * 6.2831853);
  sizePx *= 1.0 + 1.6 * vNeuron.x;
  // near, the structure's nodes grow with the zoom so the close surface stays dense (fine level)
  if (isStruct) sizePx *= mix(1.0, uZoomGain, 0.65 * uAnat.z);
  bool lift = uHoverRegion > 0 && region == uHoverRegion;
  if (lift && !isStruct) sizePx *= 1.18;
  bool hover = oid == uHover;
  bool sel = oid == uSelected || (flags & 1u) != 0u;
  if (hover || sel) sizePx *= 1.9;
  if (oid == uSelected) sizePx *= uSelPop.x;
  if ((flags & 4u) != 0u) sizePx *= 1.4 * (1.0 + 0.15 * sin(6.2831853 * uTime / 2.4));
  // search: the state switches when the wave front passes the particle
  float sx = (clip.x / clip.w * 0.5 + 0.5) * uViewport.x;
  float hl = texelFetch(uHighlight, c, 0).r;
  // the state switches across a soft 60-px front, not a hard edge (09 §9.9)
  float passAmt = uWaveOn < 0.5 ? 1.0 : clamp((uWaveX - sx) / (60.0 * uDpr) + 0.5, 0.0, 1.0);
  float searchDim = 1.0;
  float searchBright = 1.0;
  float a0 = uAlpha0;
  passAmt *= uSearchOn;
  if (passAmt > 0.0) {
    // hits are few, so the density rule (α₀ for tens of thousands of overlapping points) does not apply
    // to them: they stand at full opacity, ×1.25 size and ×1.6 brightness; the rest steps back but
    // stays readable as context (critic: the canvas went black and the hits did not show)
    if (hl > 0.0) {
      sizePx = mix(sizePx, max(sizePx * 1.25, 3.0), passAmt);
      searchBright = mix(1.0, 1.6, passAmt);
      a0 = mix(uAlpha0, max(uAlpha0, 0.85), passAmt);
    } else { searchDim = mix(1.0, 0.35, passAmt); }
  }
  float waveGlow = uWaveOn > 0.5 ? 0.4 * exp(-pow((sx - uWaveX) / (60.0 * uDpr), 2.0)) : 0.0;
  float fade = 1.0;
  if (sizePx < 1.2) { fade = (sizePx / 1.2) * (sizePx / 1.2); sizePx = 1.2; }
#ifdef PICK
  if ((flags & 1024u) != 0u) { gl_Position = vec4(2.0, 2.0, 2.0, 1.0); return; } // structure is not data
  sizePx = max(sizePx, uPickMin);
  stretch = 1.0;
  vOid = m.x;
#endif
  sizePx *= uDpr * 0.5;               // sizes are diameters (09 §1.9); the quad spans ±half
  float trailW = 1.0;
  if (uTracer == 2) {
    // the streak spans the way from the last frame's place to this one: centred half way back, as long
    // as the way plus the sprite; each pixel it passes gets about one sprite's light in all
    float way = length(trailSv);
    stretch = 1.0 + way / (2.0 * sizePx);
    clip.xy -= trailSv / uViewport * clip.w;
    trailW = max(way / (2.0 * sizePx + way), uTrailFloor);
  }

#ifdef SPRITE_POINT
  gl_Position = clip;
  gl_PointSize = 2.0 * sizePx * stretch;
  vAxis = vec3(dir, 1.0 / stretch);
#else
  vec2 offset = dir * aCorner.x * sizePx * stretch + vec2(-dir.y, dir.x) * aCorner.y * sizePx;
  gl_Position = clip + vec4(offset / uViewport * 2.0 * clip.w, 0.0, 0.0);
  vUv = aCorner;
#endif
#ifdef PICK
  // only the few pixels around the cursor are read: they fill the whole (tiny) target, and everything
  // else is clipped away before the GPU lists or draws it
  gl_Position.xy = (gl_Position.xy - uPickWindow.xy * gl_Position.w) * uPickWindow.zw;
#endif

  // colour from the palette LUT (row 0), morphable A -> B
  uint ca = m.y & 255u;
  uint cb = (m.y >> 8) & 255u;
  vec3 colA = texelFetch(uPalette, ivec2(int(ca), 0), 0).rgb;
  vec3 colB = texelFetch(uPalette, ivec2(int(cb), 0), 0).rgb;
  vec3 col = mix(colA, colB, uColorMix);

  // twinkle (09 §1.9): slow sine per particle plus a rare flash
  float h1 = hash01(m.x);
  float h2 = hash01(m.x ^ 0x5bd1e995u);
  float omega = 0.4 + h1;
  float bright = 1.0 + uTwinkle * sin(uTime * omega + h2 * 6.2831853);
  float slot = floor(uTime + h2);
  if (uFlash > 0.0 && hash01(m.x ^ uint(slot) * 2654435761u) < uFlash && fract(uTime + h2) < 0.2) bright *= 2.0;
  bright += vel.w;
  if ((flags & 4u) != 0u) bright *= 1.0 + 0.15 * sin(6.2831853 * uTime / 2.4) * uLessonPulse;
  if (hover || sel) bright *= 1.8;
  // the anatomy's hubs (flag 512): the points of light the start film hands over stay lit in the app
  // a point that was a hub before the morph (flag 2048) eases from 2.2× to its new brightness on its own
  // morph curve (critic round 3: the crown's bright hubs went out in one frame at every morph start)
  float hubNow = (flags & 512u) != 0u ? 2.2 : 1.0;
  if ((flags & 2048u) != 0u) {
    float tauH = max(0.0, uTime - uMorphT0 - sd.y);
    hubNow = mix(2.2, hubNow, 1.0 - (1.0 + 9.0 * tauH) * exp(-9.0 * tauH));
  }
  bright *= hubNow;
  if (oid == uSelected) bright *= uSelPop.y;
  float dim = ((flags & 8u) != 0u ? 0.25 : 1.0) * searchDim;
  bright *= searchBright * (1.0 + waveGlow);

  // a streak spreads its light over its length; dividing by √stretch keeps flying swarms visible
  // (dividing by the full stretch left a 6× streak at 1/6 brightness: the morph read as fog)
  float layerA = (flags & 1024u) != 0u ? uStructure : uMind;
#ifndef PICK
  if (uAnat.w > 0.0) {
    // light and depth of the nodes (16 §2.4): furrows darker, crests brighter, a cool rim where the
    // surface turns away from the eye, the far side of the brain dimmer; the region under the cursor
    // lifts with a stronger rim (16 §2.5)
    float lit = 1.0;
    if (ax.x + ax.y > 0.5) {
      vec3 nrm = octDecode(ax.xy / 255.0);
      vec3 toEye = normalize(uEye - wpos);
      float ndv = dot(nrm, toEye);
      float rim = pow(1.0 - abs(ndv), 3.0);
      float far = ndv < 0.0 ? 0.6 : 1.0;
      float furrow = isStruct ? 1.0 - uAnat.y * cav * 0.8 + uAnat.y * 0.18 * (1.0 - cav) : 1.0;
      lit = furrow * far * (1.0 + uAnat.x * rim * (lift ? 2.6 : isStruct ? 1.0 : 0.5));
    }
    if (lift) lit *= 1.35;
    // the cerebellum's folia: fine parallel arcs as the camera comes near
    if (part == 6) {
      float fol = 0.5 + 0.5 * sin(length(rest - vec3(0.42, -0.45, 0.0)) * 120.0);
      lit *= mix(1.0, 0.4 + 1.0 * fol, 0.85 * uAnat.z);
      if (isStruct && (flags & 8192u) == 0u) lit *= 1.0 - 0.3 * uAnat.z;
    }
    // the cut's edge glows a little, so the face reads as a cut
    lit *= 1.0 + 0.9 * edge;
    // depth: what lies far behind the focus steps back
    lit *= clamp(1.12 - 0.22 * (clip.w - uFocal) / max(uFocal, 1e-3), 0.6, 1.15);
    bright *= mix(1.0, lit, uAnat.w);
  }
#endif
  layerA *= anatA;
  vColor = vec4(col * bright, a0 * alpha * fade * dim * occ * layerA * winA);
  vColor *= uTracer == 2 ? trailW : 1.0 / sqrt(stretch);
#ifndef PICK
  // a sprite that adds exactly nothing (its layer is faded out: the structure nodes in every form but
  // Anatomy) is not handed to the rasteriser at all
  if (vColor.a <= 0.0) gl_Position = vec4(2.0, 2.0, 2.0, 1.0);
#endif
}`

const FS = /* glsl */ `#version 300 es
precision highp float;
#ifdef SPRITE_POINT
flat in vec3 vAxis;
#else
in vec2 vUv;
#endif
in vec4 vColor;
in float vDepth;
flat in vec2 vNeuron;
uniform vec2 uInk;                      // x 1 = ink (light themes, 09 §1.9), y camera distance
layout(location = 0) out vec4 oColor;   // RGBA16F, additive; alpha = Σ a, the weight of the mean depth
layout(location = 1) out vec4 oDepthW;  // R16F, additive: depth · a for the DOF pass (only while it runs)
void main() {
#ifdef SPRITE_POINT
  // gl_PointCoord runs downwards; the disc coordinate of the triangle form runs along the streak (x)
  // and across it (y), in units of the radius
  vec2 pc = vec2(gl_PointCoord.x * 2.0 - 1.0, 1.0 - gl_PointCoord.y * 2.0);
  vec2 vUv = vec2(dot(pc, vAxis.xy), dot(pc, vec2(-vAxis.y, vAxis.x)) / vAxis.z);
#endif
  float d2 = dot(vUv, vUv);
  if (d2 > 1.0) discard;
  // a neuron body (16 §2.4): the sprite grew by g, so the body keeps its size, and five short dendrites
  // leave it, fading out along their length
  float g = 1.0 + 1.6 * vNeuron.x;
  float core = exp(-d2 * 9.0 * g * g);
  float halo = exp(-d2 * 2.2 * g * g) * 0.18;
  if (vNeuron.x > 0.001) {
    float r = sqrt(d2);
    float ang = atan(vUv.y, vUv.x);
    float rays = pow(max(0.0, cos(3.0 * ang + vNeuron.y)), 30.0) + 0.7 * pow(max(0.0, cos(2.0 * ang + 1.7 * vNeuron.y + 1.0)), 40.0);
    core += vNeuron.x * 0.3 * rays * smoothstep(0.75, 0.15, r) * smoothstep(0.06, 0.2, r);
  }
  float a = (core + halo) * vColor.a;
  if (uInk.x > 0.5) {
    // ink on paper (09 §1.9, 14 §4.1): a dark core with no halo, mixed "over" the paper, and a slight
    // darkening by depth instead of glow — near points stronger, far ones paler
    float near = clamp(1.0 - 0.45 * (vDepth - uInk.y) / max(uInk.y, 1e-3), 0.55, 1.25);
    // ink needs more cover than light needs brightness: a dark dot on paper reads only when it is opaque
    a = min(1.0, (core * 2.2 + halo * 0.4) * vColor.a * near);
  }
  oColor = vec4(vColor.rgb * a, a);
  oDepthW = vec4(vDepth * a, a, 0.0, 0.0);
}`

export interface PointUniforms {
  viewProj: Mat4
  viewport: [number, number]
  dpr: number
  baseSize: number
  stretch: number
  time: number
  morphT0: number
  alpha0: number
  focal: number
  twinkle: number
  flash: number
  colorMix: number
  lessonPulse: number
  timeWindow: [number, number]
  timeWindowPrev: [number, number]
  windowMix: number
  windowMode: number
  searchOn: number
  waveX: number
  waveOn: number
  sizeScale: number
  hover: number
  selected: number
  selPop: [number, number]
  tissueOcc: number
  mind: number
  structure: number
  /** largest size multiplier of any sprite on screen (meta, from and to of a size morph) */
  sizeMax: number
  /** 1 = ink: premultiplied "over" instead of additive light (light themes) */
  ink?: number
  /** anatomy polish (16 §2.4–2.5); absent = off */
  anat?: AnatUniforms
  /** Trails (D-116): 0 every point (default), 1 all but the tracers, 2 only the tracers as streaks */
  tracer?: number
  /** the flow's tracer share (Sim uFlowShare), for the tracer test */
  flowShare?: number
  /** trail pass: seconds of simulation since the last frame (streak length) */
  trailDt?: number
  /** trail pass: 1 − the trail's decay this frame (the least light a still tracer leaves) */
  trailFloor?: number
}

/** The anatomy polish's uniforms (Engine.anatomy). */
export interface AnatUniforms {
  eye: [number, number, number]
  /** rim, furrows, fine level, polish on */
  look: [number, number, number, number]
  /** cut plane: normal xyz, offset */
  section: [number, number, number, number]
  /** cut on 0..1, slab half thickness */
  sectionOn: [number, number]
  explode: number
  hoverRegion: number
  /** start distance / distance (1–3) */
  zoomGain?: number
}

const ANAT_OFF: AnatUniforms = {
  eye: [0, 0, 4],
  look: [0, 0, 0, 0],
  section: [0, 0, 1, 1e6],
  sectionOn: [0, 0.05],
  explode: 0,
  hoverRegion: 0,
}

/** Set the anatomy uniforms and the per-node bytes (texture unit `unit`) on `p` (points and picking). */
export function setAnat(
  gl: WebGL2RenderingContext,
  p: Program,
  aux: Tex | null,
  unit: number,
  a?: AnatUniforms,
): void {
  const u = a ?? ANAT_OFF
  gl.activeTexture(gl.TEXTURE0 + unit)
  gl.bindTexture(gl.TEXTURE_2D, aux?.tex ?? null)
  gl.uniform1i(p.u['uAux'] ?? null, unit)
  gl.uniform3fv(p.u['uEye'] ?? null, u.eye)
  gl.uniform4fv(p.u['uAnat'] ?? null, aux === null ? [0, 0, 0, 0] : u.look)
  gl.uniform4fv(p.u['uSection'] ?? null, u.section)
  gl.uniform2fv(p.u['uSectionOn'] ?? null, aux === null ? [0, 0.05] : u.sectionOn)
  gl.uniform1f(p.u['uExplode'] ?? null, aux === null ? 0 : u.explode)
  gl.uniform1i(p.u['uHoverRegion'] ?? null, u.hoverRegion)
  gl.uniform1f(p.u['uZoomGain'] ?? null, u.zoomGain ?? 1)
}

/** The largest point size (device px, a point's side) any sprite can reach with these uniforms: every
 *  factor of POINTS_VS at its maximum — perspective 3, the time-window pop 1.3, hover or selection
 *  1.9, the selection pop, a lesson's pulse 1.4 × 1.15, a search hit 1.25 (at least 3 px) — times the
 *  longest streak (3). Above the GPU's point size limit the frame draws triangles instead, so a sprite
 *  never loses its shape to the limit. */
export function spriteBound(u: PointUniforms): number {
  const d =
    u.baseSize *
    Math.max(u.sizeMax, 0.05) *
    3 *
    u.sizeScale *
    1.3 *
    1.9 *
    Math.max(1, u.selPop[0]) *
    1.4 *
    1.15 *
    // the fine level: neuron bodies (×2.6) and grown structure nodes (×2.3)
    (u.anat === undefined ? 1 : 1 + 1.6 * u.anat.look[2])
  const stretch = u.stretch > 0 ? 3 : 1
  return 2 * Math.max(d * 1.25, 3, 1.2) * u.dpr * 0.5 * stretch
}

export class Points {
  private tri: Program
  private point: Program
  private vao: WebGLVertexArrayObject
  /** the GPU's largest point (side in px); 0 = points are never used */
  private maxPoint: number
  /** whether the last frame was drawn as points (diagnostics, tests) */
  asPoints = false
  constructor(private gl: WebGL2RenderingContext) {
    this.tri = program(gl, POINTS_VS, FS, 'points')
    const def = (src: string): string =>
      src.replace('#version 300 es\n', '#version 300 es\n#define SPRITE_POINT\n')
    this.point = program(gl, def(POINTS_VS), def(FS), 'points.point')
    const range = gl.getParameter(gl.ALIASED_POINT_SIZE_RANGE) as Float32Array | null
    this.maxPoint = range?.[1] ?? 0
    this.vao = gl.createVertexArray() // no attributes: everything comes from the vertex number
  }

  /** Delete what this object made (the engine is disposed). */
  dispose(): void {
    this.gl.deleteProgram(this.tri.prog)
    this.gl.deleteProgram(this.point.prog)
    this.gl.deleteVertexArray(this.vao)
  }

  draw(
    count: number,
    tex: {
      pos: Tex
      vel: Tex
      meta: Tex
      tA: Tex
      tB: Tex
      palette: Tex
      highlight: Tex
      tissueDepth: WebGLTexture | null
      aux?: Tex | null
    },
    u: PointUniforms,
  ): void {
    const gl = this.gl
    // the trail pass draws streaks as long as a frame's way: triangles hold them tight (a point's
    // square would be as wide as it is long)
    this.asPoints = (u.tracer ?? 0) !== 2 && spriteBound(u) <= this.maxPoint
    const p = this.asPoints ? this.point : this.tri
    gl.useProgram(p.prog)
    bindTex(gl, 0, tex.pos, p.u['uPos'])
    bindTex(gl, 1, tex.vel, p.u['uVel'])
    bindTex(gl, 2, tex.meta, p.u['uMeta'])
    bindTex(gl, 3, tex.tA, p.u['uTA'])
    bindTex(gl, 4, tex.tB, p.u['uTB'])
    bindTex(gl, 5, tex.palette, p.u['uPalette'])
    bindTex(gl, 6, tex.highlight, p.u['uHighlight'])
    gl.activeTexture(gl.TEXTURE7)
    gl.bindTexture(gl.TEXTURE_2D, tex.tissueDepth)
    gl.uniform1i(p.u['uTissueDepth'] ?? null, 7)
    gl.uniform1f(p.u['uTissueOcc'] ?? null, tex.tissueDepth === null ? 0 : u.tissueOcc)
    gl.uniform1f(p.u['uMind'] ?? null, u.mind)
    gl.uniform1f(p.u['uStructure'] ?? null, u.structure)
    gl.uniform2fv(p.u['uTimeWindow'] ?? null, u.timeWindow)
    gl.uniform2fv(p.u['uTimeWindowPrev'] ?? null, u.timeWindowPrev)
    gl.uniform1f(p.u['uWindowMix'] ?? null, u.windowMix)
    gl.uniform1f(p.u['uWindowMode'] ?? null, u.windowMode)
    gl.uniform1f(p.u['uSearchOn'] ?? null, u.searchOn)
    gl.uniform1f(p.u['uWaveX'] ?? null, u.waveX)
    gl.uniform1f(p.u['uWaveOn'] ?? null, u.waveOn)
    gl.uniformMatrix4fv(p.u['uViewProj'] ?? null, false, u.viewProj)
    gl.uniform2fv(p.u['uViewport'] ?? null, u.viewport)
    gl.uniform1f(p.u['uDpr'] ?? null, u.dpr)
    gl.uniform1f(p.u['uBaseSize'] ?? null, u.baseSize)
    gl.uniform1f(p.u['uStretch'] ?? null, u.stretch)
    gl.uniform1f(p.u['uTime'] ?? null, u.time)
    gl.uniform1f(p.u['uMorphT0'] ?? null, u.morphT0)
    gl.uniform1f(p.u['uAlpha0'] ?? null, u.alpha0)
    gl.uniform1f(p.u['uFocal'] ?? null, u.focal)
    gl.uniform1f(p.u['uTwinkle'] ?? null, u.twinkle)
    gl.uniform1f(p.u['uFlash'] ?? null, u.flash)
    gl.uniform1f(p.u['uColorMix'] ?? null, u.colorMix)
    gl.uniform1f(p.u['uLessonPulse'] ?? null, u.lessonPulse)
    gl.uniform1f(p.u['uSizeScale'] ?? null, u.sizeScale)
    gl.uniform1i(p.u['uHover'] ?? null, u.hover)
    gl.uniform1i(p.u['uSelected'] ?? null, u.selected)
    gl.uniform2fv(p.u['uSelPop'] ?? null, u.selPop)
    gl.uniform2f(p.u['uInk'] ?? null, u.ink ?? 0, u.focal)
    gl.uniform1i(p.u['uTracer'] ?? null, u.tracer ?? 0)
    gl.uniform1f(p.u['uFlowShare'] ?? null, u.flowShare ?? 0)
    gl.uniform1f(p.u['uTrailDt'] ?? null, u.trailDt ?? 0)
    gl.uniform1f(p.u['uTrailFloor'] ?? null, u.trailFloor ?? 1)
    setAnat(gl, p, tex.aux ?? null, 8, u.anat)
    gl.enable(gl.BLEND)
    if ((u.ink ?? 0) > 0.5) gl.blendFunc(gl.ONE, gl.ONE_MINUS_SRC_ALPHA)
    else gl.blendFunc(gl.ONE, gl.ONE)
    gl.bindVertexArray(this.vao)
    const mode = this.asPoints ? gl.POINTS : gl.TRIANGLES
    const verts = this.asPoints ? 1 : SPRITE_VERTS
    const per = Math.ceil(count / POINT_PASSES)
    for (let first = 0; first < count; first += per) {
      // a flush ends the GPU's pass: the next batch starts a pass (and a primitive list) of its own
      if (first > 0) gl.flush()
      gl.drawArrays(mode, first * verts, Math.min(per, count - first) * verts)
    }
    gl.bindVertexArray(null)
    gl.disable(gl.BLEND)
  }
}
