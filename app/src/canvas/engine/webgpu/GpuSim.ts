// WebGPU path (09 §1.2, §1.8): detection, the compute simulation (storage buffers, ping-pong) and the
// point pass for the lab. Results match the WebGL2 path and the CPU reference within 1e-4 (§13.8).
import { noteDevice } from '../contexts'
import type { SimUniforms } from '../sim/Sim'
import { PATH_N } from '../sim/paths'
import { BLIT_WGSL, POINTS_WGSL, SIM_WGSL } from './wgsl'

export interface GpuInfo {
  ok: boolean
  reason?: string
  adapter?: string
}

/** Detection rule of 09 §1.2 (row 1). */
export async function detectWebGPU(): Promise<{ device: GPUDevice | null; info: GpuInfo }> {
  const gpu: GPU | undefined = 'gpu' in navigator ? navigator.gpu : undefined
  if (gpu === undefined) return { device: null, info: { ok: false, reason: 'no navigator.gpu' } }
  const adapter = await gpu.requestAdapter({ powerPreference: 'high-performance' })
  if (adapter === null) return { device: null, info: { ok: false, reason: 'no adapter' } }
  const lim = adapter.limits
  if (lim.maxStorageBufferBindingSize < 128 * 1024 * 1024 || lim.maxComputeWorkgroupSizeX < 256)
    return { device: null, info: { ok: false, reason: 'limits too small' } }
  const device = await adapter.requestDevice({
    requiredLimits: { maxStorageBufferBindingSize: 128 * 1024 * 1024 },
  })
  noteDevice(device) // one graphics context at any time (spec 20 test 5): counted from here on
  return { device, info: { ok: true, adapter: adapter.info.vendor + ' ' + adapter.info.architecture } }
}

export function packSimUniforms(h: number, u: SimUniforms, count: number): Float32Array {
  const f = new Float32Array(27 * 4)
  f.set([h, u.time, u.morphT0, u.k], 0)
  f.set([u.c, u.friction, u.restAmp, u.restFreq], 4)
  f.set([u.restTime, u.morphAmp, u.morphFreq, u.morphTime], 8)
  f.set([u.curlSign, u.mouseRadius, u.shockCount, u.springScale], 12)
  f.set(u.mouse, 16)
  f.set([...u.breathCenter, u.breath], 20)
  f.set([u.sway, u.swaySpeed, count, u.glow], 24)
  f.set([u.omega, u.bow, u.flowAmt ?? 0, u.flowMode ?? 0], 28)
  f.set([...u.mouseDir, u.flowSpeed ?? 0], 32)
  f.set([...(u.flowCenter ?? [0, 0, 0]), u.flowLen ?? 0], 36)
  f.set([u.flowShare ?? 0, u.pathsOn === true ? 1 : 0, 0, 0], 40)
  f.set(u.shocks.subarray(0, 32), 44)
  f.set(u.shockParams.subarray(0, 32), 76)
  return f
}

// usage flags as numbers (the DOM lib types the interfaces but not the constant objects)
const BUF = { MAP_READ: 1, COPY_SRC: 4, COPY_DST: 8, UNIFORM: 64, STORAGE: 128 } as const
const TEXU = { TEXTURE_BINDING: 4, RENDER_ATTACHMENT: 16 } as const
const MAP_READ = 1
/** rows of the path buffer (paths a form can have on the WebGPU path) */
export const MAX_PATHS = 1024
const STORAGE = BUF.STORAGE | BUF.COPY_DST | BUF.COPY_SRC

export class GpuSim {
  readonly pos: [GPUBuffer, GPUBuffer]
  readonly vel: [GPUBuffer, GPUBuffer]
  readonly tA: GPUBuffer
  readonly tB: GPUBuffer
  readonly meta: GPUBuffer
  /** per particle (path + 1, arc length); the flow paths (MAX_PATHS rows of PATH_N points) */
  readonly flowP: GPUBuffer
  readonly paths: GPUBuffer
  private uni: GPUBuffer
  private pipeline: GPUComputePipeline
  private groups: [GPUBindGroup, GPUBindGroup]
  cur = 0

