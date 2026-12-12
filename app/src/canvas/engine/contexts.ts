// One graphics context at any time (spec 20 §3.3, test 5). Every WebGL2 context and every WebGPU
// device the page makes is noted here by the code that makes it (`contexts.test.ts` checks that no
// other file asks for one), and `window.__cortexContexts()` counts the ones still alive: not lost, not
// destroyed, not collected. A context is let go with `releaseContext` / `releaseDevice`, never left to
// the collector, so the count falls at once.

declare global {
  interface Window {
    /** live WebGL2 contexts + WebGPU devices of this page (test hook, spec 20 test 5) */
    __cortexContexts?: () => number
  }
}

interface Device {
  destroy(): void
  lost: Promise<unknown>
}

const gls: WeakRef<WebGL2RenderingContext>[] = []
const known = new WeakSet<object>()
const devices = new Set<Device>()

/** Note a WebGL2 context the page now holds (again: the same canvas hands the same context back). */
export function noteContext(gl: WebGL2RenderingContext): void {
  if (known.has(gl)) return
  known.add(gl)
  gls.push(new WeakRef(gl))
}

/** Give a WebGL2 context back at once: its textures and buffers are freed with it. */
export function releaseContext(gl: WebGL2RenderingContext): void {
  gl.getExtension('WEBGL_lose_context')?.loseContext()
}

/** Note a WebGPU device the page now holds. */
export function noteDevice(device: Device): void {
  devices.add(device)
  void device.lost.then(() => devices.delete(device)).catch(() => devices.delete(device))
}

/** Destroy a WebGPU device and stop counting it. */
export function releaseDevice(device: Device): void {
  devices.delete(device)
  device.destroy()
}

/** Live graphics contexts of this page. */
export function liveContexts(): number {
  let n = devices.size
  for (let i = gls.length - 1; i >= 0; i--) {
    const gl = gls[i]?.deref()
    if (gl === undefined) gls.splice(i, 1)
    else if (!gl.isContextLost()) n++
  }
  return n
}

if (typeof window !== 'undefined') window.__cortexContexts = liveContexts
