// The picture the window closed with (spec 20 §3.1, `viz_snapshot.bin`): one form's finished layout —
// where every particle stands, its size, colour index and flags, the camera's start view and the
// labels on screen. A window opened again hands it straight to the engine, so the brain stands in its
// last form at once; the record is read and laid out again behind it and only replaces the picture if
// it came out different.
//
// File: "CXL1", u32 LE length of the JSON header, the header (padded with spaces so the arrays start
// on an 8-byte boundary), then the arrays in the order target (4 × f32 per particle), positions (the
// same, only when the header says `pos`: where the particles really were, a little off their targets
// by the idle motion), size (f32), group (u32), times (f32, data nodes only), flags (u16), colour (u8).
// Little-endian like the CPU.
import type { Layout } from './engine/Engine'
import type { CameraState } from './engine/camera/Camera'
import type { Anchor, ViewSettings, ViewSpec } from './vizStore'
import type { FormName } from './workers/viz.worker'

const MAGIC = 0x314c5843 // "CXL1" read as u32 LE
const VERSION = 1

/** What decides how a form is laid out, as one string: a saved picture is only used for the same. */
export function layoutKey(
  form: FormName,
  spec: ViewSpec,
  view: Pick<ViewSettings, 'layoutMix' | 'hideUnsorted'>,
): string {
  return JSON.stringify([
    form,
    spec.order,
    spec.groupBy,
    spec.colorBy,
    spec.dims,
    spec.largest,
    view.layoutMix,
    view.hideUnsorted,
  ])
}

/** A layout with everything the canvas shows around it. */
export interface LayoutSnapshot {
  key: string
  form: FormName
  /** entries of the record the layout was made from (the data nodes; the rest is the anatomy's structure) */
  dataCount: number
  layout: Layout & { group: Uint32Array; flags: Uint16Array; times: Float32Array }
  center: [number, number, number]
  anchors: Anchor[]
  sentence: Record<string, number | string>
  ms: number
  /** where each particle was when the picture was taken (x, y, z, alpha); absent: at its target */
  positions?: Float32Array
}

interface Header {
  v: number
  key: string
  form: FormName
  count: number
  dataCount: number
  pos: boolean
  home: CameraState
  baseSize: number
  radius: number
  center: [number, number, number]
  anchors: Anchor[]
  sentence: Record<string, number | string>
  ms: number
}

function sizes(count: number, dataCount: number, pos: boolean): number[] {
  return [count * 16, pos ? count * 16 : 0, count * 4, count * 4, dataCount * 4, count * 2, count]
}

/** The parts of the file in order, without copying the arrays (they go into a `Blob` as they are). */
export function encodeLayoutSnapshot(s: LayoutSnapshot): ArrayBufferView<ArrayBuffer>[] {
  const l = s.layout
  const n = l.count
  const pos = s.positions !== undefined && s.positions.length >= n * 4 ? s.positions : null
  const header: Header = {
    v: VERSION,
    key: s.key,
    form: s.form,
    count: n,
    dataCount: s.dataCount,
    pos: pos !== null,
    home: l.home,
    baseSize: l.baseSize,
    radius: l.radius,
    center: s.center,
    anchors: s.anchors,
    sentence: s.sentence,
    ms: s.ms,
  }
  let json = new TextEncoder().encode(JSON.stringify(header))
  const pad = (8 - ((8 + json.length) % 8)) % 8
  if (pad > 0) {
    const padded = new Uint8Array(json.length + pad).fill(0x20)
    padded.set(json)
    json = padded
  }
  const head = new Uint32Array([MAGIC, json.length])
  const times = new Float32Array(s.dataCount)
  times.set(l.times.subarray(0, Math.min(l.times.length, s.dataCount)))
  return [
    head,
    json,
    l.target.subarray(0, n * 4) as Float32Array<ArrayBuffer>,
    ...(pos === null ? [] : [pos.subarray(0, n * 4) as Float32Array<ArrayBuffer>]),
    l.size.subarray(0, n) as Float32Array<ArrayBuffer>,
    l.group.subarray(0, n) as Uint32Array<ArrayBuffer>,
    times,
    l.flags.subarray(0, n) as Uint16Array<ArrayBuffer>,
    l.color.subarray(0, n) as Uint8Array<ArrayBuffer>,
  ]
}