  constructor(
    readonly device: GPUDevice,
    readonly count: number,
  ) {
    const bytes = count * 16
    const mk = (): GPUBuffer => device.createBuffer({ size: bytes, usage: STORAGE })
    this.pos = [mk(), mk()]
    this.vel = [mk(), mk()]
    this.tA = mk()
    this.tB = mk()
    this.meta = mk()
    this.flowP = device.createBuffer({ size: count * 8, usage: STORAGE })
    this.paths = device.createBuffer({ size: MAX_PATHS * PATH_N * 16, usage: STORAGE })
    this.uni = device.createBuffer({ size: 27 * 16, usage: BUF.UNIFORM | BUF.COPY_DST })
    const module = device.createShaderModule({ code: SIM_WGSL, label: 'sim' })
    this.pipeline = device.createComputePipeline({ layout: 'auto', compute: { module, entryPoint: 'main' } })
    const group = (from: number): GPUBindGroup =>
      device.createBindGroup({
        layout: this.pipeline.getBindGroupLayout(0),
        entries: [
          { binding: 0, resource: { buffer: this.pos[from] as GPUBuffer } },
          { binding: 1, resource: { buffer: this.vel[from] as GPUBuffer } },
          { binding: 2, resource: { buffer: this.pos[1 - from] as GPUBuffer } },
          { binding: 3, resource: { buffer: this.vel[1 - from] as GPUBuffer } },
          { binding: 4, resource: { buffer: this.tA } },
          { binding: 5, resource: { buffer: this.tB } },
          { binding: 6, resource: { buffer: this.meta } },
          { binding: 7, resource: { buffer: this.uni } },
          { binding: 8, resource: { buffer: this.flowP } },
          { binding: 9, resource: { buffer: this.paths } },
        ],
      })
    this.groups = [group(0), group(1)]
  }

  get posBuf(): GPUBuffer {
    return this.pos[this.cur] as GPUBuffer
  }
  get velBuf(): GPUBuffer {
    return this.vel[this.cur] as GPUBuffer
  }

  write(buf: GPUBuffer, data: Float32Array | Uint32Array): void {
    this.device.queue.writeBuffer(buf, 0, data.buffer, data.byteOffset, data.byteLength)
  }

  writeState(pos: Float32Array, vel: Float32Array): void {
    for (const i of [0, 1]) {
      this.write(this.pos[i] as GPUBuffer, pos)
      this.write(this.vel[i] as GPUBuffer, vel)
    }
  }

  /** The form's flow paths (sim/paths.ts); set `pathsOn` in the uniforms while they apply. */
  writePaths(flowP: Float32Array, paths: Float32Array): void {
    this.write(this.flowP, flowP.subarray(0, Math.min(flowP.length, this.count * 2)))
    this.write(this.paths, paths.subarray(0, Math.min(paths.length, MAX_PATHS * PATH_N * 4)))
  }

  /** Encode one step. Uniforms are written on the queue, so submit before the next step. */
  step(enc: GPUCommandEncoder, h: number, u: SimUniforms): void {
    this.device.queue.writeBuffer(this.uni, 0, packSimUniforms(h, u, this.count))
    const pass = enc.beginComputePass()
    pass.setPipeline(this.pipeline)
    pass.setBindGroup(0, this.groups[this.cur] as GPUBindGroup)
    pass.dispatchWorkgroups(Math.ceil(this.count / 256))
    pass.end()
    this.cur = 1 - this.cur
  }

  /** Run one step and submit it at once (uniform writes are ordered with submits). */
  stepNow(h: number, u: SimUniforms): void {
    const enc = this.device.createCommandEncoder()
    this.step(enc, h, u)
    this.device.queue.submit([enc.finish()])
  }

  async read(which: 'pos' | 'vel'): Promise<Float32Array> {
    const src = which === 'pos' ? this.posBuf : this.velBuf
    const dst = this.device.createBuffer({
      size: this.count * 16,
      usage: BUF.COPY_DST | BUF.MAP_READ,
    })
    const enc = this.device.createCommandEncoder()
    enc.copyBufferToBuffer(src, 0, dst, 0, this.count * 16)
    this.device.queue.submit([enc.finish()])
    await dst.mapAsync(MAP_READ)
    const out = new Float32Array(dst.getMappedRange().slice(0))
    dst.unmap()
    dst.destroy()
    return out
  }
}

/** Point sprites + soft-clip blit onto a WebGPU canvas (lab path for the 200k run). */
export class GpuPoints {
  private hdr: GPUTexture | null = null
  private pipe: GPURenderPipeline
  private blit: GPURenderPipeline
  private uni: GPUBuffer
  private palette: GPUBuffer
  private groups: [GPUBindGroup, GPUBindGroup]
  private blitGroup: GPUBindGroup | null = null

