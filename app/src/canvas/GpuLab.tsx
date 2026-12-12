// WebGPU lab (development and acceptance runs only, 09 §1.2, §13.8):
// `#gpulab&n=200000&auto=1` runs the WebGPU compute simulation and point pass with N particles (frame
// stats on `window.__cortexStats()`); `#simtest` compares one step function on three backends — CPU
// reference, WebGL2 ping-pong and WebGPU compute — for 1,000 particles over 240 steps.
import { useEffect, useRef, useState, type ReactElement } from 'react'
import { Camera } from './engine/camera/Camera'
import { noteContext, releaseContext, releaseDevice } from './engine/contexts'
import { toHalf, type Layout } from './engine/Engine'
import { COLOR, paletteRow } from './engine/palette'
import { cpuStep, type SimState } from './engine/sim/cpuRef'
import { snoiseGrad } from './engine/sim/noise'
import { Sim, SPRINGS, damping, type SimUniforms } from './engine/sim/Sim'
import { detectWebGPU, GpuPoints, GpuSim } from './engine/webgpu/GpuSim'
import { NOISE_WGSL } from './engine/webgpu/wgsl'
import { cloud, grid } from './labForms'
import s from './lab.module.css'

declare global {
  interface Window {
    __cortexSimTest?: unknown
    __cortexBench?: (frames: number, inMorph: boolean) => Promise<number>
  }
}

const H = 1 / 120

function uniforms(time: number, over: Partial<SimUniforms> = {}): SimUniforms {
  const shocks = new Float32Array(32)
  const shockParams = new Float32Array(32)
  return {
    time,
    morphT0: 0,
    k: SPRINGS.morph.k,
    c: damping(SPRINGS.morph),
    friction: 0.6,
    restAmp: 0.65 * 0.004 * SPRINGS.hold.k,
    restFreq: 1.8,
    restTime: 0.05,
    morphAmp: 0.42,
    morphFreq: 0.9,
    morphTime: 0.25,
    curlSign: 1,
    mouse: [0, 0, 0, 0],
    mouseRadius: 0.3,
    shocks,
    shockParams,
    shockCount: 0,
    breath: 1,
    breathCenter: [0, 0, 0],
    sway: 1,
    swaySpeed: 1,
    springScale: 1,
    omega: 9,
    bow: 0.06,
    glow: 0,
    mouseDir: [0.267261, 0.534522, 0.801784], // unit: the magnet cylinder is exercised too
    ...over,
  }
}

/** Deterministic test state: a morph from a shell to a grid with stagger, some procedural particles. */
function testState(n: number): SimState {
  const rnd = (i: number, k: number): number => (((i * 2654435761 + k * 40503) >>> 0) % 100_000) / 100_000
  const pos = new Float32Array(n * 4)
  const vel = new Float32Array(n * 4)
  const tA = new Float32Array(n * 4)
  const tB = new Float32Array(n * 4)
  const meta = new Uint32Array(n * 4)
  for (let i = 0; i < n; i++) {
    const o = i * 4
    const th = rnd(i, 1) * Math.PI * 2
    const y = rnd(i, 2) * 2 - 1
    const r = Math.sqrt(1 - y * y)
    tA.set([Math.cos(th) * r, y, Math.sin(th) * r, 1], o)
    tB.set([((i % 40) - 20) * 0.05, (Math.floor(i / 40) - 12) * 0.05 - (i % 7 === 0 ? 1.4 : 0), 0, 0.8], o)
    pos.set([(tA[o] ?? 0) + 0.02 * rnd(i, 3), (tA[o + 1] ?? 0) - 0.02 * rnd(i, 4), tA[o + 2] ?? 0, 1], o)
    vel.set([0, 0, 0, i % 11 === 0 ? 1 : 0], o)
    const flags = i % 7 === 0 ? 64 : 0
    meta.set([i, (flags << 16) | COLOR.data(i % 12), toHalf(1) | (toHalf(0.4 * rnd(i, 5)) << 16), 0], o)
  }
  return { pos, vel, tA, tB, meta }
}

