// Streams and recall firing of the anatomy (spec 16 §2.3, phase 6): light particles that run along the
// real paths — up the cord and in along the nerve branches (time runs from the old end to the new), and
// pulses that run along the brain's net of gyri between the regions a recall touches. Positions come
// from the CPU each frame (layouts/anatomyFx.ts); they are drawn additive into the HDR target after the
// points, so bloom, exposure and the tone curve treat them like every other light. The cord and the
// nerves swing (Sim: flag 64): the vertex shader swings the streams with them, and the explosion and
// the cut plane move and hide them like the points.
import { program, type Program } from '../gl'
import { NOISE_GLSL } from '../sim/noise'
import { EXPLODE_GLSL } from '../../layouts/anatomyFx'

const VS = /* glsl */ `#version 300 es
precision highp float;
layout(location = 0) in vec4 aPos;   // x y z, brightness
layout(location = 1) in vec2 aKind;  // x: 0 stream (swings with the cord), 1 firing; y: part
uniform mat4 uViewProj;
uniform float uTime, uSway, uSwaySpeed, uSize, uDpr, uExplode;
uniform vec4 uSection;
uniform vec2 uSectionOn;
out float vB;
out float vKind;
${NOISE_GLSL}
${EXPLODE_GLSL}
void main() {
  vec3 p = aPos.xyz;
  if (aKind.x < 0.5) {
    // the same pendulum as the cord's particles (Sim.ts, flag 64)
    const vec3 pivot = vec3(0.45, -1.05, 0.0);
    float k = clamp((pivot.y - p.y) / 0.6, 0.0, 7.0);
    float amp = radians(2.5 + k * 0.7) * uSway;
    float t = uTime * uSwaySpeed;
    float phi = amp * (sin(6.2831853 * t / 7.5 - 0.35 * k) + 0.3 * snoiseGrad(vec3(t * 0.1 + k, 1.7, 0.0)).w);
    vec2 d = p.xy - pivot.xy;
    float c = cos(phi), s = sin(phi);
    p.xy = pivot.xy + vec2(c * d.x - s * d.y, s * d.x + c * d.y);
  }
  float b = aPos.w;
  p += explodeOffset(int(aKind.y + 0.5), aPos.z, uExplode);
  gl_Position = uViewProj * vec4(p, 1.0);
  gl_PointSize = uSize * uDpr * (aKind.x < 0.5 ? 1.0 : 1.6);
  vB = b;
  vKind = aKind.x;
}`

const FS = /* glsl */ `#version 300 es
precision highp float;
in float vB;
in float vKind;
uniform vec3 uStream, uFire;
layout(location = 0) out vec4 oColor;
layout(location = 1) out vec4 oDepthW;
void main() {
  vec2 c = gl_PointCoord * 2.0 - 1.0;
  float d2 = dot(c, c);
  if (d2 > 1.0) discard;
  float a = (exp(-d2 * 7.0) + 0.25 * exp(-d2 * 2.0)) * vB;
  vec3 col = vKind < 0.5 ? uStream : uFire;
  oColor = vec4(col * a, 0.0);
  oDepthW = vec4(0.0);
}`

export interface StreamUniforms {
  viewProj: Float32Array
  time: number
  sway: number
  swaySpeed: number
  dpr: number
  explode: number
  section: [number, number, number, number]
  sectionOn: [number, number]
  stream: [number, number, number]
  fire: [number, number, number]
}

/** Floats per particle: x y z brightness · kind part. */
export const STREAM_STRIDE = 6

export class Streams {
  private prog: Program
  private vao: WebGLVertexArrayObject
  private buf: WebGLBuffer
  private cap = 0
  constructor(private gl: WebGL2RenderingContext) {
    this.prog = program(gl, VS, FS, 'streams')
    this.vao = gl.createVertexArray()
    this.buf = gl.createBuffer()
    gl.bindVertexArray(this.vao)
    gl.bindBuffer(gl.ARRAY_BUFFER, this.buf)
    gl.enableVertexAttribArray(0)
    gl.vertexAttribPointer(0, 4, gl.FLOAT, false, STREAM_STRIDE * 4, 0)
    gl.enableVertexAttribArray(1)
    gl.vertexAttribPointer(1, 2, gl.FLOAT, false, STREAM_STRIDE * 4, 16)
    gl.bindVertexArray(null)
  }

  /** Bytes held on the GPU (spec 20 §4). */
  bytes(): number {
    return this.cap * STREAM_STRIDE * 4
  }

  draw(data: Float32Array, n: number, u: StreamUniforms): void {
    if (n <= 0) return
    const gl = this.gl
    gl.bindBuffer(gl.ARRAY_BUFFER, this.buf)
    if (n > this.cap) {
      this.cap = Math.max(n, Math.ceil(this.cap * 1.5), 1024)
      gl.bufferData(gl.ARRAY_BUFFER, this.cap * STREAM_STRIDE * 4, gl.DYNAMIC_DRAW)
    }
    gl.bufferSubData(gl.ARRAY_BUFFER, 0, data, 0, n * STREAM_STRIDE)
    const p = this.prog
    gl.useProgram(p.prog)
    gl.uniformMatrix4fv(p.u['uViewProj'] ?? null, false, u.viewProj)
    gl.uniform1f(p.u['uTime'] ?? null, u.time)
    gl.uniform1f(p.u['uSway'] ?? null, u.sway)
    gl.uniform1f(p.u['uSwaySpeed'] ?? null, u.swaySpeed)
    gl.uniform1f(p.u['uSize'] ?? null, 3.2)
    gl.uniform1f(p.u['uDpr'] ?? null, u.dpr)
    gl.uniform1f(p.u['uExplode'] ?? null, u.explode)
    gl.uniform4fv(p.u['uSection'] ?? null, u.section)
    gl.uniform2fv(p.u['uSectionOn'] ?? null, u.sectionOn)
    gl.uniform3fv(p.u['uStream'] ?? null, u.stream)
    gl.uniform3fv(p.u['uFire'] ?? null, u.fire)
    gl.enable(gl.BLEND)
    gl.blendFunc(gl.ONE, gl.ONE)
    gl.bindVertexArray(this.vao)
    gl.drawArrays(gl.POINTS, 0, n)
    gl.bindVertexArray(null)
    gl.disable(gl.BLEND)
  }

  dispose(): void {
    this.gl.deleteProgram(this.prog.prog)
    this.gl.deleteVertexArray(this.vao)
    this.gl.deleteBuffer(this.buf)
  }
}