function isHeader(h: unknown): h is Header {
  if (typeof h !== 'object' || h === null) return false
  const o = h as Record<string, unknown>
  const num = (k: string): boolean => typeof o[k] === 'number' && Number.isFinite(o[k])
  const home = o['home'] as Record<string, unknown> | null | undefined
  return (
    o['v'] === VERSION &&
    typeof o['key'] === 'string' &&
    typeof o['form'] === 'string' &&
    Number.isInteger(o['count']) &&
    Number.isInteger(o['dataCount']) &&
    (o['count'] as number) > 0 &&
    (o['dataCount'] as number) >= 0 &&
    (o['dataCount'] as number) <= (o['count'] as number) &&
    typeof o['pos'] === 'boolean' &&
    num('baseSize') &&
    num('radius') &&
    Array.isArray(o['center']) &&
    o['center'].length === 3 &&
    Array.isArray(o['anchors']) &&
    typeof o['sentence'] === 'object' &&
    o['sentence'] !== null &&
    typeof home === 'object' &&
    home !== null &&
    Array.isArray(home['target']) &&
    typeof home['distance'] === 'number' &&
    typeof home['fovY'] === 'number'
  )
}

/** Reads a file back; the arrays are views into `buf`. Null for anything that is not a whole picture. */
export function decodeLayoutSnapshot(buf: ArrayBuffer): LayoutSnapshot | null {
  if (buf.byteLength < 8) return null
  const head = new Uint32Array(buf, 0, 2)
  const jsonLen = head[1] ?? 0
  if (head[0] !== MAGIC || (8 + jsonLen) % 8 !== 0 || 8 + jsonLen > buf.byteLength) return null
  let h: unknown
  try {
    h = JSON.parse(new TextDecoder().decode(new Uint8Array(buf, 8, jsonLen)))
  } catch {
    return null
  }
  if (!isHeader(h)) return null
  const want = sizes(h.count, h.dataCount, h.pos)
  let at = 8 + jsonLen
  if (at + want.reduce((a, b) => a + b, 0) !== buf.byteLength) return null
  const take = (bytes: number): number => {
    const o = at
    at += bytes
    return o
  }
  const target = new Float32Array(buf, take(want[0] ?? 0), h.count * 4)
  const positions = h.pos ? new Float32Array(buf, take(want[1] ?? 0), h.count * 4) : undefined
  const size = new Float32Array(buf, take(want[2] ?? 0), h.count)
  const group = new Uint32Array(buf, take(want[3] ?? 0), h.count)
  const times = new Float32Array(buf, take(want[4] ?? 0), h.dataCount)
  const flags = new Uint16Array(buf, take(want[5] ?? 0), h.count)
  const color = new Uint8Array(buf, take(want[6] ?? 0), h.count)
  return {
    ...(positions === undefined ? {} : { positions }),
    key: h.key,
    form: h.form,
    dataCount: h.dataCount,
    layout: {
      count: h.count,
      dataCount: h.dataCount,
      target,
      color,
      size,
      group,
      flags,
      times,
      home: h.home,
      baseSize: h.baseSize,
      radius: h.radius,
    },
    center: h.center,
    anchors: h.anchors,
    sentence: h.sentence,
    ms: h.ms,
  }
}

function same(a: ArrayLike<number>, b: ArrayLike<number>, n: number): boolean {
  if (a.length < n || b.length < n) return false
  for (let i = 0; i < n; i++) if (a[i] !== b[i] && !(Number.isNaN(a[i]) && Number.isNaN(b[i]))) return false
  return true
}

/** Whether a freshly computed layout is the picture already on screen: same particles, same places. */
export function sameLayout(
  shown: Pick<Layout, 'count' | 'target' | 'color' | 'size' | 'flags'>,
  fresh: { target: Float32Array; color: Uint8Array; size: Float32Array; flags: Uint16Array },
): boolean {
  const n = shown.count
  return (
    fresh.target.length === n * 4 &&
    same(shown.target, fresh.target, n * 4) &&
    same(shown.color, fresh.color, n) &&
    same(shown.size, fresh.size, n) &&
    (shown.flags === undefined || same(shown.flags, fresh.flags, n))
  )
}

/** A short fingerprint of where the particles stand (FNV-1a over the raw floats), for measurements. */
export function layoutHash(target: Float32Array): string {
  const b = new Uint8Array(target.buffer, target.byteOffset, target.byteLength)
  let h = 0x811c9dc5
  for (let i = 0; i < b.length; i++) {
    h ^= b[i] ?? 0
    h = Math.imul(h, 0x01000193)
  }
  return (h >>> 0).toString(16).padStart(8, '0')
}
