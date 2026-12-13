// Small WebGL2 helpers: programs, float textures, framebuffers, a full-screen triangle (09 §1.2).

export class GlError extends Error {}

export function compile(gl: WebGL2RenderingContext, type: number, src: string, name: string): WebGLShader {
  const sh = gl.createShader(type)
  if (sh === null) throw new GlError(`createShader failed (${name})`)
  gl.shaderSource(sh, src)
  gl.compileShader(sh)
  if (gl.getShaderParameter(sh, gl.COMPILE_STATUS) !== true) {
    const log = gl.getShaderInfoLog(sh) ?? ''
    gl.deleteShader(sh)
    throw new GlError(`${name}: ${log}`)
  }
  return sh
}

export interface Program {
  prog: WebGLProgram
  u: Record<string, WebGLUniformLocation | null>
}

/** Link a program and look up every active uniform once. */
export function program(gl: WebGL2RenderingContext, vs: string, fs: string, name: string): Program {
  const prog = gl.createProgram()
  gl.attachShader(prog, compile(gl, gl.VERTEX_SHADER, vs, `${name}.vs`))
  gl.attachShader(prog, compile(gl, gl.FRAGMENT_SHADER, fs, `${name}.fs`))
  gl.linkProgram(prog)
  if (gl.getProgramParameter(prog, gl.LINK_STATUS) !== true) {
    throw new GlError(`${name}: ${gl.getProgramInfoLog(prog) ?? 'link failed'}`)
  }
  const u: Record<string, WebGLUniformLocation | null> = {}
  const n = gl.getProgramParameter(prog, gl.ACTIVE_UNIFORMS) as number
  for (let i = 0; i < n; i++) {
    const info = gl.getActiveUniform(prog, i)
    if (info === null) continue
    const base = info.name.replace(/\[0\]$/, '')
    u[base] = gl.getUniformLocation(prog, info.name)
  }
  return { prog, u }
}

export type TexFormat =
  'rgba32f' | 'rg32f' | 'rgba16f' | 'rg16f' | 'r16f' | 'r11g11b10f' | 'rgba32ui' | 'rgba8' | 'r8' | 'r32ui'

// GL enum values (fixed by the WebGL2 standard), so the module loads without a context (tests)
const GL = {
  RGBA32F: 0x8814,
  RG32F: 0x8230,
  RGBA16F: 0x881a,
  RG16F: 0x822f,
  R16F: 0x822d,
  R11F_G11F_B10F: 0x8c3a,
  RGB: 0x1907,
  RGBA32UI: 0x8d70,
  RGBA8: 0x8058,
  R8: 0x8229,
  R32UI: 0x8236,
  RGBA: 0x1908,
  RG: 0x8227,
  RED: 0x1903,
  RGBA_INTEGER: 0x8d99,
  RED_INTEGER: 0x8d94,
  FLOAT: 0x1406,
  HALF_FLOAT: 0x140b,
  UNSIGNED_INT: 0x1405,
  UNSIGNED_BYTE: 0x1401,
} as const

const FORMATS: Record<TexFormat, [number, number, number]> = {
  rgba32f: [GL.RGBA32F, GL.RGBA, GL.FLOAT],
  rg32f: [GL.RG32F, GL.RG, GL.FLOAT],
  rgba16f: [GL.RGBA16F, GL.RGBA, GL.HALF_FLOAT],
  rg16f: [GL.RG16F, GL.RG, GL.HALF_FLOAT],
  r16f: [GL.R16F, GL.RED, GL.HALF_FLOAT],
  r11g11b10f: [GL.R11F_G11F_B10F, GL.RGB, GL.HALF_FLOAT],
  rgba32ui: [GL.RGBA32UI, GL.RGBA_INTEGER, GL.UNSIGNED_INT],
  rgba8: [GL.RGBA8, GL.RGBA, GL.UNSIGNED_BYTE],
  r8: [GL.R8, GL.RED, GL.UNSIGNED_BYTE],
  r32ui: [GL.R32UI, GL.RED_INTEGER, GL.UNSIGNED_INT],
}

/** Bytes per texel in GPU memory (spec 20: the engine counts what its targets cost). */
export const TEXEL_BYTES: Record<TexFormat, number> = {
  rgba32f: 16,
  rg32f: 8,
  rgba16f: 8,
  rg16f: 4,
  r16f: 2,
  r11g11b10f: 4,
  rgba32ui: 16,
  rgba8: 4,
  r8: 1,
  r32ui: 4,
}