/** Uniforms for step k: a mouse and a shock in the middle of the run, so every force is exercised. */
function uniformsAt(k: number): SimUniforms {
  const t = k * H
  const shocks = new Float32Array(32)
  const shockParams = new Float32Array(32)
  shocks.set([0.2, 0.1, 0, 0.6])
  shockParams.set([1.2, 6, 0.15, 0.6])
  return uniforms(t, {
    mouse: t > 1 && t < 1.6 ? [0.3, 0.2, 0.1, -0.6] : [0, 0, 0, 0],
    shocks,
    shockParams,
    shockCount: 1,
    breath: 1 + 0.02 * Math.sin(t),
  })
}

async function simTest(): Promise<unknown> {
  const n = 1000
  const steps = Number(new URLSearchParams(window.location.hash.slice(1)).get('steps') ?? '240')
  const st = testState(n)
  // CPU reference
  let cpu = { pos: st.pos.slice(), vel: st.vel.slice() }
  for (let k = 0; k < steps; k++) {
    const out = { pos: new Float32Array(n * 4), vel: new Float32Array(n * 4) }
    cpuStep({ ...st, pos: cpu.pos, vel: cpu.vel }, H, uniformsAt(k), out)
    cpu = out
  }
  const worst = { i: -1, d: 0 }
  const diff = (a: Float32Array, b: Float32Array): number => {
    let m = 0
    for (let i = 0; i < n * 4; i++) {
      const d = Math.abs((a[i] ?? 0) - (b[i] ?? 0))
      if (d > m) m = d
      if (d > worst.d) {
        worst.d = d
        worst.i = i
      }
    }
    return m
  }
  const result: {
    n: number
    steps: number
    webgl2?: unknown
    webgpu?: unknown
    moved?: number
    noise?: number
  } = {
    n,
    steps,
  }
  // WebGL2
  const canvas = document.createElement('canvas')
  const gl = canvas.getContext('webgl2')
  if (gl === null || gl.getExtension('EXT_color_buffer_float') === null) result.webgl2 = 'unavailable'
  else {
    noteContext(gl)
    const sim = new Sim(gl, n)
    sim.writeState(st.pos, st.vel)
    sim.writeTargets('A', st.tA)
    sim.writeTargets('B', st.tB)
    sim.writeMeta(st.meta)
    for (let k = 0; k < steps; k++) sim.step(H, uniformsAt(k), sim.rows)
    const r = sim.readState()
    result.webgl2 = {
      pos: diff(cpu.pos, r.pos.subarray(0, n * 4)),
      vel: diff(cpu.vel, r.vel.subarray(0, n * 4)),
    }
    // the backends run one after the other: this context goes before the WebGPU device is made, so
    // the particle state never sits on two graphics contexts (spec 20 §3.3)
    sim.dispose()
    releaseContext(gl)
  }
  // WebGPU
  const { device, info } = await detectWebGPU()
  if (device === null) result.webgpu = info.reason ?? 'unavailable'
  else {
    const g = new GpuSim(device, n)
    g.writeState(st.pos, st.vel)
    g.write(g.tA, st.tA)
    g.write(g.tB, st.tB)
    g.write(g.meta, st.meta)
    for (let k = 0; k < steps; k++) g.stepNow(H, uniformsAt(k))
    const pos = await g.read('pos')
    const vel = await g.read('vel')
    result.webgpu = { pos: diff(cpu.pos, pos), vel: diff(cpu.vel, vel), adapter: info.adapter }
    // noise probe: snoiseGrad on the GPU vs the CPU port at 64 points
    const pts = new Float32Array(64 * 4)
    for (let i = 0; i < 64; i++) pts.set([i * 0.173 - 3, 1.7, i * 0.05, 0], i * 4)
    const mod = device.createShaderModule({
      code:
        NOISE_WGSL +
        '@group(0) @binding(0) var<storage, read_write> b: array<vec4f>;\n@compute @workgroup_size(64) fn main(@builtin(global_invocation_id) g: vec3u) { b[g.x] = snoiseGrad(b[g.x].xyz); }',
    })
    const pipe = device.createComputePipeline({
      layout: 'auto',
      compute: { module: mod, entryPoint: 'main' },
    })
    const buf = device.createBuffer({ size: 64 * 16, usage: 128 | 4 | 8 })
    device.queue.writeBuffer(buf, 0, pts)
    const rb = device.createBuffer({ size: 64 * 16, usage: 1 | 8 })
    const enc = device.createCommandEncoder()
    const pass = enc.beginComputePass()
    pass.setPipeline(pipe)
    pass.setBindGroup(
      0,
      device.createBindGroup({
        layout: pipe.getBindGroupLayout(0),
        entries: [{ binding: 0, resource: { buffer: buf } }],
      }),
    )
    pass.dispatchWorkgroups(1)
    pass.end()
    enc.copyBufferToBuffer(buf, 0, rb, 0, 64 * 16)
    device.queue.submit([enc.finish()])
    await rb.mapAsync(1)
    const got = new Float32Array(rb.getMappedRange().slice(0))
    let nd = 0
    for (let i = 0; i < 64; i++) {
      const c = snoiseGrad(pts[i * 4] ?? 0, pts[i * 4 + 1] ?? 0, pts[i * 4 + 2] ?? 0)
      for (let k = 0; k < 4; k++) nd = Math.max(nd, Math.abs((c[k] ?? 0) - (got[i * 4 + k] ?? 0)))
    }
    result.noise = nd
    releaseDevice(device)
  }
  // how far the particles moved, so the deviations have a scale
  const w = { ...worst }
  result.moved = diff(st.pos, cpu.pos)
  return { ...result, worst: w }
  return result
}

