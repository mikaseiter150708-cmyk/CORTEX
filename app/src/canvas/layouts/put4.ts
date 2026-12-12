// Writes four values at once without an array literal: the layouts set one per particle, and an
// array per particle was 100 k+ short-lived arrays per layout in the worker's heap (spec 20 §3.3).

/** `a[o..o+3] = [x, y, z, w]`, the same as `a.set([x, y, z, w], o)` without the array. */
export function put4(a: Float32Array, o: number, x: number, y: number, z: number, w: number): void {
  a[o] = x
  a[o + 1] = y
  a[o + 2] = z
  a[o + 3] = w
}