  constructor(
    private device: GPUDevice,
    private ctx: GPUCanvasContext,
    format: GPUTextureFormat,
    sim: GpuSim,
    paletteRgb: Float32Array,
  ) {
    this.uni = device.createBuffer({ size: 112, usage: BUF.UNIFORM | BUF.COPY_DST })
    this.palette = device.createBuffer({ size: 256 * 16, usage: STORAGE })
    device.queue.writeBuffer(this.palette, 0, paletteRgb.buffer, paletteRgb.byteOffset, paletteRgb.byteLength)
    const module = device.createShaderModule({ code: POINTS_WGSL, label: 'points' })
    const add: GPUBlendComponent = { srcFactor: 'one', dstFactor: 'one', operation: 'add' }
    this.pipe = device.createRenderPipeline({
      layout: 'auto',
      vertex: { module, entryPoint: 'vs' },
      fragment: {
        module,
        entryPoint: 'fs',
        targets: [{ format: 'rgba16float', blend: { color: add, alpha: add } }],
      },
      primitive: { topology: 'triangle-list' },
    })
    const bm = device.createShaderModule({ code: BLIT_WGSL, label: 'blit' })
    this.blit = device.createRenderPipeline({
      layout: 'auto',
      vertex: { module: bm, entryPoint: 'vs' },
      fragment: { module: bm, entryPoint: 'fs', targets: [{ format }] },
    })
    const group = (i: number): GPUBindGroup =>
      device.createBindGroup({
        layout: this.pipe.getBindGroupLayout(0),
        entries: [
          { binding: 0, resource: { buffer: sim.pos[i] as GPUBuffer } },
          { binding: 1, resource: { buffer: sim.vel[i] as GPUBuffer } },
          { binding: 2, resource: { buffer: sim.meta } },
          { binding: 3, resource: { buffer: this.palette } },
          { binding: 4, resource: { buffer: this.uni } },
        ],
      })
    this.groups = [group(0), group(1)]
  }

  private ensure(w: number, h: number): GPUTexture {
    if (this.hdr === null || this.hdr.width !== w || this.hdr.height !== h) {
      this.hdr?.destroy()
      this.hdr = this.device.createTexture({
        size: [w, h],
        format: 'rgba16float',
        usage: TEXU.RENDER_ATTACHMENT | TEXU.TEXTURE_BINDING,
      })
      this.blitGroup = this.device.createBindGroup({
        layout: this.blit.getBindGroupLayout(0),
        entries: [{ binding: 0, resource: this.hdr.createView() }],
      })
    }
    return this.hdr
  }

  draw(
    enc: GPUCommandEncoder,
    cur: number,
    count: number,
    u: {
      viewProj: Float32Array
      viewport: [number, number]
      dpr: number
      baseSize: number
      stretch: number
      time: number
      alpha0: number
      focal: number
      twinkle: number
      flash: number
      sizeScale: number
    },
  ): void {
    const [w, h] = u.viewport
    const hdr = this.ensure(w, h)
    const f = new Float32Array(28)
    f.set(u.viewProj, 0)
    f.set(
      [w, h, u.dpr, u.baseSize, u.stretch, u.time, u.alpha0, u.focal, u.twinkle, u.flash, u.sizeScale, 0],
      16,
    )
    this.device.queue.writeBuffer(this.uni, 0, f)
    const pass = enc.beginRenderPass({
      colorAttachments: [
        { view: hdr.createView(), loadOp: 'clear', storeOp: 'store', clearValue: { r: 0, g: 0, b: 0, a: 0 } },
      ],
    })
    pass.setPipeline(this.pipe)
    pass.setBindGroup(0, this.groups[cur] as GPUBindGroup)
    pass.draw(6, count)
    pass.end()
    const out = enc.beginRenderPass({
      colorAttachments: [
        {
          view: this.ctx.getCurrentTexture().createView(),
          loadOp: 'clear',
          storeOp: 'store',
          clearValue: { r: 0, g: 0, b: 0, a: 1 },
        },
      ],
    })
    out.setPipeline(this.blit)
    if (this.blitGroup !== null) out.setBindGroup(0, this.blitGroup)
    out.draw(3)
    out.end()
  }
}