/** GPU bytes of one texture (no mip levels: the engine never allocates any). */
export const texBytes = (t: Tex): number => t.w * t.h * TEXEL_BYTES[t.format]

export interface Tex {
  tex: WebGLTexture
  w: number
  h: number
  format: TexFormat
}

export function texture(
  gl: WebGL2RenderingContext,
  w: number,
  h: number,
  format: TexFormat,
  linear = false,
  data: ArrayBufferView | null = null,
): Tex {
  const tex = gl.createTexture()
  const [internal, fmt, type] = FORMATS[format]
  gl.bindTexture(gl.TEXTURE_2D, tex)
  // immutable storage of exactly one level: WebKit's ANGLE (Metal) gives a texture made by
  // texImage2D room for more than its one level — measured 1.33–1.5 × its size (an RGBA16F target of
  // 2480 × 1744: 46 MB instead of 35; RGBA32F 1024 × 160: 3.8 MB instead of 2.6) (spec 20 §3.3)
  gl.texStorage2D(gl.TEXTURE_2D, 1, internal, w, h)
  if (data !== null) gl.texSubImage2D(gl.TEXTURE_2D, 0, 0, 0, w, h, fmt, type, data)
  const filter = linear ? gl.LINEAR : gl.NEAREST
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, filter)
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, filter)
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE)
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE)
  return { tex, w, h, format }
}

/** Upload the first `texels` texels of a texture straight from `data` (`comps` values per texel): whole
 *  rows without a copy, the last partial row through `tail` — one zero-padded row the caller keeps.
 *  No padded copy of the whole array is made (spec 20 §3.3: a 2.6 MB copy per upload, per frame while
 *  sizes morph, was garbage the page's memory grew on). */
export function uploadTexels(
  gl: WebGL2RenderingContext,
  t: Tex,
  data: Float32Array | Uint32Array,
  texels: number,
  comps: number,
  tail: Float32Array | Uint32Array,
): void {
  const full = Math.min(t.h, Math.floor(texels / t.w))
  if (full > 0) uploadRows(gl, t, 0, full, data.subarray(0, full * t.w * comps))
  const rest = Math.min(texels, t.w * t.h) - full * t.w
  if (rest <= 0) return
  tail.fill(0)
  tail.set(data.subarray(full * t.w * comps, (full * t.w + rest) * comps))
  uploadRows(gl, t, full, 1, tail)
}

/** Upload rows [y0, y0 + rows) of a texture from a typed array laid out width-major. */
export function uploadRows(
  gl: WebGL2RenderingContext,
  t: Tex,
  y0: number,
  rows: number,
  data: ArrayBufferView,
): void {
  const [, fmt, type] = FORMATS[t.format]
  gl.bindTexture(gl.TEXTURE_2D, t.tex)
  gl.texSubImage2D(gl.TEXTURE_2D, 0, 0, y0, t.w, rows, fmt, type, data)
}

export function framebuffer(gl: WebGL2RenderingContext, targets: Tex[]): WebGLFramebuffer {
  const fb = gl.createFramebuffer()
  gl.bindFramebuffer(gl.FRAMEBUFFER, fb)
  const bufs: number[] = []
  targets.forEach((t, i) => {
    gl.framebufferTexture2D(gl.FRAMEBUFFER, gl.COLOR_ATTACHMENT0 + i, gl.TEXTURE_2D, t.tex, 0)
    bufs.push(gl.COLOR_ATTACHMENT0 + i)
  })
  gl.drawBuffers(bufs)
  const status = gl.checkFramebufferStatus(gl.FRAMEBUFFER)
  gl.bindFramebuffer(gl.FRAMEBUFFER, null)
  if (status !== gl.FRAMEBUFFER_COMPLETE)
    throw new GlError(`framebuffer incomplete: 0x${status.toString(16)}`)
  return fb
}

/** Full-screen triangle vertex shader; `vUv` in [0,1]. */
export const FULLSCREEN_VS = `#version 300 es
out vec2 vUv;
void main() {
  vec2 p = vec2((gl_VertexID << 1) & 2, gl_VertexID & 2);
  vUv = p;
  gl_Position = vec4(p * 2.0 - 1.0, 0.0, 1.0);
}`

export function bindTex(
  gl: WebGL2RenderingContext,
  unit: number,
  t: Tex,
  loc: WebGLUniformLocation | null | undefined,
): void {
  gl.activeTexture(gl.TEXTURE0 + unit)
  gl.bindTexture(gl.TEXTURE_2D, t.tex)
  if (loc !== undefined && loc !== null) gl.uniform1i(loc, unit)
}
