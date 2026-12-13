// The cortex motion film (docs/reviews/phase12_motion.md): one canvas, drawn as a pure function of the frame
// number — no wall clock, no requestAnimationFrame, one fixed seed — so every render of a frame gives
// the same picture. The recorder (render.mjs) calls `__motion.frame(n)` and captures the canvas.
//
// Shots follow the beat grid of the film's own track (128 BPM, one beat = 0.46875 s). The real CORTEX
// pictures (answer lines, sources, lesson card, Pulse tiles, the brain, the seal, the nervous-system
// flight and its camera) come from capture.mjs; the particle C comes from logo/cortex-logo.svg.

import { B, CUTS, DURATION, FPS } from "./timeline.mjs";

const Q = new URLSearchParams(location.search);
const W = Number(Q.get("w") ?? 1920);
const H = Number(Q.get("h") ?? 1080);
const P = H > W; // portrait

const VIOLET = "#7b5cff";
const LILAC = "#b266ff";
const PINK = "#ff3b6b";
const INK = "#f3f0ff";

const cv = document.getElementById("c");
cv.width = W;
cv.height = H;
const ctx = cv.getContext("2d", { alpha: false });

// ------------------------------------------------------------------ small tools
function rng(seed) {
  let a = seed >>> 0;
  return () => {
    a = (a + 0x6d2b79f5) >>> 0;
    let t = a;
    t = Math.imul(t ^ (t >>> 15), t | 1);
    t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}
const clamp = (x, a = 0, b = 1) => Math.min(b, Math.max(a, x));
const lerp = (a, b, u) => a + (b - a) * u;
const seg = (t, a, b) => clamp((t - a) / (b - a));
const sstep = (a, b, t) => {
  const u = seg(t, a, b);
  return u * u * (3 - 2 * u);
};
const eOut3 = (u) => 1 - (1 - u) ** 3;
const eIn3 = (u) => u * u * u;
const eInOut3 = (u) => (u < 0.5 ? 4 * u * u * u : 1 - (-2 * u + 2) ** 3 / 2);
const eOutExpo = (u) => (u >= 1 ? 1 : 1 - 2 ** (-10 * u));
const eInExpo = (u) => (u <= 0 ? 0 : 2 ** (10 * u - 10));
const eOutBack = (u, s = 1.7) => 1 + (s + 1) * (u - 1) ** 3 + s * (u - 1) ** 2;
const eInOutSine = (u) => -(Math.cos(Math.PI * u) - 1) / 2;
const mk = (w, h) => {
  const c = document.createElement("canvas");
  c.width = Math.max(1, Math.ceil(w));
  c.height = Math.max(1, Math.ceil(h));
  return [c, c.getContext("2d")];
};
const font = (wt, px) => `${wt} ${px}px Inter`;
const hexRgb = (h) => [
  parseInt(h.slice(1, 3), 16),
  parseInt(h.slice(3, 5), 16),
  parseInt(h.slice(5, 7), 16),
];
const rgba = (h, a) => {
  const [r, g, b] = hexRgb(h);
  return `rgba(${r},${g},${b},${a})`;
};

function glow(c, x, y, r, color, a) {
  if (a <= 0 || r <= 0) return;
  const g = c.createRadialGradient(x, y, 0, x, y, r);
  g.addColorStop(0, rgba(color, a));
  g.addColorStop(0.35, rgba(color, a * 0.45));
  g.addColorStop(1, rgba(color, 0));
  c.fillStyle = g;
  c.fillRect(x - r, y - r, r * 2, r * 2);
}

function roundRect(c, x, y, w, h, r) {
  c.beginPath();
  c.roundRect(x, y, w, h, r);
}

// ------------------------------------------------------------------ assets
const A = {};
const img = (src) =>
  new Promise((res, rej) => {
    const i = new Image();
    i.onload = () => res(i);
    i.onerror = () => rej(new Error(`missing ${src}`));
    i.src = src;
  });

/** The particle C: [x, y, r, [r,g,b], alpha] in units of the C's height, centred on its box. */
let CM = [];
let SPARK = [0, 0];
const NERV = { frames: [], cams: [], geo: null };

async function load() {
  await Promise.all(
    [400, 500, 600, 700, 800, 900].map((w) => document.fonts.load(font(w, 40))),
  );
  const cm = await (await fetch("/data/cmark.json")).json();
  const xs = cm.dots.map((d) => d[0]);
  const ys = cm.dots.map((d) => d[1]);
  const x0 = Math.min(...xs);
  const x1 = Math.max(...xs);
  const y0 = Math.min(...ys);
  const y1 = Math.max(...ys);
  const hgt = y1 - y0;
  const cx = (x0 + x1) / 2;
  const cy = (y0 + y1) / 2;
  CM = cm.dots.map(([x, y, r, col, a]) => [
    (x - cx) / hgt,
    (y - cy) / hgt,
    r / hgt,
    col,
    a,
  ]);
  SPARK = [(cm.spark[0] - cx) / hgt, (cm.spark[1] - cy) / hgt];
  A.cAspect = (x1 - x0) / hgt;
  const names = [
    "research-line1",
    "research-line2",
    "research-src1",
    "research-src2",
    "research-answerHead",
    "research-sourcesHead",
    "lessons-lesson",
    "pulse-entries",
    "pulse-work",
    "pulse-growth",
    "pulse-ledger",
    "pulse-hero",
    "brain-0120",
    "seal-0180",
  ];
  await Promise.all(
    names.map(async (n) => (A[n] = await img(`/assets/${n}.png`))),
  );
  NERV.cams = await (await fetch("/assets/nervous-cameras.json")).json();
  NERV.geo = await (await fetch("/assets/nervous-geometry.json")).json();
  NERV.frames = await Promise.all(
    NERV.cams.map((c) =>
      img(`/assets/nervous-${String(c.f).padStart(4, "0")}.jpg`),
    ),
  );
  prepare();
}

// ------------------------------------------------------------------ prepared sprites
const SPR = {};
function prepare() {
  // grain: four tiles of seeded noise
  const r = rng(0x9a1);
  SPR.grain = [0, 1, 2, 3].map(() => {
    const [c, x] = mk(256, 256);
    const d = x.createImageData(256, 256);
    for (let i = 0; i < d.data.length; i += 4) {
      const v = 128 + (r() + r() + r() - 1.5) * 120;
      d.data[i] = d.data[i + 1] = d.data[i + 2] = v;
      d.data[i + 3] = 255;
    }
    x.putImageData(d, 0, 0);
    return c;
  });
  // a soft dot
  SPR.dot = {};
  for (const col of [INK, VIOLET, LILAC, PINK, "#ffffff", "#cbbcff"]) {
    const [c, x] = mk(64, 64);
    const g = x.createRadialGradient(32, 32, 0, 32, 32, 32);
    g.addColorStop(0, rgba("#ffffff", 1));
    g.addColorStop(0.12, rgba(col, 1));
    g.addColorStop(0.4, rgba(col, 0.25));
    g.addColorStop(1, rgba(col, 0));
    x.fillStyle = g;
    x.fillRect(0, 0, 64, 64);
    SPR.dot[col] = c;
  }
  // the mini C marks of the mark grid (dark and light versions)
  SPR.miniC = miniC(false);
  SPR.miniCLight = miniC(true);
  prepareRemember();
  prepareTunnel();
  prepareVortex();
}

function miniC(light) {
  const s = 128;
  const [c, x] = mk(s, s);
  const k = s * 0.66;
  for (const [px, py, pr, col, a] of CM) {
    x.fillStyle = light
      ? `rgba(98,64,230,${Math.min(1, a + 0.35)})`
      : `rgba(${col[0]},${col[1]},${col[2]},${Math.min(1, a + 0.25)})`;
    x.beginPath();
    x.arc(
      s / 2 - 6 + px * k,
      s / 2 + py * k,
      Math.max(1.1, pr * k * 3.2),
      0,
      Math.PI * 2,
    );
    x.fill();
  }
  const sx = s / 2 - 6 + SPARK[0] * k;
  const sy = s / 2 + SPARK[1] * k;
  glow(x, sx, sy, 14, PINK, 0.8);
  x.fillStyle = PINK;
  x.beginPath();
  x.arc(sx, sy, 3.2, 0, Math.PI * 2);
  x.fill();
  return c;
}

// ------------------------------------------------------------------ the particle C
/** Draw the C (its particles at their targets) with centre (cx, cy) and height `size`. */
function drawC(c, cx, cy, size, t, o = {}) {
  const a = o.alpha ?? 1;
  const shimmer = o.shimmer ?? 1;
  c.save();
  c.globalCompositeOperation = "lighter";
  for (let i = 0; i < CM.length; i++) {
    const [px, py, pr, col, al] = CM[i];
    const w = Math.sin(t * 2.3 + i * 1.7) * 0.0025 * shimmer;
    const x = cx + (px + w) * size;
    const y = cy + (py + Math.cos(t * 1.9 + i) * 0.0025 * shimmer) * size;
    const rr = Math.max(1.0, pr * size * 1.75);
    c.fillStyle = `rgba(${col[0]},${col[1]},${col[2]},${Math.min(1, al * a * 1.1)})`;
    c.beginPath();
    c.arc(x, y, rr, 0, Math.PI * 2);
    c.fill();
  }
  c.restore();
  if (o.spark !== false)
    drawSpark(
      c,
      cx + SPARK[0] * size,
      cy + SPARK[1] * size,
      size / 560,
      o.sparkAlpha ?? a,
      o.sparkBoost ?? 0,
    );
}

/** The pink spark with its glow; `s` = size of one logo unit (the SVG's 1024 box). */
function drawSpark(c, x, y, s, a, boost = 0) {
  if (a <= 0) return;
  c.save();
  c.globalCompositeOperation = "lighter";
  glow(c, x, y, (70 + 160 * boost) * s * 1.4, PINK, 0.9 * a);
  glow(c, x, y, 26 * s * (1 + boost), "#ff7a9a", 0.9 * a);
  c.restore();
  c.fillStyle = rgba(PINK, a);
  c.beginPath();
  c.arc(x, y, 13 * s, 0, Math.PI * 2);
  c.fill();
  c.fillStyle = rgba("#ffffff", a);
  c.beginPath();
  c.arc(x, y, 5 * s, 0, Math.PI * 2);
  c.fill();
}

// the lockup: C + "cortex" (cor bold, tex regular), centred as a whole
function lockup(F) {
  ctx.font = font(700, F);
  ctx.letterSpacing = `${-0.035 * F}px`;
  const wCor = ctx.measureText("cor").width;
  ctx.font = font(400, F);
  const wTex = ctx.measureText("tex").width;
  ctx.letterSpacing = "0px";
  if (P) {
    // portrait: the C above the word, both centred
    const cH = F * 2.25;
    const cy = H / 2 - F * 0.75;
    return {
      cx: W / 2 - cH * 0.06,
      cy,
      cH,
      textX: W / 2 - (wCor + wTex) / 2,
      base: cy + cH * 0.5 + F * 1.0,
      wCor,
      wTex,
      F,
    };
  }
  const cH = F * 1.32;
  const cW = cH * A.cAspect;
  const gap = F * 0.16;
  const total = cW + gap + wCor + wTex;
  const x0 = W / 2 - total / 2;
  return {
    cx: x0 + cW / 2,
    cy: H / 2,
    cH,
    textX: x0 + cW + gap,
    base: H / 2 + F * 0.36,
    wCor,
    wTex,
    F,
    total,
  };
}

function drawWordmark(c, L, t0, t, o = {}) {
  const letters = [..."cortex"];
  let x = L.textX;
  const base = L.base;
  for (let i = 0; i < letters.length; i++) {
    const wt = i < 3 ? 700 : 400;
    c.font = font(wt, L.F);
    c.letterSpacing = `${-0.035 * L.F}px`;
    const w = c.measureText(letters[i]).width;
    const u = seg(t, t0 + i * 0.045, t0 + i * 0.045 + 0.22);
    if (u > 0) {
      const e = eOut3(u);
      c.save();
      c.globalAlpha = e * (o.alpha ?? 1);
      if (u < 1) c.filter = `blur(${(1 - e) * 10}px)`;
      c.fillStyle = o.color ?? "#ffffff";
      c.fillText(letters[i], x, base + (1 - e) * L.F * 0.18);
      c.restore();
    }
    x += w;
  }
  c.letterSpacing = "0px";
}

// ------------------------------------------------------------------ backgrounds and post
function bgBlack(c, glowA = 0.18, gx = W / 2, gy = H / 2) {
  c.fillStyle = "#030206";
  c.fillRect(0, 0, W, H);
  glow(c, gx, gy, Math.max(W, H) * 0.7, "#3a2380", glowA);
}

// ------------------------------------------------------------------ shot 1: dust, vortex, collapse
const VX = { n: 0, p: [] };
let OMEGA = null;
function prepareVortex() {
  const r = rng(0xc0c7e);
  const R0 = Math.hypot(W, H) * 0.78;
  const dust = 1700;
  for (let i = 0; i < CM.length + dust; i++) {
    const isC = i < CM.length;
    const rr = Math.sqrt(r()) * 0.95 + 0.08;
    VX.p.push({
      c: isC,
      r0: rr * R0,
      rn: rr,
      th: r() * Math.PI * 2,
      s: isC ? 0.8 + r() * 1.6 : 0.5 + r() * 1.4,
      col: isC
        ? CM[i][3]
        : r() < 0.12
          ? hexRgb(PINK)
          : r() < 0.5
            ? hexRgb("#cbbcff")
            : hexRgb("#8f78ff"),
      al: isC ? 0.55 + 0.45 * CM[i][4] : 0.25 + r() * 0.6,
      st: 2.18 + r() * 0.2,
      tw: r() * 10,
      dx: (r() - 0.5) * 30,
      dy: (r() - 0.5) * 30,
    });
  }
  // angular travel of the swirl: integral of its speed (rad per unit), sampled at 1/1200 s
  OMEGA = new Float32Array(1200 * 3 + 2);
  let acc = 0;
  for (let k = 0; k < OMEGA.length; k++) {
    const s = k / 1200;
    const w = 0.12 + 7.5 * sstep(0.75, 2.3, s) ** 1.4;
    OMEGA[k] = acc;
    acc += w / 1200;
  }
}
const omega = (t) => OMEGA[clamp(Math.round(t * 1200), 0, OMEGA.length - 1)];

const TILT = -0.2;
const SQ = 0.58;
function vortexPos(p, i, t, cTarget) {
  const cx = W / 2;
  const cy = H / 2;
  const spin = 0.5 / (0.16 + p.rn);
  const th = p.th + omega(t) * spin;
  const r = p.r0 * (1 - 0.48 * eInOut3(seg(t, 0.85, 2.45)));
  const drift = 1 - seg(t, 0.6, 1.4);
  let x = Math.cos(th) * r + p.dx * Math.sin(t * 0.7 + p.tw) * drift;
  let y = Math.sin(th) * r * SQ + p.dy * Math.cos(t * 0.6 + p.tw) * drift;
  const ct = Math.cos(TILT);
  const st = Math.sin(TILT);
  [x, y] = [x * ct - y * st, x * st + y * ct];
  if (t < p.st) return [cx + x, cy + y, 1];
  const u = eInOut3(seg(t, p.st, p.st + 0.42));
  if (!p.c) {
    // dust is pulled into the core and goes out
    return [cx + x * (1 - u), cy + y * (1 - u), 1 - u];
  }
  const [tx, ty] = cTarget(i);
  const ra = Math.hypot(x, y);
  const aa = Math.atan2(y, x);
  const rb = Math.hypot(tx - cx, ty - cy);
  let ab = Math.atan2(ty - cy, tx - cx);
  while (ab < aa) ab += Math.PI * 2;
  const rr = lerp(ra, rb, u);
  const an = lerp(aa, ab, u);
  return [cx + Math.cos(an) * rr, cy + Math.sin(an) * rr, 1];
}

const C_BIG = () => (P ? W * 0.62 : H * 0.6);
function drawVortex(c, t) {
  bgBlack(c, 0.1 + 0.25 * sstep(0.8, 2.4, t));
  const size = C_BIG();
  const cTarget = (i) => [W / 2 + CM[i][0] * size, H / 2 + CM[i][1] * size];
  // core glow: pink spark at first, violet heat as the swirl speeds up
  c.save();
  c.globalCompositeOperation = "lighter";
  const heat = sstep(0.9, 2.3, t) * (1 - sstep(2.45, 2.8, t));
  glow(c, W / 2, H / 2, 420 * (0.6 + heat), "#6b4dff", 0.35 * heat);
  glow(
    c,
    W / 2,
    H / 2,
    160 + 40 * Math.sin(t * 5),
    PINK,
    0.32 * (1 - 0.6 * heat) * (1 - sstep(2.3, 2.6, t)),
  );
  c.restore();
  c.save();
  c.globalCompositeOperation = "lighter";
  c.lineCap = "round";
  const tau = 0.012 + 0.085 * sstep(0.8, 1.6, t);
  for (let i = 0; i < VX.p.length; i++) {
    const p = VX.p[i];
    const a = vortexPos(p, i, t, cTarget);
    if (a[2] <= 0.01) continue;
    const b = vortexPos(p, i, Math.max(0, t - tau), cTarget);
    const m = vortexPos(p, i, Math.max(0, t - tau / 2), cTarget);
    const speed = Math.hypot(a[0] - b[0], a[1] - b[1]);
    const tw = 0.75 + 0.25 * Math.sin(t * 3 + p.tw);
    const open = 1 + 1.3 * (1 - sstep(0.7, 1.3, t));
    const al =
      p.al * a[2] * tw * (t < 0.35 ? sstep(0, 0.35, t) * 0.6 + 0.4 : 1) * open;
    const landed = p.c ? seg(t, p.st + 0.3, p.st + 0.42) : 0;
    c.strokeStyle = `rgba(${p.col[0]},${p.col[1]},${p.col[2]},${clamp(al * (speed > 30 ? 0.5 : 0.9))})`;
    c.lineWidth =
      p.s * (0.75 + 0.9 * landed) * (1 + 0.8 * (1 - sstep(0.7, 1.3, t)));
    c.beginPath();
    c.moveTo(b[0], b[1]);
    c.quadraticCurveTo(m[0], m[1], a[0] + 0.01, a[1]);
    c.stroke();
  }
  c.restore();
  // the spark: travels from the core to its place in the C and lights on the beat
  const sp = eInOut3(seg(t, 2.25, 2.75));
  const sx = lerp(W / 2, W / 2 + SPARK[0] * size, sp);
  const sy =
    lerp(H / 2, H / 2 + SPARK[1] * size, sp) -
    Math.sin(sp * Math.PI) * size * 0.12;
  drawSpark(
    c,
    sx,
    sy,
    (size / 560) * (0.5 + 0.5 * sp),
    0.55 + 0.45 * sp,
    0.4 * (1 - sp),
  );
}

// ------------------------------------------------------------------ shot 2: the lockup
function drawLockupShot(c, t, lt) {
  bgBlack(c, 0.22);
  const L = lockup(P ? 180 : 230);
  const big = C_BIG();
  const u = eInOut3(seg(lt, 0.12, 0.55));
  const cx = lerp(W / 2, L.cx, u);
  const cyy = lerp(H / 2, L.cy, u);
  const size = lerp(big, L.cH, u);
  // the spark lights: a ring and a flash
  const f = seg(lt, 0, 0.3);
  if (f < 1) {
    c.save();
    c.globalCompositeOperation = "lighter";
    const sx = cx + SPARK[0] * size;
    const sy = cyy + SPARK[1] * size;
    c.strokeStyle = rgba(PINK, 0.6 * (1 - f));
    c.lineWidth = 6 * (1 - f) + 1;
    c.beginPath();
    c.arc(sx, sy, 20 + eOut3(f) * size * 0.6, 0, Math.PI * 2);
    c.stroke();
    glow(c, sx, sy, size * 0.8, PINK, 0.5 * (1 - f));
    c.restore();
  }
  drawC(c, cx, cyy, size, t, { sparkBoost: 0.6 * (1 - f) });
  drawWordmark(c, L, 0.36, lt);
}

// ------------------------------------------------------------------ shot 3: 3D "Remember."
const REM = { letters: [] };
function prepareRemember() {
  const FS = P ? 168 : 290;
  REM.FS = FS;
  const word = [..."Remember"];
  const [, mx] = mk(10, 10);
  mx.font = font(900, FS);
  mx.letterSpacing = `${-0.03 * FS}px`;
  let x = 0;
  const pad = Math.round(FS * 0.08);
  const h = Math.round(FS * 1.15);
  const tones = 7;
  for (const ch of word) {
    const w = Math.ceil(mx.measureText(ch).width);
    const face = mk(w + pad * 2, h);
    const fx = face[1];
    fx.font = font(900, FS);
    const g = fx.createLinearGradient(0, h * 0.1, 0, h * 0.9);
    g.addColorStop(0, "#ffffff");
    g.addColorStop(0.55, "#f1ecff");
    g.addColorStop(1, "#c9b8ff");
    fx.fillStyle = g;
    fx.textBaseline = "alphabetic";
    fx.fillText(ch, pad, h * 0.84);
    const sides = [];
    for (let k = 0; k < tones; k++) {
      const s = mk(w + pad * 2, h);
      s[1].drawImage(face[0], 0, 0);
      s[1].globalCompositeOperation = "source-in";
      const q = k / (tones - 1);
      s[1].fillStyle = `rgb(${Math.round(lerp(178, 30, q))},${Math.round(lerp(140, 14, q))},${Math.round(lerp(255, 96, q))})`;
      s[1].fillRect(0, 0, s[0].width, h);
      sides.push(s[0]);
    }
    REM.letters.push({ ch, x, w, pad, h, face: face[0], sides });
    x += w;
  }
  // the spark as the full stop
  const d = Math.round(FS * 0.2);
  const sw = d + pad * 2;
  const face = mk(sw, h);
  face[1].fillStyle = PINK;
  face[1].beginPath();
  face[1].arc(sw / 2, h * 0.84 - d / 2, d / 2, 0, Math.PI * 2);
  face[1].fill();
  const sides = [];
  for (let k = 0; k < tones; k++) {
    const s = mk(sw, h);
    s[1].drawImage(face[0], 0, 0);
    s[1].globalCompositeOperation = "source-in";
    s[1].fillStyle = `rgb(${Math.round(lerp(210, 70, k / 6))},${Math.round(lerp(40, 10, k / 6))},${Math.round(lerp(90, 40, k / 6))})`;
    s[1].fillRect(0, 0, sw, h);
    sides.push(s[0]);
  }
  REM.letters.push({
    ch: ".",
    x: x + FS * 0.04,
    w: d,
    pad,
    h,
    face: face[0],
    sides,
    spark: true,
  });
  REM.width = x + FS * 0.04 + d;
}

/** Draw image `im` as a plane: `toWorld(u, v)` gives camera-space [x, y, z] of source pixel (u, v). */
function plane(c, im, toWorld, strips, f, cx, cy) {
  const w = im.width;
  const h = im.height;
  const pr = (p) => [cx + (f * p[0]) / p[2], cy + (f * p[1]) / p[2]];
  for (let s = 0; s < strips; s++) {
    const u0 = (s / strips) * w;
    const u1 = ((s + 1) / strips) * w;
    const p00 = pr(toWorld(u0, 0));
    const p10 = pr(toWorld(u1, 0));
    const p01 = pr(toWorld(u0, h));
    const sw = u1 - u0;
    c.setTransform(
      (p10[0] - p00[0]) / sw,
      (p10[1] - p00[1]) / sw,
      (p01[0] - p00[0]) / h,
      (p01[1] - p00[1]) / h,
      p00[0],
      p00[1],
    );
    c.drawImage(
      im,
      u0,
      0,
      Math.min(sw + 0.8, w - u0),
      h,
      0,
      0,
      Math.min(sw + 0.8, w - u0),
      h,
    );
  }
  c.setTransform(1, 0, 0, 1, 0, 0);
}

function drawRemember(c, t, lt) {
  const dur = B(1);
  c.fillStyle = "#05030c";
  c.fillRect(0, 0, W, H);
  glow(c, W / 2, H * 0.55, Math.max(W, H) * 0.65, "#4b2fc0", 0.55);
  glow(c, W / 2, H * 0.5, Math.max(W, H) * 0.3, "#8a6bff", 0.25);
  const FS = REM.FS;
  if (P) {
    // portrait: outline echoes of the word above and below, sliding
    c.save();
    c.font = font(900, FS);
    c.letterSpacing = `${-0.03 * FS}px`;
    const ww = c.measureText("Remember.").width;
    c.lineWidth = 2;
    for (let r = -5; r <= 5; r++) {
      if (r === 0) continue;
      const a = 0.32 - Math.abs(r) * 0.045;
      if (a <= 0) continue;
      const dir = r % 2 === 0 ? 1 : -1;
      c.strokeStyle = `rgba(203,188,255,${a * eOut3(seg(lt, Math.abs(r) * 0.015, Math.abs(r) * 0.015 + 0.15))})`;
      c.strokeText(
        "Remember.",
        W / 2 - ww / 2 + dir * (60 - eOut3(seg(lt, 0, dur)) * 140),
        H / 2 + r * FS * 1.02 + FS * 0.35,
      );
    }
    c.restore();
    c.letterSpacing = "0px";
  }
  const yaw = lerp(0.72, -0.34, eInOutSine(seg(lt, 0, dur)));
  const pitch = 0.16;
  const f = P ? 1500 : 1900;
  const D = f * (1.02 + 0.05 * (1 - eOut3(seg(lt, 0, dur))));
  const depth = FS * 0.34;
  const layers = 22;
  const cyw = Math.cos(yaw);
  const syw = Math.sin(yaw);
  const cp = Math.cos(pitch);
  const sp = Math.sin(pitch);
  const order = REM.letters.map((L, j) => {
    const lx = L.x + L.w / 2 - REM.width / 2;
    return { L, j, z: -lx * syw };
  });
  order.sort((a, b) => b.z - a.z);
  for (const { L, j } of order) {
    const st = 0.0 + j * 0.026;
    const u = seg(lt, st, st + 0.3);
    const ang = lerp(-1.45, 0, eOutBack(u, 2.2));
    if (u <= 0) continue;
    const ca = Math.cos(ang);
    const sa = Math.sin(ang);
    const lx = L.x + L.w / 2 - REM.width / 2;
    const toW = (z) => (uu, vv) => {
      // letter-local, rotated about its own vertical axis
      const X = uu - L.pad - L.w / 2;
      const Y = vv - L.h * 0.62;
      let x = X * ca + z * sa;
      let zz = -X * sa + z * ca;
      x += lx;
      // the word turns: yaw, then pitch
      const x2 = x * cyw + zz * syw;
      const z2 = -x * syw + zz * cyw;
      const y3 = Y * cp - z2 * sp;
      const z3 = Y * sp + z2 * cp;
      return [x2, y3, z3 + D];
    };
    c.globalAlpha = clamp(u * 3);
    for (let k = layers; k >= 1; k--) {
      const z = (k / layers) * depth;
      const tone = Math.min(
        L.sides.length - 1,
        Math.floor((k / layers) * L.sides.length),
      );
      plane(c, L.sides[tone], toW(z), 14, f, W / 2, H / 2);
    }
    plane(c, L.face, toW(0), 18, f, W / 2, H / 2);
    c.globalAlpha = 1;
  }
  // a light sweep over the word
  c.save();
  c.globalCompositeOperation = "lighter";
  const sx = lerp(-0.3, 1.3, seg(lt, 0.12, dur)) * W;
  const g = c.createLinearGradient(sx - 220, 0, sx + 220, 0);
  g.addColorStop(0, "rgba(178,102,255,0)");
  g.addColorStop(0.5, "rgba(178,102,255,0.10)");
  g.addColorStop(1, "rgba(178,102,255,0)");
  c.fillStyle = g;
  c.fillRect(0, 0, W, H);
  c.restore();
}

// ------------------------------------------------------------------ shot 3b: "Recall." typed on violet
function drawRecall(c, t, lt) {
  c.fillStyle = VIOLET;
  c.fillRect(0, 0, W, H);
  glow(c, W / 2, H / 2, Math.max(W, H) * 0.6, "#9f86ff", 0.6);
  const FS = P ? 190 : 300;
  const z = 1 + 0.05 * seg(lt, 0, B(1));
  c.save();
  c.translate(W / 2, H / 2);
  c.scale(z, z);
  c.font = font(900, FS);
  c.letterSpacing = `${-0.035 * FS}px`;
  const word = "Recall";
  const full = c.measureText(word).width + FS * 0.26;
  const n = Math.min(word.length, Math.floor(lt / 0.033) + 1);
  const shown = word.slice(0, n);
  const x0 = -full / 2;
  c.fillStyle = "#ffffff";
  c.fillText(shown, x0, FS * 0.35);
  const wShown = c.measureText(shown).width;
  const dotOn = lt > word.length * 0.033 + 0.03;
  if (dotOn) {
    const dx = x0 + wShown + FS * 0.13;
    const dy = FS * 0.35 - FS * 0.1;
    glow(c, dx, dy, FS * 0.5, PINK, 0.7);
    c.fillStyle = "#ffffff";
    c.beginPath();
    c.arc(dx, dy, FS * 0.1, 0, Math.PI * 2);
    c.fill();
  }
  // caret
  if (lt % 0.24 < 0.16) {
    const cxr = x0 + wShown + (dotOn ? FS * 0.3 : FS * 0.05);
    c.fillStyle = "rgba(255,255,255,0.9)";
    c.fillRect(cxr, -FS * 0.42, FS * 0.05, FS * 0.86);
  }
  c.restore();
  c.letterSpacing = "0px";
}

// ------------------------------------------------------------------ shot 4: rows of "Every chat."
function drawRows(c, t, lt) {
  const dur = B(1);
  c.fillStyle = "#05030b";
  c.fillRect(0, 0, W, H);
  glow(c, W / 2, H / 2, Math.max(W, H) * 0.55, "#2b1870", 0.5);
  const FR = P ? 112 : 150;
  const lh = FR * 1.0;
  const text = "Every chat. ";
  c.save();
  c.translate(W / 2, H / 2);
  c.rotate(-0.07);
  const zs = lerp(1.18, 1.0, eOut3(seg(lt, 0, dur)));
  c.scale(zs, zs);
  c.font = font(800, FR);
  c.letterSpacing = `${-0.03 * FR}px`;
  const unit = c.measureText(text).width;
  const rows = Math.ceil((H * 1.3) / lh / 2) + 1;
  for (let r = -rows; r <= rows; r++) {
    const dir = r % 2 === 0 ? 1 : -1;
    const off =
      (((r * 0.37) % 1) * unit + dir * eOut3(seg(lt, 0, dur)) * unit * 0.55) %
      unit;
    const y = r * lh + FR * 0.35;
    c.lineWidth = 2.2;
    c.strokeStyle =
      r === 0
        ? "rgba(178,102,255,0.35)"
        : `rgba(243,240,255,${0.34 - Math.abs(r) * 0.025})`;
    if (r === 0) {
      // the solid row's own line: outlines only beside the solid word
      c.save();
      c.font = font(900, FR * 1.18);
      const hole = c.measureText("Every chat.").width / 2 + FR * 0.35;
      c.restore();
      c.save();
      c.beginPath();
      c.rect(-W * 2, -FR, W * 2 - hole, FR * 2);
      c.rect(hole, -FR, W * 2, FR * 2);
      c.clip();
      for (let x = -W - unit + off; x < W + unit; x += unit)
        c.strokeText(text, x, y);
      c.restore();
    } else
      for (let x = -W - unit + off; x < W + unit; x += unit)
        c.strokeText(text, x, y);
  }
  // the one solid row
  c.font = font(900, FR * 1.18);
  const sw = c.measureText("Every chat.").width;
  const g = c.createLinearGradient(-sw / 2, 0, sw / 2, 0);
  g.addColorStop(0, "#ffffff");
  g.addColorStop(0.5, LILAC);
  g.addColorStop(1, PINK);
  c.fillStyle = g;
  const sIn = eOut3(seg(lt, 0.02, 0.2));
  c.globalAlpha = sIn;
  c.fillText("Every chat.", -sw / 2 + (1 - sIn) * 60, FR * 0.42);
  c.restore();
  c.letterSpacing = "0px";
}

// ------------------------------------------------------------------ shot 4b: "Kept." zooms through
function keptScale(lt) {
  const u = lt / B(1);
  return (
    (0.5 + 0.5 * eOutExpo(seg(u, 0, 0.4))) * (1 + 3.2 * eIn3(seg(u, 0.8, 1)))
  );
}
const whipX = (lt) => -eInExpo(seg(lt, 3.52, 3.75)) * W * 0.85;
function drawKept(c, t, lt) {
  const dur = B(1);
  c.fillStyle = "#020104";
  c.fillRect(0, 0, W, H);
  glow(c, W / 2, H / 2, Math.max(W, H) * 0.45, "#3a2390", 0.35);
  const u = lt / dur;
  const s = keptScale(lt);
  const a = 1 - seg(u, 0.9, 1.0);
  const FS = P ? 300 : 380;
  c.save();
  c.translate(W / 2, H / 2);
  c.scale(s, s);
  c.font = font(900, FS);
  c.letterSpacing = `${-0.04 * FS}px`;
  const w = c.measureText("Kept").width + FS * 0.25;
  c.globalAlpha = a;
  c.fillStyle = "#ffffff";
  c.fillText("Kept", -w / 2, FS * 0.36);
  const dx = -w / 2 + w - FS * 0.02;
  glow(c, dx, FS * 0.26, FS * 0.6, PINK, 0.8);
  c.fillStyle = PINK;
  c.beginPath();
  c.arc(dx, FS * 0.26, FS * 0.095, 0, Math.PI * 2);
  c.fill();
  c.restore();
  c.letterSpacing = "0px";
}

// ------------------------------------------------------------------ shot 5/6: ask, answer, the app's cards
const QUESTION = "what did I say about long renders?";

/** A glass card holding a cut of the real app: (sx, sy, sw, sh) of `im` into (x, y, w) world px. */
function card(c, im, src, x, y, w, o = {}) {
  const [sx, sy, sw, sh] = src ?? [0, 0, im.width, im.height];
  const pad = o.pad ?? w * 0.05;
  const iw = w - pad * 2;
  const ih = (iw * sh) / sw;
  const h = ih + pad * 2 + (o.extraH ?? 0);
  const a = o.alpha ?? 1;
  if (a <= 0) return h;
  c.save();
  c.globalAlpha = a;
  if (o.blur > 0.3) c.filter = `blur(${o.blur}px)`;
  c.translate(x + w / 2, y + h / 2);
  if (o.rot) c.rotate(o.rot);
  const sc = o.scale ?? 1;
  c.scale(sc * (o.sx ?? 1), sc);
  c.translate(-w / 2, -h / 2);
  c.shadowColor = "rgba(123,92,255,0.45)";
  c.shadowBlur = 50;
  roundRect(c, 0, 0, w, h, 22);
  c.fillStyle = "#000000";
  c.fill();
  c.shadowBlur = 0;
  c.lineWidth = 1.6;
  const g = c.createLinearGradient(0, 0, w, h);
  g.addColorStop(0, "rgba(203,188,255,0.55)");
  g.addColorStop(1, "rgba(123,92,255,0.25)");
  c.strokeStyle = g;
  c.stroke();
  c.drawImage(im, sx, sy, sw, sh, pad, pad + (o.imgY ?? 0), iw, ih);
  // a sheen across the top
  const sh2 = c.createLinearGradient(0, 0, 0, h * 0.5);
  sh2.addColorStop(0, "rgba(255,255,255,0.06)");
  sh2.addColorStop(1, "rgba(255,255,255,0)");
  c.fillStyle = sh2;
  roundRect(c, 0, 0, w, h * 0.5, 22);
  c.fill();
  c.restore();
  return h;
}

function drawGrid(c, cam, lt) {
  c.fillStyle = "#040309";
  c.fillRect(0, 0, W, H);
  const gap = 38;
  const ox = (((cam.x * 0.5 + lt * 12) % gap) + gap) % gap;
  const oy = (((cam.y * 0.5) % gap) + gap) % gap;
  c.fillStyle = "rgba(190,175,255,0.22)";
  for (let y = oy - gap; y < H + gap; y += gap)
    for (let x = ox - gap; x < W + gap; x += gap) {
      const d = Math.hypot(x - W / 2, y - H / 2) / Math.max(W, H);
      const a = 0.9 - d * 1.3;
      if (a <= 0) continue;
      c.globalAlpha = a;
      c.fillRect(x, y, 2.2, 2.2);
    }
  c.globalAlpha = 1;
}

function askLayout() {
  if (P)
    // portrait: the answer at the top, then the camera scrolls down a column of the app's cards
    return {
      box: { w: 1000, h: 176, y0: H * 0.47, y1: 470, s1: 0.9 },
      ans: { x: 20, y: 610, w: 1040 },
      src: { x: 20, y: 1080, w: 1040 },
      zoom: [1, 1, 0.86],
      focus: [
        [540, 960],
        [540, 1110],
        [540, 2440],
      ],
      cards: [
        { k: "lesson", x: 40, y: 1580, w: 1000, from: [-1, 0.2], rot: 0.1 },
        { k: "brain", x: 40, y: 2110, w: 590, from: [-1, 0.3], rot: -0.12 },
        { k: "entries", x: 660, y: 2110, w: 380, from: [1, 0.2], rot: 0.12 },
        { k: "work", x: 660, y: 2300, w: 380, from: [1, 0.3], rot: -0.1 },
        { k: "seal", x: 40, y: 2610, w: 590, from: [-1, 0.4], rot: 0.1 },
        { k: "ledger", x: 660, y: 2840, w: 380, from: [1, 0.4], rot: -0.12 },
      ],
    };
  return {
    box: { w: 1400, h: 176, y0: H * 0.5, y1: 110, s1: 0.72 },
    ans: { x: 210, y: 215, w: 1500 },
    src: { x: 400, y: 800, w: 1120 },
    zoom: [1, 0.8, 0.5],
    focus: [
      [960, 540],
      [960, 720],
      [960, 700],
    ],
    cards: [
      { k: "brain", x: -930, y: -280, w: 1000, from: [-1, -0.4], rot: -0.16 },
      { k: "entries", x: 1830, y: -250, w: 640, from: [1, -0.5], rot: 0.14 },
      { k: "lesson", x: -930, y: 860, w: 960, from: [-1, 0.6], rot: 0.12 },
      { k: "work", x: 1890, y: 330, w: 540, from: [1, 0.3], rot: -0.12 },
      { k: "seal", x: 1800, y: 1080, w: 620, from: [1, 0.8], rot: 0.1 },
    ],
  };
}

const CARD_SRC = () => ({
  brain: [A["brain-0120"], [720, 330, 1720, 1330]],
  entries: [A["pulse-entries"], null],
  lesson: [A["lessons-lesson"], null],
  work: [A["pulse-work"], null],
  seal: [A["seal-0180"], [1150, 420, 1000, 1040]],
  ledger: [A["pulse-ledger"], null],
});

/** The ask scene's camera: settle, make room for the sources, pull back (16:9) or scroll down the
 *  cards (9:16), whip away at the end. */
function askCam(lt) {
  const Lo = askLayout();
  const k1 = eInOut3(seg(lt, 1.85, 2.25));
  const k2 = P ? eInOut3(seg(lt, 2.2, 3.45)) : eInOut3(seg(lt, 2.35, 3.05));
  let zoom =
    lerp(lerp(Lo.zoom[0], Lo.zoom[1], k1), Lo.zoom[2], k2) *
    (1 + 0.02 * seg(lt, 0, 2.3));
  const fx = lerp(lerp(Lo.focus[0][0], Lo.focus[1][0], k1), Lo.focus[2][0], k2);
  const fy = lerp(lerp(Lo.focus[0][1], Lo.focus[1][1], k1), Lo.focus[2][1], k2);
  zoom *= 1 + 0.2 * eInExpo(seg(lt, 3.52, 3.75));
  return { zoom, fx, fy };
}

/** The smear that goes with the camera's own motion in this frame. */
function askSmear(lt) {
  const a = askCam(lt);
  const b = askCam(lt - 1 / FPS);
  const wx = Math.abs(whipX(lt) - whipX(lt - 1 / FPS)) * 1.4;
  if (wx > 1.5) return { type: "h", amt: wx };
  const vy = Math.abs(a.fy - b.fy) * a.zoom * 0.6;
  const vz = (Math.abs(a.zoom - b.zoom) / a.zoom) * W * 0.6;
  return vy > vz ? { type: "v", amt: vy } : { type: "zoom", amt: vz };
}

function drawAsk(c, t, lt) {
  const Lo = askLayout();
  const { zoom, fx, fy } = askCam(lt);
  const cam = { x: whipX(lt), y: 0 };
  drawGrid(c, cam, lt);
  // light from below the box
  c.save();
  c.globalCompositeOperation = "lighter";
  glow(c, W / 2, H * 0.62, Math.max(W, H) * 0.55, "#4a2fd0", 0.32);
  c.restore();
  c.save();
  c.translate(W / 2 + cam.x, H / 2 + cam.y);
  c.scale(zoom, zoom);
  c.translate(-fx, -fy);

  // ---- the ask box
  const bx = Lo.box;
  const enter = eOutBack(seg(lt, 0, 0.3), 1.4);
  const rise = eInOut3(seg(lt, 1.1, 1.38));
  const by = lerp(bx.y0, bx.y1, rise) + (1 - enter) * 160;
  const bs = lerp(1, bx.s1, rise);
  const bw = bx.w * bs;
  const bh = bx.h * bs;
  const bxx = W / 2 - bw / 2;
  c.save();
  c.globalAlpha = clamp(seg(lt, 0, 0.12));
  c.shadowColor = "rgba(140,110,255,0.75)";
  c.shadowBlur = 70;
  roundRect(c, bxx, by - bh / 2, bw, bh, 26 * bs);
  c.fillStyle = "#f6f4ff";
  c.fill();
  c.shadowBlur = 0;
  // text, typed
  const FT = (P ? 46 : 52) * bs;
  c.font = font(500, FT);
  const n = Math.round(QUESTION.length * seg(lt, 0.25, 0.95));
  const tx = bxx + 40 * bs;
  const ty = by - bh * 0.13;
  if (n === 0) {
    c.fillStyle = "rgba(30,20,60,0.35)";
    c.fillText("Ask your record…", tx, ty + FT * 0.35);
  } else {
    c.fillStyle = "#140e2a";
    c.fillText(QUESTION.slice(0, n), tx, ty + FT * 0.35);
  }
  if (lt < 1.05 && lt % 0.3 < 0.18) {
    const cw = c.measureText(QUESTION.slice(0, n)).width;
    c.fillStyle = VIOLET;
    c.fillRect(tx + cw + 3, ty - FT * 0.45, 3 * bs, FT * 0.95);
  }
  // the "Only my record" chip and the send button
  c.font = font(600, 24 * bs);
  const chipW = c.measureText("Only my record").width + 34 * bs;
  roundRect(c, tx, by + bh * 0.13, chipW, 40 * bs, 20 * bs);
  c.strokeStyle = "rgba(123,92,255,0.6)";
  c.lineWidth = 1.5;
  c.stroke();
  c.fillStyle = "#5b3fe0";
  c.fillText("Only my record", tx + 17 * bs, by + bh * 0.13 + 28 * bs);
  const press = seg(lt, 1.0, 1.06) - seg(lt, 1.06, 1.14);
  const sbx = bxx + bw - 70 * bs;
  const sby = by;
  c.fillStyle = VIOLET;
  c.beginPath();
  c.arc(sbx, sby, 38 * bs * (1 - 0.12 * press), 0, Math.PI * 2);
  c.fill();
  c.strokeStyle = "#fff";
  c.lineWidth = 3.5 * bs;
  c.lineCap = "round";
  c.beginPath();
  c.moveTo(sbx, sby + 11 * bs);
  c.lineTo(sbx, sby - 11 * bs);
  c.moveTo(sbx - 9 * bs, sby - 2 * bs);
  c.lineTo(sbx, sby - 11 * bs);
  c.lineTo(sbx + 9 * bs, sby - 2 * bs);
  c.stroke();
  if (press > 0 || seg(lt, 1.0, 1.4) > 0) {
    const pr = seg(lt, 1.0, 1.4);
    c.strokeStyle = rgba(VIOLET, 0.6 * (1 - pr));
    c.lineWidth = 3;
    c.beginPath();
    c.arc(sbx, sby, 30 * bs + pr * 60, 0, Math.PI * 2);
    c.stroke();
  }
  c.restore();

  // ---- "Searching your record…"
  const sA = seg(lt, 1.3, 1.36) * (1 - seg(lt, 1.44, 1.5));
  if (sA > 0) {
    c.save();
    c.globalAlpha = sA;
    c.font = font(500, P ? 34 : 30);
    c.fillStyle = "#cbbcff";
    const yy = bx.y1 + bx.h * bx.s1 * 0.5 + 70;
    const label = "Searching your record…";
    const lw = c.measureText(label).width;
    c.fillText(label, W / 2 - lw / 2 + 22, yy);
    drawSpark(
      c,
      W / 2 - lw / 2 - 8,
      yy - 10,
      0.45,
      1,
      0.2 + 0.2 * Math.sin(lt * 20),
    );
    c.restore();
  }

  // ---- the answer card: the app's own answer, line by line
  const an = Lo.ans;
  const aIn = eOut3(seg(lt, 1.4, 1.62));
  if (aIn > 0) {
    const line1 = A["research-line1"];
    const line2 = A["research-line2"];
    const head = A["research-answerHead"];
    const pad = 46;
    const scale = (an.w - pad * 2) / line2.width; // both lines at one scale
    const hdrH = 34;
    const l1h = line1.height * scale;
    const l2h = line2.height * scale;
    const ch = pad + hdrH + 26 + l1h + 18 + l2h + pad;
    c.save();
    c.globalAlpha = aIn;
    c.translate(an.x + an.w / 2, an.y + ch / 2);
    c.scale(lerp(0.94, 1, aIn), lerp(0.94, 1, aIn));
    c.translate(-an.w / 2, -ch / 2);
    if (aIn < 1) c.filter = `blur(${(1 - aIn) * 12}px)`;
    c.shadowColor = "rgba(123,92,255,0.5)";
    c.shadowBlur = 60;
    roundRect(c, 0, 0, an.w, ch, 24);
    c.fillStyle = "#000";
    c.fill();
    c.shadowBlur = 0;
    c.strokeStyle = "rgba(203,188,255,0.45)";
    c.lineWidth = 1.6;
    c.stroke();
    c.filter = "none";
    // "ANSWER" and "Extract — no model ran · the sources' own sentences" from the app's header row
    const hs = hdrH / head.height;
    c.drawImage(head, 0, 0, 340, head.height, pad, pad, 340 * hs, hdrH);
    const lx = 3150;
    const lw2 = (head.width - lx) * hs;
    c.drawImage(
      head,
      lx,
      0,
      head.width - lx,
      head.height,
      an.w - pad - lw2,
      pad,
      lw2,
      hdrH,
    );
    let yy = pad + hdrH + 26;
    for (const [im, t0] of [
      [line1, 1.45],
      [line2, 1.6],
    ]) {
      const u = eOut3(seg(lt, t0, t0 + 0.22));
      if (u > 0) {
        c.save();
        c.globalAlpha = u;
        if (u < 1) c.filter = `blur(${(1 - u) * 8}px)`;
        c.drawImage(
          im,
          pad + (1 - u) * 50,
          yy,
          im.width * scale,
          im.height * scale,
        );
        c.restore();
        // the source number lights up
        const fl = seg(lt, t0 + 0.12, t0 + 0.5);
        if (fl > 0 && fl < 1) {
          const chipX = pad + (im.width - 85) * scale;
          const chipY = yy + 150 * scale;
          c.save();
          c.globalCompositeOperation = "lighter";
          glow(c, chipX, chipY, 90 * (0.5 + fl), PINK, 0.8 * (1 - fl));
          c.strokeStyle = rgba(PINK, 1 - fl);
          c.lineWidth = 3;
          c.beginPath();
          c.arc(chipX, chipY, 30 + fl * 50, 0, Math.PI * 2);
          c.stroke();
          c.restore();
        }
      }
      yy += im.height * scale + 18;
    }
    c.restore();
  }

  // ---- the sources card, and a line from each number to its source
  const sr = Lo.src;
  const sIn = eOut3(seg(lt, 1.85, 2.08));
  if (sIn > 0) {
    const s1 = A["research-src1"];
    const s2 = A["research-src2"];
    const sh = A["research-sourcesHead"];
    const pad = 36;
    const scale = (sr.w - pad * 2) / s2.width;
    const hdrH = 30;
    const chh =
      pad + hdrH + 20 + s1.height * scale + 16 + s2.height * scale + pad;
    c.save();
    c.globalAlpha = sIn;
    c.translate(sr.x, sr.y + (1 - sIn) * 160);
    if (sIn < 1) c.filter = `blur(${(1 - sIn) * 10}px)`;
    c.shadowColor = "rgba(123,92,255,0.5)";
    c.shadowBlur = 60;
    roundRect(c, 0, 0, sr.w, chh, 24);
    c.fillStyle = "#000";
    c.fill();
    c.shadowBlur = 0;
    c.strokeStyle = "rgba(203,188,255,0.45)";
    c.lineWidth = 1.6;
    c.stroke();
    c.filter = "none";
    const hs = hdrH / sh.height;
    c.drawImage(sh, 0, 0, sh.width, sh.height, pad, pad, sh.width * hs, hdrH);
    let yy = pad + hdrH + 20;
    for (const [im, t0] of [
      [s1, 1.95],
      [s2, 2.05],
    ]) {
      const u = eOut3(seg(lt, t0, t0 + 0.2));
      c.globalAlpha = sIn * u;
      c.drawImage(
        im,
        pad + (1 - u) * 30,
        yy,
        im.width * scale,
        im.height * scale,
      );
      yy += im.height * scale + 16;
    }
    c.restore();
  }

  // ---- the app's cards fly in around it
  const SRC = CARD_SRC();
  Lo.cards.forEach((cd, i) => {
    const t0 = (P ? 2.25 : 2.4) + i * (P ? 0.12 : 0.1);
    const u = seg(lt, t0, t0 + 0.42);
    if (u <= 0) return;
    const e = eOutBack(u, 1.2);
    const [im, src] = SRC[cd.k];
    const dist = P ? 700 : 900;
    card(
      c,
      im,
      src,
      cd.x + cd.from[0] * dist * (1 - e),
      cd.y + cd.from[1] * dist * (1 - e),
      cd.w,
      {
        alpha: clamp(u * 2.5),
        rot: cd.rot * (1 - e),
        scale: lerp(1.15, 1, e),
        blur: (1 - eOut3(u)) * 16,
      },
    );
  });
  c.restore();
}

// ------------------------------------------------------------------ shot 7: the word tunnel
const TUN = { words: [] };
const TWORDS = [
  "remember",
  "recall",
  "learn",
  "lesson",
  "seal",
  "proof",
  "chat",
  "fix",
  "idea",
  "note",
  "ask",
  "source",
  "correct",
  "keep",
  "decide",
  "record",
  "verify",
  "memory",
  "pulse",
  "brain",
  "agent",
  "search",
];
function prepareTunnel() {
  const r = rng(0x7a11);
  TUN.spr = {};
  for (const w of TWORDS)
    for (const col of ["#f3f0ff", LILAC, PINK]) {
      for (const wt of [800, 500]) {
        const FSz = 120;
        const [c0, x0] = mk(10, 10);
        x0.font = font(wt, FSz);
        const tw = x0.measureText(w).width;
        const [c, x] = mk(tw + 20, FSz * 1.3);
        x.font = font(wt, FSz);
        x.fillStyle = col;
        x.fillText(w, 10, FSz * 0.98);
        TUN.spr[`${w}|${col}|${wt}`] = c;
        void c0;
      }
    }
  const rings = 26;
  for (let k = 0; k < rings; k++) {
    const n = 9 + (k % 3);
    for (let j = 0; j < n; j++) {
      const w = TWORDS[Math.floor(r() * TWORDS.length)];
      const q = r();
      TUN.words.push({
        w,
        col: q < 0.12 ? PINK : q < 0.3 ? LILAC : "#f3f0ff",
        wt: r() < 0.65 ? 800 : 500,
        z: k * 260 + r() * 120,
        a: (j / n) * Math.PI * 2 + k * 0.33 + r() * 0.2,
        rr: 0.75 + r() * 0.5,
      });
    }
  }
}

function drawTunnel(c, t, lt) {
  c.fillStyle = "#030207";
  c.fillRect(0, 0, W, H);
  glow(c, W / 2, H / 2, Math.max(W, H) * 0.5, "#3b22a0", 0.55);
  glow(c, W / 2, H / 2, 260, "#7b5cff", 0.4);
  const f = 700;
  const camZ = -300 + lt * 2000 + 700 * eOut3(seg(lt, 0, 0.3));
  const spin = lt * 0.9;
  const R = Math.max(W, H) * 0.34;
  const list = TUN.words
    .map((w) => ({ w, dz: w.z - camZ }))
    .filter((o) => o.dz > 20 && o.dz < 5200)
    .sort((a, b) => b.dz - a.dz);
  for (const { w, dz } of list) {
    const s = f / dz;
    const ang = w.a + spin;
    const x = W / 2 + Math.cos(ang) * R * w.rr * s * 1.6;
    const y = H / 2 + Math.sin(ang) * R * w.rr * s * 1.6;
    const sz = s * 1.25;
    const a = clamp(seg(dz, 5200, 3500)) * clamp((dz - 120) / 260);
    if (a <= 0.01) continue;
    const sp = TUN.spr[`${w.w}|${w.col}|${w.wt}`];
    c.save();
    c.globalAlpha = a;
    if (sz > 1.4) c.filter = `blur(${Math.min(10, (sz - 1.4) * 4)}px)`;
    c.translate(x, y);
    c.rotate(ang + Math.PI / 2);
    c.scale(sz, sz);
    c.drawImage(sp, -sp.width / 2, -sp.height / 2);
    c.restore();
  }
  // the mark at the centre of the tunnel
  const ms = P ? 150 : 140;
  drawC(c, W / 2, H / 2, ms * (1 + 0.15 * lt), t, { sparkAlpha: 1 });
}

// ------------------------------------------------------------------ shot 8: a grid of marks and a pill
function pill(c, text, cx, cy, F, bg, fg, s) {
  c.save();
  c.font = font(600, F);
  c.letterSpacing = `${-0.01 * F}px`;
  const tw = c.measureText(text).width;
  const pw = tw + F * 1.1;
  const ph = F * 1.65;
  c.translate(cx, cy);
  c.scale(s, s);
  c.shadowColor = "rgba(0,0,0,0.35)";
  c.shadowBlur = 30;
  roundRect(c, -pw / 2, -ph / 2, pw, ph, ph / 2);
  c.fillStyle = bg;
  c.fill();
  c.shadowBlur = 0;
  c.fillStyle = fg;
  c.fillText(text, -tw / 2, F * 0.36);
  c.restore();
  c.letterSpacing = "0px";
}

function drawMarks(c, t, lt) {
  const light = lt >= B(1);
  const l2 = light ? lt - B(1) : lt;
  c.fillStyle = light ? "#efeaff" : "#040309";
  c.fillRect(0, 0, W, H);
  if (!light) glow(c, W / 2, H / 2, Math.max(W, H) * 0.6, "#3a2390", 0.4);
  const gap = P ? 120 : 128;
  const cols = Math.ceil(W / gap) + 2;
  const rows = Math.ceil(H / gap) + 2;
  const spr = light ? SPR.miniCLight : SPR.miniC;
  const rot = light ? 0.05 : -0.04;
  c.save();
  c.translate(W / 2, H / 2);
  c.rotate(rot);
  for (let j = -Math.ceil(rows / 2); j <= Math.ceil(rows / 2); j++)
    for (let i = -Math.ceil(cols / 2); i <= Math.ceil(cols / 2); i++) {
      const x = i * gap + (j % 2 ? gap / 2 : 0);
      const y = j * gap;
      const d = Math.hypot(x, y) / gap;
      const wave = Math.max(0, Math.sin(d * 0.9 - l2 * 14));
      const appear = eOutBack(seg(l2, d * 0.018, d * 0.018 + 0.18), 2);
      const s =
        (0.55 + 0.6 * wave ** 3) *
        appear *
        (1 - 0.6 * Math.max(0, 1 - d / 2.2));
      if (s <= 0.02) continue;
      const k = gap * 0.9 * s;
      c.globalAlpha = light ? 0.75 + 0.25 * wave : 0.7 + 0.3 * wave;
      c.drawImage(spr, x - k / 2, y - k / 2, k, k);
    }
  c.restore();
  c.globalAlpha = 1;
  const ps = eOutBack(seg(l2, 0.02, 0.2), 2.2);
  if (light)
    pill(
      c,
      "sealed on your Mac",
      W / 2,
      H / 2,
      P ? 62 : 66,
      "#120c22",
      "#ffffff",
      ps,
    );
  else
    pill(c, "every chat", W / 2, H / 2, P ? 66 : 70, "#f6f4ff", "#140e2a", ps);
}

// ------------------------------------------------------------------ shot 9: sphere → brain → lines → burst
const SPH = [];
{
  const n = 2600;
  for (let i = 0; i < n; i++) {
    const y = 1 - (i / (n - 1)) * 2;
    const r = Math.sqrt(1 - y * y);
    const th = i * 2.399963;
    const j = 1 + ((((i * 2654435761) >>> 0) % 1000) / 1000) * 0.05;
    SPH.push([Math.cos(th) * r * j, y * j, Math.sin(th) * r * j]);
  }
}

/** Project a page-frame point with the capture's camera of frame `k` → capture pixels (2x). */
function nervProj(k, p) {
  const cam = NERV.cams[k];
  const m = cam.m;
  const x = m[0] * p[0] + m[4] * p[1] + m[8] * p[2] + m[12];
  const y = m[1] * p[0] + m[5] * p[1] + m[9] * p[2] + m[13];
  const w = m[3] * p[0] + m[7] * p[1] + m[11] * p[2] + m[15];
  return [
    ((x / w) * 0.5 + 0.5) * cam.w * 2 + cam.x * 2,
    (0.5 - (y / w) * 0.5) * cam.h * 2 + cam.y * 2,
    w,
  ];
}

function drawBrain(c, t, lt) {
  const dur = B(4);
  c.fillStyle = "#020104";
  c.fillRect(0, 0, W, H);
  glow(c, W / 2, H * 0.45, Math.max(W, H) * 0.55, "#2c1a78", 0.45);
  const sphereEnd = 0.5;
  // ---- the particle sphere, turning, then flying apart
  if (lt < sphereEnd + 0.12) {
    const R = (P ? 400 : 320) * (1 + 0.08 * lt);
    const burst = eIn3(seg(lt, 0.3, sphereEnd + 0.1));
    const yaw = lt * 1.8;
    const cy0 = H * (P ? 0.42 : 0.47);
    c.save();
    c.globalCompositeOperation = "lighter";
    glow(c, W / 2, cy0, R * 1.9, "#6a48ff", 0.45 * (1 - burst));
    for (let i = 0; i < SPH.length; i++) {
      const [x, y, z] = SPH[i];
      const xr = x * Math.cos(yaw) + z * Math.sin(yaw);
      const zr = -x * Math.sin(yaw) + z * Math.cos(yaw);
      const k = 1 + burst * (1.5 + ((i * 7919) % 100) / 40);
      const px = W / 2 + xr * R * k;
      const py = cy0 + (y * 0.98 - 0.06) * R * k;
      const depth = (zr + 1.3) / 2.3;
      const a = (0.45 + 0.55 * depth) * (1 - burst);
      c.fillStyle =
        i % 17 === 0
          ? `rgba(255,59,107,${a})`
          : `rgba(${Math.round(lerp(150, 235, depth))},${Math.round(lerp(120, 225, depth))},255,${a})`;
      const rr = 1.6 + 2.2 * depth;
      c.fillRect(px - rr / 2, py - rr / 2, rr, rr);
    }
    c.restore();
  }
  // ---- the real nervous system flight, centred on the brain, with its own paths drawn on it
  const bIn = seg(lt, sphereEnd - 0.06, sphereEnd + 0.14);
  if (bIn > 0) {
    const nk = NERV.cams.length;
    const k = Math.min(
      nk - 1,
      Math.floor(lerp(0, nk - 1, seg(lt, sphereEnd - 0.06, dur - 0.18))),
    );
    const fr = NERV.frames[k];
    const g = NERV.geo;
    // keep the brain's centre at one place in our frame; scale the capture so the brain is large
    const ctr = nervProj(k, g.center);
    const top = nervProj(k, [g.center[0], g.box.max[1], g.center[2]]);
    const bot = nervProj(k, [g.center[0], g.box.min[1], g.center[2]]);
    const brainH = Math.abs(bot[1] - top[1]);
    const want =
      (P ? 0.27 : 0.42) * H * lerp(1.35, 1, eOut3(seg(lt, sphereEnd, dur)));
    const s = want / brainH;
    const ax = W / 2;
    const ay = H * (P ? 0.3 : 0.36);
    const tf = (p) => [ax + (p[0] - ctr[0]) * s, ay + (p[1] - ctr[1]) * s];
    const dim = 1 - 0.55 * sstep(0.95, 1.4, lt);
    c.save();
    c.globalAlpha = bIn * dim;
    c.globalCompositeOperation = "lighter";
    c.drawImage(
      fr,
      ax - ctr[0] * s,
      ay - ctr[1] * s,
      fr.width * s,
      fr.height * s,
    );
    c.restore();
    // flash on the cut in
    const fl = 1 - seg(lt, sphereEnd, sphereEnd + 0.14);
    if (fl > 0 && lt > sphereEnd - 0.06) {
      c.fillStyle = `rgba(203,188,255,${0.35 * fl * bIn})`;
      c.fillRect(0, 0, W, H);
    }
    // the line drawing: brain contours by their growth front, then the cord, then the nerves
    const maxD = Math.max(...g.paths.map((p) => p.dist)) + 0.6;
    const front = lerp(0, maxD, eInOut3(seg(lt, 0.72, 1.35)));
    const lineA = sstep(0.68, 0.8, lt);
    const strokes = (fn) => {
      c.save();
      c.globalCompositeOperation = "lighter";
      c.lineJoin = "round";
      c.lineCap = "round";
      c.strokeStyle = "rgba(178,102,255,0.22)";
      c.lineWidth = 7;
      fn();
      c.stroke();
      c.strokeStyle = `rgba(243,240,255,0.9)`;
      c.lineWidth = 1.7;
      fn();
      c.stroke();
      c.restore();
    };
    if (lineA > 0) {
      c.globalAlpha = lineA;
      strokes(() => {
        c.beginPath();
        for (const p of g.paths) {
          if (p.dist > front) continue;
          const n = p.pts.length / 3;
          const len = Math.min(n, Math.floor((front - p.dist) * 40) + 2);
          for (let i = 0; i < len; i++) {
            const q = tf(
              nervProj(k, [p.pts[i * 3], p.pts[i * 3 + 1], p.pts[i * 3 + 2]]),
            );
            if (i === 0) c.moveTo(q[0], q[1]);
            else c.lineTo(q[0], q[1]);
          }
        }
      });
      // cord (top down) and nerve branches (root out)
      const cordU = eInOut3(seg(lt, 1.05, 1.45));
      const nerveU = eInOut3(seg(lt, 1.2, 1.62));
      strokes(() => {
        c.beginPath();
        for (const st of g.streams) {
          const n = st.poly.length / 3;
          const isCord = st.g === 1000;
          const u = isCord ? cordU : nerveU;
          if (u <= 0) continue;
          // cord points run old end (bottom) first: draw from the top
          const idx = (i) => (isCord ? n - 1 - i : i);
          const len = Math.max(2, Math.floor(n * u));
          for (let i = 0; i < len; i++) {
            const j = idx(i);
            const q = tf(
              nervProj(k, [
                st.poly[j * 3],
                st.poly[j * 3 + 1],
                st.poly[j * 3 + 2],
              ]),
            );
            if (i === 0) c.moveTo(q[0], q[1]);
            else c.lineTo(q[0], q[1]);
          }
        }
      });
      c.globalAlpha = 1;
    }
    // the spark lights at the brain's heart, then rays
    const sp = seg(lt, 1.45, dur);
    if (sp > 0) {
      const [sx, sy] = tf(ctr);
      drawSpark(c, sx, sy, 0.5 + 1.2 * eIn3(sp), clamp(sp * 4), 1.5 * eIn3(sp));
      c.save();
      c.globalCompositeOperation = "lighter";
      const nr = 28;
      for (let i = 0; i < nr; i++) {
        const a = (i / nr) * Math.PI * 2 + 0.1;
        const len =
          Math.max(W, H) * eIn3(seg(sp, 0.25 + (i % 3) * 0.05, 1)) * 0.9;
        if (len <= 1) continue;
        const gr = c.createLinearGradient(
          sx,
          sy,
          sx + Math.cos(a) * len,
          sy + Math.sin(a) * len,
        );
        gr.addColorStop(0, rgba(i % 5 === 0 ? PINK : INK, 0.85));
        gr.addColorStop(1, rgba(LILAC, 0));
        c.strokeStyle = gr;
        c.lineWidth = 2.5 + (i % 4);
        c.beginPath();
        c.moveTo(sx, sy);
        c.lineTo(sx + Math.cos(a) * len, sy + Math.sin(a) * len);
        c.stroke();
      }
      c.restore();
      // no flash here: the white comes with the drop, on the beat (the end shot's first frame)
    }
  }
}

// ------------------------------------------------------------------ shot 10: the end lockup
const END = { p: [] };
{
  const r = rng(0xe4d);
  for (let i = 0; i < 900; i++)
    END.p.push({
      a: r() * Math.PI * 2,
      v: 300 + r() * 1700,
      s: 0.6 + r() * 1.8,
      ph: r() * 9,
      pink: r() < 0.1,
      rr: r(),
    });
}

function drawEnd(c, t, lt) {
  c.fillStyle = "#030206";
  c.fillRect(0, 0, W, H);
  const fadeOut = 1 - seg(t, DURATION - 0.4, DURATION - 0.02);
  glow(c, W / 2, H / 2, Math.max(W, H) * 0.55, "#3c2394", 0.5 * fadeOut);
  // the flash out of the burst
  const fl = (1 - seg(lt, 0, 0.12)) * 0.92;
  // rays: thick to thin wedges shooting out, then gone
  c.save();
  c.globalCompositeOperation = "lighter";
  const nr = 22;
  for (let i = 0; i < nr; i++) {
    const a = (i / nr) * Math.PI * 2 + 0.15;
    const u = seg(lt, 0, 0.75);
    const len = Math.max(W, H) * (0.25 + 0.8 * eOutExpo(u));
    const al = (1 - u) ** 1.5;
    if (al <= 0.01) continue;
    const wd = (i % 3 === 0 ? 16 : 7) * (1 - u * 0.6);
    const gr = c.createLinearGradient(
      W / 2,
      H / 2,
      W / 2 + Math.cos(a) * len,
      H / 2 + Math.sin(a) * len,
    );
    gr.addColorStop(0, rgba(i % 4 === 0 ? PINK : "#e8e0ff", 0.9 * al));
    gr.addColorStop(1, rgba(VIOLET, 0));
    c.fillStyle = gr;
    c.beginPath();
    c.moveTo(
      W / 2 + Math.cos(a + Math.PI / 2) * wd,
      H / 2 + Math.sin(a + Math.PI / 2) * wd,
    );
    c.lineTo(W / 2 + Math.cos(a) * len, H / 2 + Math.sin(a) * len);
    c.lineTo(
      W / 2 + Math.cos(a - Math.PI / 2) * wd,
      H / 2 + Math.sin(a - Math.PI / 2) * wd,
    );
    c.fill();
  }
  // dust thrown out by the burst, slowing down, then drifting
  for (const p of END.p) {
    const k = 1 - Math.exp(-lt * 3.2);
    const d = (p.v / 3.2) * k;
    const x = W / 2 + Math.cos(p.a) * d + Math.sin(lt * 0.5 + p.ph) * 12;
    const y =
      H / 2 + Math.sin(p.a) * d * 0.8 + Math.cos(lt * 0.4 + p.ph) * 10 - lt * 8;
    const tw = 0.55 + 0.45 * Math.sin(lt * 2.5 + p.ph);
    c.fillStyle = p.pink
      ? `rgba(255,59,107,${0.7 * tw * fadeOut})`
      : `rgba(203,188,255,${0.55 * tw * fadeOut})`;
    c.fillRect(x, y, p.s, p.s);
  }
  c.restore();
  if (fl > 0) {
    c.fillStyle = `rgba(246,243,255,${fl * 0.9})`;
    c.fillRect(0, 0, W, H);
  }
  // the C forms out of the burst and settles into the lockup
  const L = lockup(P ? 180 : 230);
  const form = eInOut3(seg(lt, 0.08, 0.7));
  c.save();
  c.globalCompositeOperation = "lighter";
  for (let i = 0; i < CM.length; i++) {
    const [px, py, pr, col, al] = CM[i];
    const tx = L.cx + px * L.cH;
    const ty = L.cy + py * L.cH;
    const a0 = (i * 2.399963) % (Math.PI * 2);
    const r0 = Math.max(W, H) * (0.3 + ((i * 7919) % 97) / 140);
    const sx = W / 2 + Math.cos(a0) * r0;
    const sy = H / 2 + Math.sin(a0) * r0 * 0.7;
    // spiral in: interpolate in polar around the target with a turn
    const x =
      lerp(sx, tx, form) + Math.sin(form * Math.PI) * Math.cos(a0 + 1.6) * 80;
    const y =
      lerp(sy, ty, form) + Math.sin(form * Math.PI) * Math.sin(a0 + 1.6) * 80;
    const w = Math.sin(t * 2.3 + i * 1.7) * 0.0025 * L.cH;
    c.fillStyle = `rgba(${col[0]},${col[1]},${col[2]},${Math.min(1, al * 1.1 * fadeOut * (0.3 + 0.7 * form))})`;
    c.beginPath();
    c.arc(x + w, y, Math.max(1.0, pr * L.cH * 1.75), 0, Math.PI * 2);
    c.fill();
  }
  c.restore();
  const sparkOn = seg(lt, 0.55, 0.75);
  const pulse = Math.max(0, 1 - Math.abs(t - B(32)) / 0.25);
  drawSpark(
    c,
    L.cx + SPARK[0] * L.cH,
    L.cy + SPARK[1] * L.cH,
    L.cH / 560,
    sparkOn * fadeOut,
    0.5 * (1 - sparkOn) + 0.6 * pulse,
  );
  drawWordmark(c, L, 0.48, lt, { alpha: fadeOut });
  // the tagline
  const TF = P ? 64 : 60;
  const ty = L.base + TF * (P ? 2.0 : 2.1);
  const words = ["Your", "AI", "remembers."];
  c.font = font(500, TF);
  c.letterSpacing = `${-0.01 * TF}px`;
  const sp = c.measureText(" ").width;
  const ws = words.map((w) => c.measureText(w).width);
  const tw = ws.reduce((a, b) => a + b, 0) + sp * 2;
  let x = W / 2 - tw / 2;
  words.forEach((w, i) => {
    const u = eOut3(seg(lt, 0.95 + i * 0.12, 1.3 + i * 0.12));
    if (u > 0) {
      c.save();
      c.globalAlpha = u * fadeOut;
      if (u < 1) c.filter = `blur(${(1 - u) * 8}px)`;
      if (i === 2) {
        const g = c.createLinearGradient(x, 0, x + ws[i], 0);
        g.addColorStop(0, "#d9ccff");
        g.addColorStop(0.55, LILAC);
        g.addColorStop(1, PINK);
        c.fillStyle = g;
      } else c.fillStyle = "rgba(243,240,255,0.92)";
      c.fillText(w, x, ty + (1 - u) * 18);
      c.restore();
    }
    x += ws[i] + sp;
  });
  // the small line
  const m = eOut3(seg(lt, 1.6, 2.0));
  if (m > 0) {
    const MF = P ? 24 : 21;
    c.font = font(600, MF);
    c.letterSpacing = `${0.32 * MF}px`;
    const label = "MADE IN CODE FROM THE REAL APP";
    const lw = c.measureText(label).width;
    c.fillStyle = `rgba(203,188,255,${0.5 * m * fadeOut})`;
    c.fillText(label, W / 2 - lw / 2, ty + TF * 1.7);
  }
  c.letterSpacing = "0px";
}

// ------------------------------------------------------------------ the edit
// k: motion-blur samples, shutter: in frames (1 = the whole frame time), bloom: strength
const LOOK = {
  vortex: { draw: drawVortex, k: 1, bloom: 0.55 },
  lockup: { draw: drawLockupShot, k: 1, bloom: 0.45 },
  remember: { draw: drawRemember, k: 5, shutter: 0.9, bloom: 0.3 },
  recall: { draw: drawRecall, k: 1, bloom: 0.15 },
  rows: { draw: drawRows, k: 4, shutter: 0.8, bloom: 0.25 },
  kept: {
    draw: drawKept,
    k: 1,
    bloom: 0.45,
    smear: (lt) => ({
      type: "zoom",
      amt: Math.min(
        W * 0.18,
        (Math.abs(keptScale(lt) - keptScale(lt - 1 / FPS)) / keptScale(lt)) *
          W *
          0.9,
      ),
    }),
  },
  ask: { draw: drawAsk, k: 1, bloom: 0.25, smear: askSmear },
  tunnel: {
    draw: drawTunnel,
    k: 2,
    shutter: 0.5,
    bloom: 0.4,
    smear: (lt) => ({
      type: "zoom",
      amt: W * (0.006 + 0.1 * (1 - eOut3(seg(lt, 0, 0.16)))),
    }),
  },
  marks: { draw: drawMarks, k: 2, shutter: 0.6, bloom: 0.2 },
  brain: {
    draw: drawBrain,
    k: (lt) => (lt < 0.62 ? 4 : 2),
    shutter: 0.6,
    bloom: 0.5,
  },
  end: { draw: drawEnd, k: 2, shutter: 0.5, bloom: 0.5 },
};
export const SHOTS = CUTS.map((c) => ({ ...c, ...LOOK[c.name] }));

const [acc, accX] = mk(W, H);
const [sub, subX] = mk(W, H);
const [blm, blmX] = mk(W / 4, H / 4);

function smear(type, amt) {
  const N = Math.min(40, Math.max(8, Math.ceil(amt / 4)));
  accX.globalCompositeOperation = "source-over";
  accX.globalAlpha = 1;
  accX.drawImage(cv, 0, 0);
  ctx.save();
  ctx.globalCompositeOperation = "source-over";
  ctx.fillStyle = "#000";
  ctx.fillRect(0, 0, W, H);
  ctx.globalCompositeOperation = "lighter";
  ctx.globalAlpha = 1 / N;
  for (let i = 0; i < N; i++) {
    const u = i / (N - 1) - 0.5;
    if (type === "h") ctx.drawImage(acc, u * amt, 0);
    else if (type === "v") ctx.drawImage(acc, 0, u * amt);
    else {
      const sc = 1 + (u * amt) / (W / 2);
      ctx.drawImage(
        acc,
        W / 2 - (W * sc) / 2,
        H / 2 - (H * sc) / 2,
        W * sc,
        H * sc,
      );
    }
  }
  ctx.restore();
}

function shotAt(t) {
  for (const s of SHOTS) if (t >= s.a - 1e-9 && t < s.b - 1e-9) return s;
  return SHOTS[SHOTS.length - 1];
}

function frame(n) {
  const t = n / FPS;
  const s = shotAt(t);
  const lt = t - s.a;
  const k = typeof s.k === "function" ? s.k(lt) : s.k;
  if (k <= 1) {
    ctx.save();
    s.draw(ctx, t, lt);
    ctx.restore();
  } else {
    // motion blur: k samples across the shutter, inside the shot (no bleed over a hard cut)
    accX.globalCompositeOperation = "source-over";
    accX.fillStyle = "#000";
    accX.fillRect(0, 0, W, H);
    for (let i = 0; i < k; i++) {
      const dt = ((i + 0.5) / k - 0.5) * ((s.shutter ?? 1) / FPS);
      const ts = clamp(t + dt, s.a, s.b - 1e-4);
      subX.save();
      s.draw(subX, ts, ts - s.a);
      subX.restore();
      accX.globalCompositeOperation = "lighter";
      accX.globalAlpha = 1 / k;
      accX.drawImage(sub, 0, 0);
      accX.globalAlpha = 1;
    }
    ctx.globalCompositeOperation = "source-over";
    ctx.drawImage(acc, 0, 0);
  }
  // a directional smear for whip pans and zooms (a shifted or scaled copy of the frame, many times)
  const sm = s.smear ? s.smear(lt) : null;
  if (sm && sm.amt > 1.5) smear(sm.type, sm.amt);
  // bloom: a blurred quarter-size copy added back
  const bl = s.bloom ?? 0;
  if (bl > 0) {
    blmX.globalCompositeOperation = "source-over";
    blmX.filter = "none";
    blmX.drawImage(cv, 0, 0, W / 4, H / 4);
    ctx.save();
    ctx.globalCompositeOperation = "lighter";
    ctx.globalAlpha = bl;
    ctx.filter = "blur(10px)";
    ctx.drawImage(blm, 0, 0, W, H);
    ctx.restore();
  }
  // vignette
  const v = ctx.createRadialGradient(
    W / 2,
    H / 2,
    Math.min(W, H) * 0.35,
    W / 2,
    H / 2,
    Math.hypot(W, H) * 0.62,
  );
  v.addColorStop(0, "rgba(0,0,0,0)");
  v.addColorStop(
    1,
    `rgba(0,0,0,${s.name === "marks" && lt >= B(1) ? 0.12 : s.name === "recall" ? 0.25 : 0.5})`,
  );
  ctx.fillStyle = v;
  ctx.fillRect(0, 0, W, H);
  // grain
  const gr = SPR.grain[n % 4];
  const r = rng(n * 7 + 1);
  ctx.save();
  ctx.globalCompositeOperation = "overlay";
  ctx.globalAlpha = 0.09;
  const ox = Math.floor(r() * 256);
  const oy = Math.floor(r() * 256);
  for (let y = -oy; y < H; y += 256)
    for (let x = -ox; x < W; x += 256) ctx.drawImage(gr, x, y);
  ctx.globalCompositeOperation = "lighter";
  ctx.globalAlpha = 0.012;
  for (let y = -oy; y < H; y += 256)
    for (let x = -ox; x < W; x += 256) ctx.drawImage(gr, x, y);
  ctx.restore();
  return s.name;
}

window.__motion = {
  ready: load().then(() => true),
  frame,
  frames: Math.round(DURATION * FPS),
  shots: SHOTS.map((s) => ({ name: s.name, a: s.a, b: s.b })),
};
