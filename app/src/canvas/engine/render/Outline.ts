// Brain outline (09 §5.1.9): the brain mesh drawn as a faint silhouette. Only where the surface turns
// edge-on to the eye (|n·v| < 0.18) does it light up in --text, plus a very weak fill (0.02 × alpha).
// It breathes with the crown. Not particles: no data colour, no picking.
import { program, type Program } from '../gl'
import type { Mat4, Vec3 } from '../math'

const VS = /* glsl */ `#version 300 es
in vec3 aPos;
in vec3 aNormal;
uniform mat4 uViewProj;
uniform vec3 uCenter;
uniform float uBreath;
out vec3 vNormal;
out vec3 vWorld;
void main() {
  vec3 p = uCenter + (aPos - uCenter) * uBreath;
  vNormal = aNormal;
  vWorld = p;
  gl_Position = uViewProj * vec4(p, 1.0);
}`

const FS = /* glsl */ `#version 300 es
precision highp float;
in vec3 vNormal;
in vec3 vWorld;
uniform vec3 uEye;
uniform vec3 uColor;
uniform float uAlpha;
uniform float uCover;   // ink (light themes): the line covers the paper instead of adding light
layout(location = 0) out vec4 o;
layout(location = 1) out vec4 oDepthW; // the outline takes no part in the DOF depth
void main() {
  vec3 v = normalize(uEye - vWorld);
  float facing = abs(dot(normalize(vNormal), v));
  float edge = 1.0 - smoothstep(0.0, 0.18, facing);
  float a = uAlpha * (edge * 0.55 + 0.02);
  // alpha 0: the HDR target's alpha is the weight of the DOF's mean depth (post/Post.ts), and the
  // outline takes no part in it
  o = vec4(uColor * a, uCover > 0.5 ? a : 0.0);
  oDepthW = vec4(0.0);
}`

export class Outline {
  private prog: Program
  private vao: WebGLVertexArrayObject
  private count = 0

  constructor(
    private gl: WebGL2RenderingContext,
    mesh: { positions: Float32Array; normals: Float32Array; indices: Uint32Array },
  ) {
    this.prog = program(gl, VS, FS, 'outline')
    this.vao = gl.createVertexArray()
    gl.bindVertexArray(this.vao)
    const attr = (name: string, data: Float32Array): void => {
      const buf = gl.createBuffer()
      gl.bindBuffer(gl.ARRAY_BUFFER, buf)
      gl.bufferData(gl.ARRAY_BUFFER, data, gl.STATIC_DRAW)
      const loc = gl.getAttribLocation(this.prog.prog, name)
      gl.enableVertexAttribArray(loc)
      gl.vertexAttribPointer(loc, 3, gl.FLOAT, false, 0, 0)
    }
    attr('aPos', mesh.positions)
    attr('aNormal', mesh.normals)
    const ib = gl.createBuffer()
    gl.bindBuffer(gl.ELEMENT_ARRAY_BUFFER, ib)
    gl.bufferData(gl.ELEMENT_ARRAY_BUFFER, mesh.indices, gl.STATIC_DRAW)
    this.count = mesh.indices.length
    gl.bindVertexArray(null)
  }

  draw(
    viewProj: Mat4,
    eye: Vec3,
    center: Vec3,
    breath: number,
    color: [number, number, number],
    alpha: number,
    ink = false,
  ): void {
    if (alpha <= 0 || this.count === 0) return
    const gl = this.gl
    const p = this.prog
    gl.useProgram(p.prog)
    gl.uniformMatrix4fv(p.u['uViewProj'] ?? null, false, viewProj)
    gl.uniform3fv(p.u['uEye'] ?? null, eye)
    gl.uniform3fv(p.u['uCenter'] ?? null, center)
    gl.uniform1f(p.u['uBreath'] ?? null, breath)
    gl.uniform3fv(p.u['uColor'] ?? null, color)
    gl.uniform1f(p.u['uAlpha'] ?? null, alpha)
    gl.uniform1f(p.u['uCover'] ?? null, ink ? 1 : 0)
    gl.enable(gl.BLEND)
    gl.blendFunc(gl.ONE, gl.ONE)
    gl.bindVertexArray(this.vao)
    gl.drawElements(gl.TRIANGLES, this.count, gl.UNSIGNED_INT, 0)
    gl.bindVertexArray(null)
    gl.disable(gl.BLEND)
  }
}