function layoutToBuffers(l: Layout): { tA: Float32Array; meta: Uint32Array } {
  const n = l.count
  const meta = new Uint32Array(n * 4)
  for (let i = 0; i < n; i++) {
    const c = l.color[i] ?? 0
    meta.set([i, c, toHalf(l.size[i] ?? 1), 0], i * 4)
  }
  return { tA: l.target, meta }
}

export function GpuLab(): ReactElement {
  const ref = useRef<HTMLCanvasElement>(null)
  const [text, setText] = useState('starting…')
  useEffect(() => {
    const params = new URLSearchParams(window.location.hash.slice(1))
    const life = { stop: false }
    if (params.has('simtest')) {
      void simTest().then((r) => {
        window.__cortexSimTest = r
        window.__cortexReady = true
        setText(JSON.stringify(r, null, 1))
      })
      return () => {
        life.stop = true
      }
    }
    const canvas = ref.current
    if (canvas === null) return undefined
    const n = Number(params.get('n') ?? '200000')
    const auto = params.get('auto') === '1'
    let held: GPUDevice | null = null
    void (async () => {
      const { device, info } = await detectWebGPU()
      if (device === null || life.stop) {
        if (device !== null) releaseDevice(device)
        setText(`WebGPU not available: ${info.reason ?? ''}`)
        return
      }
      held = device
      const dpr = window.devicePixelRatio || 1
      canvas.width = Math.round(canvas.clientWidth * dpr)
      canvas.height = Math.round(canvas.clientHeight * dpr)
      const ctx = canvas.getContext('webgpu') as GPUCanvasContext | null
      if (ctx === null) return
      const format = navigator.gpu.getPreferredCanvasFormat()
      ctx.configure({ device, format, alphaMode: 'opaque' })
      const sim = new GpuSim(device, n)
      const aspect = canvas.width / canvas.height
      const forms = [cloud(n), grid(n, aspect)]
      const a = layoutToBuffers(forms[0] as Layout)
      sim.writeState(a.tA, new Float32Array(n * 4))
      sim.write(sim.tA, a.tA)
      sim.write(sim.tB, a.tA)
      sim.write(sim.meta, a.meta)
      const row = paletteRow(document.documentElement)
      const pal = new Float32Array(256 * 4)
      for (let i = 0; i < 256 * 4; i++) pal[i] = (row[i] ?? 0) / 255
      const points = new GpuPoints(device, ctx, format, sim, pal)
      const home = (forms[0] as Layout).home
      const cam = new Camera(home)
      let which = 0
      let morphT0 = 0
      let t = 0
      let last = performance.now()
      let acc = 0
      const frames: number[] = []
      let missed = 0
      window.__cortexStats = () => {
        const srt = [...frames].sort((x, y) => x - y)
        const q = (p: number): number => srt[Math.min(srt.length - 1, Math.floor(p * srt.length))] ?? 0
        return {
          backend: 'webgpu',
          n,
          frames: srt.length,
          p50: q(0.5),
          p95: q(0.95),
          max: srt.at(-1) ?? 0,
          missed,
        }
      }
      window.__cortexReady = true
      const alpha0 = Math.min(0.85, Math.max(0.18, 0.85 * Math.sqrt(20_000 / n)))
      const morph = (): void => {
        // the current targets become A, the other form B
        which = 1 - which
        const b = layoutToBuffers(forms[which] as Layout)
        const enc = device.createCommandEncoder()
        enc.copyBufferToBuffer(sim.tB, 0, sim.tA, 0, n * 16)
        device.queue.submit([enc.finish()])
        sim.write(sim.tB, b.tA)
        morphT0 = t
        cam.goTo((forms[which] as Layout).home)
      }
      const advance = (dt: number): void => {
        acc += dt
        while (acc >= H) {
          sim.stepNow(H, uniforms(t, { morphT0 }))
          t += H
          acc -= H
        }
        cam.update(dt, t, canvas.width, canvas.height)
        const enc = device.createCommandEncoder()
        points.draw(enc, sim.cur, n, {
          viewProj: cam.viewProj,
          viewport: [canvas.width, canvas.height],
          dpr,
          baseSize: (forms[which] as Layout).baseSize,
          stretch: 1,
          time: t,
          alpha0,
          focal: cam.state.distance,
          twinkle: 0.12,
          flash: 1 / 4000,
          sizeScale: 1,
        })
        device.queue.submit([enc.finish()])
      }
      // GPU-synced cost per frame: k frames back to back, then wait for the queue (in a morph if asked)
      window.__cortexBench = async (k: number, inMorph: boolean): Promise<number> => {
        if (inMorph) morph()
        await device.queue.onSubmittedWorkDone()
        const t0 = performance.now()
        for (let i = 0; i < k; i++) advance(1 / 60)
        await device.queue.onSubmittedWorkDone()
        return (performance.now() - t0) / k
      }
      const frame = (now: number): void => {
        if (life.stop) return
        const dt = Math.min(0.1, (now - last) / 1000)
        if (dt > 0) {
          frames.push(dt * 1000)
          if (dt * 1000 > 16.7 * 1.5) missed++
          if (frames.length > 2000) frames.shift()
        }
        last = now
        if (auto && t - morphT0 > 3) morph()
        advance(dt)
        window.requestAnimationFrame(frame)
      }
      window.requestAnimationFrame(frame)
      const tick = window.setInterval(() => {
        const st = window.__cortexStats?.() as { p50: number; p95: number; max: number }
        setText(
          `${String(n)} pts · WebGPU · p50 ${st.p50.toFixed(1)} ms · p95 ${st.p95.toFixed(1)} ms · max ${st.max.toFixed(1)} ms`,
        )
      }, 500)
      device.lost
        .then(() => {
          window.clearInterval(tick)
        })
        .catch(() => undefined)
    })()
    return () => {
      life.stop = true
      if (held !== null) releaseDevice(held)
    }
  }, [])
  return (
    <div className={s.lab}>
      <canvas ref={ref} className={s.canvas} />
      <pre className={s.stats}>{text}</pre>
    </div>
  )
}
