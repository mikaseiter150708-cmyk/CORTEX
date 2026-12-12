// GPU picking (09 §1.12): the points are drawn once more at half resolution into an integer target,
// writing oid + 1, nearest in front wins (depth test). Only a 5 × 5 window around the cursor is ever
// read, so only that window is drawn: the vertex shader moves and scales it to fill a 5 × 5 target
// (a pick matrix), and every sprite outside it is clipped before the GPU lists or shades it — no
// second pass over the whole picture, no target of half the canvas (spec 20 §3.3). The window is read
// back asynchronously (pixel pack buffer + fence) and arrives one or two frames later; the winner is
// the non-empty id closest to the centre. Main-thread cost is a few uniforms and one small copy.
import { bindTex, program, type Program, type Tex } from '../gl'
import { POINTS_VS, SPRITE_VERTS, setAnat, type PointUniforms } from '../render/Points'

const PICK_FS = /* glsl */ `#version 300 es
precision highp float; precision highp int;
in vec2 vUv;
flat in uint vOid;
out uint oId;
void main() {
  if (dot(vUv, vUv) > 1.0) discard;
  oId = vOid + 1u;
}`

const WIN = 5

/** The read window around a cursor position: the picture at half resolution is `w × h` pixels, the
 *  window starts at pixel (`px`, `py`) of it (GL origin: bottom left) and never leaves it; `centre` and
 *  `scale` (NDC of that picture) are what the vertex shader needs to make the window the whole target. */
export function pickWindow(
  xCss: number,
  yCss: number,
  cssW: number,
  cssH: number,
): { w: number; h: number; px: number; py: number; centre: [number, number]; scale: [number, number] } {
  const w = Math.max(WIN, Math.round(cssW / 2))
  const h = Math.max(WIN, Math.round(cssH / 2))
  const px = Math.min(w - WIN, Math.max(0, Math.round(xCss / 2) - (WIN - 1) / 2))
  const py = Math.min(h - WIN, Math.max(0, h - 1 - Math.round(yCss / 2) - (WIN - 1) / 2))
  return {
    w,
    h,
    px,
    py,
    centre: [(2 * (px + WIN / 2)) / w - 1, (2 * (py + WIN / 2)) / h - 1],
    scale: [w / WIN, h / WIN],
  }
}

export class Picker {
  private prog: Program
  private vao: WebGLVertexArrayObject
  private tex: WebGLTexture | null = null
  private depth: WebGLRenderbuffer | null = null
  private fb: WebGLFramebuffer | null = null
  private pbo: WebGLBuffer
  private fence: WebGLSync | null = null
  private readonly out = new Uint32Array(WIN * WIN * 4)
  /** last result: oid under the cursor or -1 */
  result = -1

  constructor(private gl: WebGL2RenderingContext) {
    const vs = POINTS_VS.replace('#version 300 es\n', '#version 300 es\n#define PICK\n')
    this.prog = program(gl, vs, PICK_FS, 'pick')
    this.vao = gl.createVertexArray() // no attributes: everything comes from the vertex number
    this.pbo = gl.createBuffer()
    gl.bindBuffer(gl.PIXEL_PACK_BUFFER, this.pbo)
    gl.bufferData(gl.PIXEL_PACK_BUFFER, this.out.byteLength, gl.STREAM_READ)
    gl.bindBuffer(gl.PIXEL_PACK_BUFFER, null)
  }

