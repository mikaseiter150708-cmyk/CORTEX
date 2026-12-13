// Flow paths (09 §1.6 F_signature, D-115): a form may give its points a curve to travel along instead
// of a direction. The anatomy does: the spinal cord from its tip up into the brainstem, and every nerve
// branch from its root on the cord out to each of its tips, along the branch's own bends. A path is
// PATH_N points spaced evenly by arc length (x y z, w = arc length from the start), one row per path.
// Per particle the simulation reads (path + 1, arc length of its own place on the path); 0 = no path.

/** points per path (evenly spaced by arc length) */
export const PATH_N = 64

/** Resample a polyline (x y z per point) to PATH_N points evenly spaced by arc length; written into
 *  `out` at row `row` (4 floats per point, w = arc length). Returns the path's length. */
export function resamplePath(pts: ArrayLike<number>, out: Float32Array, row: number): number {
  const k = Math.floor(pts.length / 3)
  const cum = new Float64Array(Math.max(1, k))
  for (let i = 1; i < k; i++)
    cum[i] =
      (cum[i - 1] ?? 0) +
      Math.hypot(
        (pts[i * 3] ?? 0) - (pts[i * 3 - 3] ?? 0),
        (pts[i * 3 + 1] ?? 0) - (pts[i * 3 - 2] ?? 0),
        (pts[i * 3 + 2] ?? 0) - (pts[i * 3 - 1] ?? 0),
      )
  const L = cum[k - 1] ?? 0
  let j = 0
  for (let n = 0; n < PATH_N; n++) {
    const s = (L * n) / (PATH_N - 1)
    while (j < k - 2 && (cum[j + 1] ?? 0) < s) j++
    const seg = (cum[j + 1] ?? 0) - (cum[j] ?? 0)
    const t = k < 2 || seg <= 0 ? 0 : Math.min(1, Math.max(0, (s - (cum[j] ?? 0)) / seg))
    const o = (row * PATH_N + n) * 4
    const j1 = Math.min(k - 1, j + 1)
    for (let a = 0; a < 3; a++)
      out[o + a] = (pts[j * 3 + a] ?? 0) + ((pts[j1 * 3 + a] ?? 0) - (pts[j * 3 + a] ?? 0)) * t
    out[o + 3] = s
  }
  return L
}

/** The point at arc length `s` on path `p` and the path's direction there (pathAt of SIM_FS). */
export function pathAt(
  paths: Float32Array,
  p: number,
  s: number,
): { at: [number, number, number]; dir: [number, number, number] } {
  const row = p * PATH_N * 4
  const L = paths[row + (PATH_N - 1) * 4 + 3] ?? 0
  const f = Math.min(Math.max(s / Math.max(L, 1e-5), 0), 1) * (PATH_N - 1)
  const i0 = Math.min(Math.floor(f), PATH_N - 2)
  const t = f - i0
  const a = row + i0 * 4
  const b = a + 4
  const at: [number, number, number] = [0, 0, 0]
  const d: [number, number, number] = [0, 0, 0]
  for (let k = 0; k < 3; k++) {
    const va = paths[a + k] ?? 0
    const vb = paths[b + k] ?? 0
    at[k] = va + (vb - va) * t
    d[k] = vb - va
  }
  d[0] += 1e-6
  const l = Math.max(Math.hypot(d[0], d[1], d[2]), 1e-12)
  return { at, dir: [d[0] / l, d[1] / l, d[2] / l] }
}

/** The travel window of a point on a path of length L: where its comet starts and how long it runs,
 *  so the window lies on the path and holds the point's own place (W = min(flowLen, L)). */
export function pathWindow(s0: number, L: number, flowLen: number): { w0: number; w: number } {
  const w = Math.min(flowLen, L)
  return { w0: Math.min(Math.max(s0 - 0.5 * w, 0), Math.max(0, L - w)), w }
}

/** GLSL of `pathAt` for the simulation (paths in `uPaths`, PATH_N texels per row). */
export const PATH_GLSL = /* glsl */ `
const int PATH_N = ${String(PATH_N)};
vec3 pathAt(int p, float s, out vec3 dir) {
  float L = texelFetch(uPaths, ivec2(PATH_N - 1, p), 0).w;
  float f = clamp(s / max(L, 1e-5), 0.0, 1.0) * float(PATH_N - 1);
  int i0 = min(int(floor(f)), PATH_N - 2);
  vec4 a = texelFetch(uPaths, ivec2(i0, p), 0);
  vec4 b = texelFetch(uPaths, ivec2(i0 + 1, p), 0);
  dir = normalize(b.xyz - a.xyz + vec3(1e-6, 0.0, 0.0));
  return mix(a.xyz, b.xyz, f - float(i0));
}
`

/** WGSL of `pathAt` (paths in the storage buffer `paths`). */
export const PATH_WGSL = /* wgsl */ `
const PATH_N = ${String(PATH_N)}u;
struct PathPt { at: vec3f, dir: vec3f };
fn pathAt(p: u32, s: f32) -> PathPt {
  let row = p * PATH_N;
  let L = paths[row + PATH_N - 1u].w;
  let f = clamp(s / max(L, 1e-5), 0.0, 1.0) * f32(PATH_N - 1u);
  let i0 = min(u32(floor(f)), PATH_N - 2u);
  let a = paths[row + i0];
  let b = paths[row + i0 + 1u];
  var o: PathPt;
  o.dir = normalize(b.xyz - a.xyz + vec3f(1e-6, 0.0, 0.0));
  o.at = mix(a.xyz, b.xyz, f - f32(i0));
  return o;
}
`
