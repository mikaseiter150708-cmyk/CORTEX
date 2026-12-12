// Simplex noise with analytic gradient and the curl field built from it (09 §1.7).
// GLSL after "webgl-noise" noise3Dgrad by Stefan Gustavson and Ashima Arts (MIT); the TypeScript port
// below is the CPU reference used by tests and the canvas2d fallback.

export const NOISE_GLSL = /* glsl */ `
vec3 mod289(vec3 x) { return x - floor(x * (1.0 / 289.0)) * 289.0; }
vec4 mod289(vec4 x) { return x - floor(x * (1.0 / 289.0)) * 289.0; }
vec4 permute(vec4 x) { return mod289(((x * 34.0) + 10.0) * x); }
vec4 taylorInvSqrt(vec4 r) { return 1.79284291400159 - 0.85373472095314 * r; }

// value in w, gradient in xyz
vec4 snoiseGrad(vec3 v) {
  const vec2 C = vec2(1.0 / 6.0, 1.0 / 3.0);
  const vec4 D = vec4(0.0, 0.5, 1.0, 2.0);
  vec3 i = floor(v + dot(v, C.yyy));
  vec3 x0 = v - i + dot(i, C.xxx);
  vec3 g = step(x0.yzx, x0.xyz);
  vec3 l = 1.0 - g;
  vec3 i1 = min(g.xyz, l.zxy);
  vec3 i2 = max(g.xyz, l.zxy);
  vec3 x1 = x0 - i1 + C.xxx;
  vec3 x2 = x0 - i2 + C.yyy;
  vec3 x3 = x0 - D.yyy;
  i = mod289(i);
  vec4 p = permute(permute(permute(i.z + vec4(0.0, i1.z, i2.z, 1.0)) + i.y + vec4(0.0, i1.y, i2.y, 1.0)) + i.x + vec4(0.0, i1.x, i2.x, 1.0));
  float n_ = 0.142857142857;
  vec3 ns = n_ * D.wyz - D.xzx;
  vec4 j = p - 49.0 * floor(p * ns.z * ns.z);
  vec4 x_ = floor(j * ns.z);
  vec4 y_ = floor(j - 7.0 * x_);
  vec4 x = x_ * ns.x + ns.yyyy;
  vec4 y = y_ * ns.x + ns.yyyy;
  vec4 h = 1.0 - abs(x) - abs(y);
  vec4 b0 = vec4(x.xy, y.xy);
  vec4 b1 = vec4(x.zw, y.zw);
  vec4 s0 = floor(b0) * 2.0 + 1.0;
  vec4 s1 = floor(b1) * 2.0 + 1.0;
  vec4 sh = -step(h, vec4(0.0));
  vec4 a0 = b0.xzyw + s0.xzyw * sh.xxyy;
  vec4 a1 = b1.xzyw + s1.xzyw * sh.zzww;
  vec3 p0 = vec3(a0.xy, h.x);
  vec3 p1 = vec3(a0.zw, h.y);
  vec3 p2 = vec3(a1.xy, h.z);
  vec3 p3 = vec3(a1.zw, h.w);
  vec4 norm = taylorInvSqrt(vec4(dot(p0, p0), dot(p1, p1), dot(p2, p2), dot(p3, p3)));
  p0 *= norm.x; p1 *= norm.y; p2 *= norm.z; p3 *= norm.w;
  vec4 m = max(0.5 - vec4(dot(x0, x0), dot(x1, x1), dot(x2, x2), dot(x3, x3)), 0.0);
  vec4 m2 = m * m;
  vec4 m4 = m2 * m2;
  vec4 pdotx = vec4(dot(p0, x0), dot(p1, x1), dot(p2, x2), dot(p3, x3));
  vec4 temp = m2 * m * pdotx;
  vec3 grad = -8.0 * (temp.x * x0 + temp.y * x1 + temp.z * x2 + temp.w * x3);
  grad += m4.x * p0 + m4.y * p1 + m4.z * p2 + m4.w * p3;
  return vec4(grad * 105.0, 105.0 * dot(m4, pdotx));
}

// divergence-free flow: curl of a three-component potential (09 §1.7)
vec3 curlNoise(vec3 p) {
  vec3 gx = snoiseGrad(p).xyz;
  vec3 gy = snoiseGrad(p + vec3(31.416, -47.853, 12.793)).xyz;
  vec3 gz = snoiseGrad(p + vec3(-233.145, -113.408, -185.31)).xyz;
  return vec3(gz.y - gy.z, gx.z - gz.x, gy.x - gx.y);
}

uint hashU(uint x) {
  x ^= x >> 16; x *= 0x7feb352dU; x ^= x >> 15; x *= 0x846ca68bU; x ^= x >> 16;
  return x;
}
float hash01(uint x) { return float(hashU(x) & 0x00FFFFFFU) / 16777216.0; }
`

