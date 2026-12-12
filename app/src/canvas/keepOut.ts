// Places on the canvas no label may cover for a moment (09 §9.7, §9.10): the big quote and its
// counter, the node a new lesson ignites. Overlays register a provider; the labels ask every frame
// and step back (fade out) where they would cross one, and come back when it is gone.

/** A rectangle in CSS px of the canvas. */
export interface KeepRect {
  x: number
  y: number
  w: number
  h: number
}

const providers = new Set<() => readonly KeepRect[]>()

/** Register a provider; the returned function removes it. */
export function addKeepOut(f: () => readonly KeepRect[]): () => void {
  providers.add(f)
  return () => {
    providers.delete(f)
  }
}

/** Every rectangle the labels keep clear of now. */
export function keepOutRects(): KeepRect[] {
  const out: KeepRect[] = []
  for (const f of providers) out.push(...f())
  return out
}

/** Do two rectangles overlap? */
export function overlaps(a: KeepRect, b: KeepRect): boolean {
  return a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h
}
