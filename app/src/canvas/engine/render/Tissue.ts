// "Tissue" layer of the real anatomy (spec 16 §2.3–2.4, WebGL2 path): the atlas LOD1 mesh with a
// physically motivated but cheap material — wrap lighting with a red-shifted wrap as the subsurface
// stand-in, baked cavity as ambient occlusion in the sulci, a wet clear-coat highlight and a cool rim,
// lit like a museum exhibit (key from upper front left, rim from behind, little fill). Writes depth, so
// the "Mind" particles behind the tissue can fade with its opacity.
import { program, type Program } from '../gl'
import type { Mat4 } from '../math'

const VS = /* glsl */ `#version 300 es
precision highp float;
in vec3 aPos;
in vec3 aNrm;
in float aCav;
in float aGroup;
uniform mat4 uViewProj;
uniform mat4 uView;
uniform vec3 uBreathCenter;
uniform float uBreath;
out vec3 vN;      // view space
out vec3 vV;      // view space, towards the eye
out float vCav;
flat out int vGroup;
out float vDepth;
void main() {
  vec3 p = aPos;
  int g = int(aGroup + 0.5);
  // the brain breathes with its crown (09 §5.1.9); cord and nerves stay still
  if (g <= 2) p = uBreathCenter + (p - uBreathCenter) * uBreath;
  vec4 vp = uView * vec4(p, 1.0);
  vN = mat3(uView) * aNrm;
  vV = -vp.xyz;
  vCav = aCav;
  vGroup = g;
  vec4 clip = uViewProj * vec4(p, 1.0);
  vDepth = clip.w;
  gl_Position = clip;
}`

const FS = /* glsl */ `#version 300 es
precision highp float;
in vec3 vN;
in vec3 vV;
in float vCav;
flat in int vGroup;
in float vDepth;
uniform float uAlpha;
uniform float uExposure;
layout(location = 0) out vec4 o;
layout(location = 1) out vec4 oDepthW;

vec3 albedo(int g) {
  if (g == 0) return vec3(0.56, 0.47, 0.46);   // grey matter: rose grey
  if (g == 1) return vec3(0.52, 0.43, 0.44);   // cerebellum
  if (g == 2) return vec3(0.70, 0.64, 0.56);   // brainstem: creamy white matter
  if (g == 3) return vec3(0.72, 0.66, 0.56);   // spinal cord
  return vec3(0.74, 0.68, 0.52);               // nerves: yellowish white
}

vec3 wrapDiffuse(float ndl) {
  // light travels further under the surface for red than for blue (subsurface scattering stand-in)
  vec3 w = vec3(0.55, 0.30, 0.22);
  return clamp((vec3(ndl) + w) / (1.0 + w), 0.0, 1.0);
}

void main() {
  vec3 n = normalize(vN);
  vec3 v = normalize(vV);
  if (dot(n, v) < 0.0) n = -n;               // thin nerves: light both sides
  vec3 key = normalize(vec3(-0.45, 0.55, 0.70));
  vec3 rimL = normalize(vec3(0.35, 0.25, -0.90));
  float ndl = dot(n, key);
  float ao = pow(mix(0.18, 1.0, vCav), 1.6);
  vec3 a = albedo(vGroup);
  // museum light: strong key, almost no fill, deep sulci
  vec3 col = a * (1.25 * wrapDiffuse(ndl) + 0.035) * ao;
  // wet clear coat: small, sharp highlight
  vec3 h = normalize(key + v);
  float spec = pow(max(dot(n, h), 0.0), 64.0) * 0.45 * ao;
  // rim from behind plus Fresnel edge, cool and faint
  float fres = pow(1.0 - max(dot(n, v), 0.0), 3.0);
  float rim = max(dot(n, rimL), 0.0) * 0.45 + fres * 0.22;
  col += vec3(spec) + vec3(0.78, 0.84, 1.0) * rim;
  col *= uExposure;
  float alpha = uAlpha;
  o = vec4(col * alpha, alpha);
  oDepthW = vec4(vDepth * alpha, alpha, 0.0, 0.0);
}`

export interface TissueData {
  positions: Float32Array
  normalCavity: Int8Array
  group: Uint8Array
  indices: Uint32Array
}

export class Tissue {
  private prog: Program
  private vao: WebGLVertexArrayObject
  private count: number

  constructor(
    private gl: WebGL2RenderingContext,
    d: TissueData,
  ) {
    this.prog = program(gl, VS, FS, 'tissue')
    this.vao = gl.createVertexArray()
    gl.bindVertexArray(this.vao)
    const p = this.prog.prog
    const bind = (
      name: string,
      size: number,
      type: number,
      norm: boolean,
      stride: number,
      off: number,
    ): void => {
      const loc = gl.getAttribLocation(p, name)
      if (loc < 0) return
      gl.enableVertexAttribArray(loc)
      gl.vertexAttribPointer(loc, size, type, norm, stride, off)
    }
    const pb = gl.createBuffer()
    gl.bindBuffer(gl.ARRAY_BUFFER, pb)
    gl.bufferData(gl.ARRAY_BUFFER, d.positions, gl.STATIC_DRAW)
    bind('aPos', 3, gl.FLOAT, false, 0, 0)
    const nb = gl.createBuffer()
    gl.bindBuffer(gl.ARRAY_BUFFER, nb)
    gl.bufferData(gl.ARRAY_BUFFER, d.normalCavity, gl.STATIC_DRAW)
    bind('aNrm', 3, gl.BYTE, true, 4, 0)
    bind('aCav', 1, gl.UNSIGNED_BYTE, true, 4, 3)
    const gb = gl.createBuffer()
    gl.bindBuffer(gl.ARRAY_BUFFER, gb)
    gl.bufferData(gl.ARRAY_BUFFER, d.group, gl.STATIC_DRAW)
    bind('aGroup', 1, gl.UNSIGNED_BYTE, false, 1, 0)
    const ib = gl.createBuffer()
    gl.bindBuffer(gl.ELEMENT_ARRAY_BUFFER, ib)
    gl.bufferData(gl.ELEMENT_ARRAY_BUFFER, d.indices, gl.STATIC_DRAW)
    gl.bindVertexArray(null)
    this.count = d.indices.length
  }

  draw(u: {
    viewProj: Mat4
    view: Mat4
    alpha: number
    exposure: number
    breath: number
    breathCenter: [number, number, number]
  }): void {
    if (u.alpha <= 0.002) return
    const gl = this.gl
    const p = this.prog
    gl.useProgram(p.prog)
    gl.uniformMatrix4fv(p.u['uViewProj'] ?? null, false, u.viewProj)
    gl.uniformMatrix4fv(p.u['uView'] ?? null, false, u.view)
    gl.uniform1f(p.u['uAlpha'] ?? null, u.alpha)
    gl.uniform1f(p.u['uExposure'] ?? null, u.exposure)
    gl.uniform1f(p.u['uBreath'] ?? null, u.breath)
    gl.uniform3fv(p.u['uBreathCenter'] ?? null, u.breathCenter)
    gl.enable(gl.DEPTH_TEST)
    gl.depthFunc(gl.LEQUAL)
    gl.depthMask(true)
    gl.enable(gl.BLEND)
    gl.blendFunc(gl.ONE, gl.ONE_MINUS_SRC_ALPHA) // premultiplied "over"
    gl.bindVertexArray(this.vao)
    gl.drawElements(gl.TRIANGLES, this.count, gl.UNSIGNED_INT, 0)
    gl.bindVertexArray(null)
    gl.disable(gl.BLEND)
    gl.disable(gl.DEPTH_TEST)
  }
}