// ---------- CPU reference (same math) ----------

const mod289 = (x: number): number => x - Math.floor(x * (1 / 289)) * 289
const permute = (x: number): number => mod289((x * 34 + 10) * x)
const tis = (r: number): number => 1.79284291400159 - 0.85373472095314 * r
const step = (edge: number, x: number): number => (x < edge ? 0 : 1)

type V3 = [number, number, number]

/** Simplex noise value and gradient: [gx, gy, gz, value]. */
export function snoiseGrad(vx: number, vy: number, vz: number): [number, number, number, number] {
  const C0 = 1 / 6
  const C1 = 1 / 3
  const s = (vx + vy + vz) * C1
  let ix = Math.floor(vx + s)
  let iy = Math.floor(vy + s)
  let iz = Math.floor(vz + s)
  const t = (ix + iy + iz) * C0
  const x0: V3 = [vx - ix + t, vy - iy + t, vz - iz + t]
  const g: V3 = [step(x0[1], x0[0]), step(x0[2], x0[1]), step(x0[0], x0[2])]
  const l: V3 = [1 - g[0], 1 - g[1], 1 - g[2]]
  const i1: V3 = [Math.min(g[0], l[2]), Math.min(g[1], l[0]), Math.min(g[2], l[1])]
  const i2: V3 = [Math.max(g[0], l[2]), Math.max(g[1], l[0]), Math.max(g[2], l[1])]
  const x1: V3 = [x0[0] - i1[0] + C0, x0[1] - i1[1] + C0, x0[2] - i1[2] + C0]
  const x2: V3 = [x0[0] - i2[0] + C1, x0[1] - i2[1] + C1, x0[2] - i2[2] + C1]
  const x3: V3 = [x0[0] - 0.5, x0[1] - 0.5, x0[2] - 0.5]
  ix = mod289(ix)
  iy = mod289(iy)
  iz = mod289(iz)
  const zs = [0, i1[2], i2[2], 1]
  const ys = [0, i1[1], i2[1], 1]
  const xs = [0, i1[0], i2[0], 1]
  const p = [0, 1, 2, 3].map((k) =>
    permute(permute(permute(iz + (zs[k] ?? 0)) + iy + (ys[k] ?? 0)) + ix + (xs[k] ?? 0)),
  )
  // the lattice picks below are floor() decisions on products with n_ ≈ 1/7; the GPU makes them in
  // float32, where n_ rounds above 1/7 (7·n_ ≥ 1), so they are rounded to float32 here as well
  const f = Math.fround
  const n_ = f(0.142857142857)
  const ns: V3 = [f(n_ * 2), f(n_ * 0.5 - 1), n_]
  const grads: V3[] = []
  for (let k = 0; k < 4; k++) {
    const pk = p[k] ?? 0
    const j = pk - 49 * Math.floor(f(f(pk * ns[2]) * ns[2]))
    const xq = Math.floor(f(j * ns[2]))
    const yq = Math.floor(j - 7 * xq)
    const x = xq * ns[0] + ns[1]
    const y = yq * ns[0] + ns[1]
    const h = 1 - Math.abs(x) - Math.abs(y)
    const sx = Math.floor(x) * 2 + 1
    const sy = Math.floor(y) * 2 + 1
    const shk = -step(h, 0)
    grads.push([x + sx * shk, y + sy * shk, h])
  }
  const xsArr = [x0, x1, x2, x3]
  let value = 0
  const gr: V3 = [0, 0, 0]
  for (let k = 0; k < 4; k++) {
    const pg = grads[k] ?? [0, 0, 0]
    const nrm = tis(pg[0] * pg[0] + pg[1] * pg[1] + pg[2] * pg[2])
    const pp: V3 = [pg[0] * nrm, pg[1] * nrm, pg[2] * nrm]
    const xk = xsArr[k] ?? x0
    const m = Math.max(0.5 - (xk[0] * xk[0] + xk[1] * xk[1] + xk[2] * xk[2]), 0)
    const m2 = m * m
    const m4 = m2 * m2
    const pdotx = pp[0] * xk[0] + pp[1] * xk[1] + pp[2] * xk[2]
    const temp = m2 * m * pdotx
    for (let a = 0; a < 3; a++) gr[a] = (gr[a] ?? 0) - 8 * temp * (xk[a] ?? 0) + m4 * (pp[a] ?? 0)
    value += m4 * pdotx
  }
  return [gr[0] * 105, gr[1] * 105, gr[2] * 105, value * 105]
}

export function curlNoise(x: number, y: number, z: number): V3 {
  const gx = snoiseGrad(x, y, z)
  const gy = snoiseGrad(x + 31.416, y - 47.853, z + 12.793)
  const gz = snoiseGrad(x - 233.145, y - 113.408, z - 185.31)
  return [gz[1] - gy[2], gx[2] - gz[0], gy[0] - gx[1]]
}
