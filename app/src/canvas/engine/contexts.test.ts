// One graphics context at any time (spec 20 §3.3, test 5): the counter behind
// `window.__cortexContexts()`, and the rule that only the files that note their context ask for one.
import { describe, expect, it } from 'vitest'
import { liveContexts, noteContext, noteDevice, releaseContext, releaseDevice } from './contexts'

/** A stand-in for a WebGL2 context: lost or not, and losable through the extension. */
function fakeGl(): WebGL2RenderingContext {
  let lost = false
  const gl = {
    isContextLost: () => lost,
    getExtension: (name: string) =>
      name === 'WEBGL_lose_context'
        ? {
            loseContext: () => {
              lost = true
            },
          }
        : null,
  }
  return gl as unknown as WebGL2RenderingContext
}

describe('context counter', () => {
  it('counts a context once and stops counting it when it is released', () => {
    const base = liveContexts()
    const gl = fakeGl()
    noteContext(gl)
    noteContext(gl) // a remount on the same canvas gets the same context back
    expect(liveContexts()).toBe(base + 1)
    releaseContext(gl)
    expect(liveContexts()).toBe(base)
  })

  it('counts a WebGPU device until it is destroyed', () => {
    const base = liveContexts()
    let destroyed = 0
    const device = {
      destroy: () => {
        destroyed++
      },
      lost: new Promise<unknown>(() => undefined),
    }
    noteDevice(device)
    expect(liveContexts()).toBe(base + 1)
    releaseDevice(device)
    expect(destroyed).toBe(1)
    expect(liveContexts()).toBe(base)
  })

  it('one backend after the other never shows two contexts (the #simtest order)', () => {
    const base = liveContexts()
    const gl = fakeGl()
    noteContext(gl)
    releaseContext(gl)
    const device = { destroy: () => undefined, lost: new Promise<unknown>(() => undefined) }
    noteDevice(device)
    expect(liveContexts()).toBe(base + 1)
    releaseDevice(device)
  })
})

describe('who may ask for a graphics context', () => {
  const sources = import.meta.glob('../../**/*.{ts,tsx}', { query: '?raw', import: 'default', eager: true })
  const asking = /getContext\(\s*['"](webgl2?|experimental-webgl|webgpu)['"]|requestDevice\(/
  const files = Object.entries(sources)
    .filter(([path, text]) => !path.endsWith('.test.ts') && asking.test(text))
    .map(([path]) => path)
    .sort()

  it('only the engine, the WebGPU detection and the lab do', () => {
    // paths as seen from this file; the glob covers all of src
    expect(Object.keys(sources).some((p) => p.startsWith('../../lib/'))).toBe(true)
    expect(files).toEqual(['../GpuLab.tsx', './Engine.ts', './webgpu/GpuSim.ts'])
  })

  it('each of them notes what it made', () => {
    for (const [path, text] of Object.entries(sources)) {
      if (path.endsWith('.test.ts') || !asking.test(text)) continue
      expect(text, path).toMatch(/note(Context|Device)\(/)
    }
  })
})