  /** The WIN × WIN ID target and its depth buffer, made on first use. */
  private ensure(): void {
    if (this.fb !== null) return
    const gl = this.gl
    this.tex = gl.createTexture()
    gl.bindTexture(gl.TEXTURE_2D, this.tex)
    // one channel holds the id
    gl.texImage2D(gl.TEXTURE_2D, 0, gl.R32UI, WIN, WIN, 0, gl.RED_INTEGER, gl.UNSIGNED_INT, null)
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.NEAREST)
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.NEAREST)
    this.depth = gl.createRenderbuffer()
    gl.bindRenderbuffer(gl.RENDERBUFFER, this.depth)
    gl.renderbufferStorage(gl.RENDERBUFFER, gl.DEPTH_COMPONENT24, WIN, WIN)
    this.fb = gl.createFramebuffer()
    gl.bindFramebuffer(gl.FRAMEBUFFER, this.fb)
    gl.framebufferTexture2D(gl.FRAMEBUFFER, gl.COLOR_ATTACHMENT0, gl.TEXTURE_2D, this.tex, 0)
    gl.framebufferRenderbuffer(gl.FRAMEBUFFER, gl.DEPTH_ATTACHMENT, gl.RENDERBUFFER, this.depth)
    gl.bindFramebuffer(gl.FRAMEBUFFER, null)
  }

  /** GPU bytes of the ID target and its depth buffer as allocated now. */
  bytes(): number {
    return this.fb === null ? 0 : WIN * WIN * 8
  }

  /** Free the ID target (pointer away from the canvas, window hidden); the next pick builds it again. */
  release(): void {
    const gl = this.gl
    if (this.fence !== null) {
      gl.deleteSync(this.fence)
      this.fence = null
    }
    if (this.tex !== null) gl.deleteTexture(this.tex)
    if (this.depth !== null) gl.deleteRenderbuffer(this.depth)
    if (this.fb !== null) gl.deleteFramebuffer(this.fb)
    this.tex = null
    this.depth = null
    this.fb = null
  }

  /** Delete everything this object made (the engine is disposed). */
  dispose(): void {
    this.release()
    this.gl.deleteBuffer(this.pbo)
    this.gl.deleteVertexArray(this.vao)
    this.gl.deleteProgram(this.prog.prog)
  }

  /** Collect a finished readback, if any. Returns true when `result` changed. */
  poll(): boolean {
    const gl = this.gl
    if (this.fence === null) return false
    const st = gl.clientWaitSync(this.fence, 0, 0)
    if (st === gl.TIMEOUT_EXPIRED) return false
    gl.deleteSync(this.fence)
    this.fence = null
    gl.bindBuffer(gl.PIXEL_PACK_BUFFER, this.pbo)
    gl.getBufferSubData(gl.PIXEL_PACK_BUFFER, 0, this.out)
    gl.bindBuffer(gl.PIXEL_PACK_BUFFER, null)
    let best = -1
    let bestD = Infinity
    const c = (WIN - 1) / 2
    for (let y = 0; y < WIN; y++)
      for (let x = 0; x < WIN; x++) {
        const id = this.out[(y * WIN + x) * 4] ?? 0
        if (id === 0) continue
        const d = (x - c) * (x - c) + (y - c) * (y - c)
        if (d < bestD) {
          bestD = d
          best = id - 1
        }
      }
    const changed = best !== this.result
    this.result = best
    return changed
  }

  /** Draw the ID pass and start reading the window around a CSS-pixel position. */
  pick(
    xCss: number,
    yCss: number,
    cssW: number,
    cssH: number,
    count: number,
    tex: { pos: Tex; vel: Tex; meta: Tex; aux?: Tex | null },
    u: PointUniforms,
  ): void {
    if (this.fence !== null) return // one readback in flight at a time
    const gl = this.gl
    const { w, h, centre, scale } = pickWindow(xCss, yCss, cssW, cssH)
    this.ensure()
    gl.bindFramebuffer(gl.FRAMEBUFFER, this.fb)
    gl.viewport(0, 0, WIN, WIN)
    gl.clearBufferuiv(gl.COLOR, 0, new Uint32Array(4))
    gl.clearBufferfv(gl.DEPTH, 0, new Float32Array([1]))
    gl.enable(gl.DEPTH_TEST)
    gl.depthFunc(gl.LESS)
    gl.disable(gl.BLEND)
    const p = this.prog
    gl.useProgram(p.prog)
    bindTex(gl, 0, tex.pos, p.u['uPos'])
    bindTex(gl, 1, tex.vel, p.u['uVel'])
    bindTex(gl, 2, tex.meta, p.u['uMeta'])
    // the explosion and the cut move and hide points: the picking sees them where they are drawn
    setAnat(gl, p, tex.aux ?? null, 3, u.anat)
    gl.uniformMatrix4fv(p.u['uViewProj'] ?? null, false, u.viewProj)
    gl.uniform2f(p.u['uViewport'] ?? null, w, h)
    gl.uniform1f(p.u['uDpr'] ?? null, 0.5) // half resolution of CSS pixels
    gl.uniform1f(p.u['uBaseSize'] ?? null, u.baseSize)
    gl.uniform1f(p.u['uStretch'] ?? null, 0)
    gl.uniform1f(p.u['uFocal'] ?? null, u.focal)
    gl.uniform1f(p.u['uSizeScale'] ?? null, u.sizeScale)
    gl.uniform1f(p.u['uPickMin'] ?? null, 6)
    // window centre in NDC of the w × h picture, and the factor that makes the window the whole target
    gl.uniform4f(p.u['uPickWindow'] ?? null, centre[0], centre[1], scale[0], scale[1])
    gl.uniform2fv(p.u['uTimeWindow'] ?? null, u.timeWindow)
    // the window as it stands, without its transition: left at their defaults (previous window 0…0,
    // mix 0) these made every dated entry "just entering at size 0", so the ID pass drew none of them
    // and hover never found a record
    gl.uniform2fv(p.u['uTimeWindowPrev'] ?? null, u.timeWindow)
    gl.uniform1f(p.u['uWindowMix'] ?? null, 1)
    gl.uniform1f(p.u['uWindowMode'] ?? null, 2)
    gl.uniform1i(p.u['uHover'] ?? null, -1)
    gl.uniform1i(p.u['uSelected'] ?? null, -1)
    gl.uniform2f(p.u['uSelPop'] ?? null, 1, 1)
    gl.uniform1f(p.u['uMind'] ?? null, 1)
    gl.uniform1f(p.u['uStructure'] ?? null, 0)
    gl.uniform1f(p.u['uTissueOcc'] ?? null, 0)
    gl.bindVertexArray(this.vao)
    gl.drawArrays(gl.TRIANGLES, 0, SPRITE_VERTS * count)
    gl.bindVertexArray(null)
    gl.disable(gl.DEPTH_TEST)
    gl.bindBuffer(gl.PIXEL_PACK_BUFFER, this.pbo)
    gl.readPixels(0, 0, WIN, WIN, gl.RGBA_INTEGER, gl.UNSIGNED_INT, 0)
    gl.bindBuffer(gl.PIXEL_PACK_BUFFER, null)
    gl.bindFramebuffer(gl.FRAMEBUFFER, null)
    this.fence = gl.fenceSync(gl.SYNC_GPU_COMMANDS_COMPLETE, 0)
  }
}
