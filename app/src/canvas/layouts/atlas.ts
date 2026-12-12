// The anatomy atlas (spec 16 §2.2): built by scripts/anatomy/build.py from Z-Anatomy (CC BY-SA 4.0) into
// assets/anatomy — the LOD1 tissue mesh and area-weighted particle slots on the cortex, cord and nerves.
import tissueUrl from '../../../../assets/anatomy/tissue_lod1.bin?url'
import samplesUrl from '../../../../assets/anatomy/samples.bin?url'
import metaJson from '../../../../assets/anatomy/anatomy.json'

export type AtlasGroup = 'cortex' | 'cerebellum' | 'brainstem' | 'cord' | 'nerve' | 'deep' | 'spine'

export interface AtlasRegion {
  key: string
  name: string
  side: 'l' | 'r' | 'm'
  group: AtlasGroup
  kind: string
}

export interface AtlasMeta {
  bounds: { min: number[]; max: number[] }
  /** brain and spine only: what the start view frames (the nerves to hands and feet reach beyond) */
  coreBounds?: { min: number[]; max: number[] }
  lod1: { vertices: number; triangles: number }
  samples: { count: number; sets: { group: AtlasGroup; start: number; count: number }[] }
  regions: AtlasRegion[]
}

export const atlasMeta = metaJson as unknown as AtlasMeta

export const GROUP_CODE: Record<AtlasGroup, number> = {
  cortex: 0,
  cerebellum: 1,
  brainstem: 2,
  cord: 3,
  nerve: 4,
  deep: 5,
  spine: 6,
}

/** LOD1 tissue mesh: positions, packed normal + cavity, anatomical group per vertex, indices. */
export interface TissueMesh {
  positions: Float32Array
  normalCavity: Int8Array // xyz normal (×127), w cavity as uint8 (read via Uint8Array view)
  group: Uint8Array
  indices: Uint32Array
}

/** Particle slots: position, normal, depth along the body (0 brain … 1 feet), region. */
export interface AtlasSamples {
  positions: Float32Array
  normals: Int8Array // xyz ×127, stride 4
  depth: Uint8Array
  region: Uint16Array
}

export async function loadTissue(): Promise<TissueMesh> {
  const b = await (await fetch(tissueUrl)).arrayBuffer()
  const nv = atlasMeta.lod1.vertices
  const nt = atlasMeta.lod1.triangles
  const positions = new Float32Array(b, 0, nv * 3)
  const normalCavity = new Int8Array(b, nv * 12, nv * 4)
  const region = new Uint16Array(b, nv * 16, nv)
  let off = nv * 16 + nv * 2
  if (off % 4 !== 0) off += 2
  const indices = new Uint32Array(b, off, nt * 3)
  const group = new Uint8Array(nv)
  for (let i = 0; i < nv; i++) {
    const r = atlasMeta.regions[region[i] ?? 0]
    group[i] = GROUP_CODE[r?.group ?? 'deep']
  }
  return { positions, normalCavity, group, indices }
}

export async function loadSamples(): Promise<ArrayBuffer> {
  return (await fetch(samplesUrl)).arrayBuffer()
}

export function parseSamples(b: ArrayBuffer): AtlasSamples {
  const n = atlasMeta.samples.count
  const positions = new Float32Array(b, 0, n * 3)
  const packed = new Uint8Array(b, n * 12, n * 4)
  const normals = new Int8Array(b, n * 12, n * 4)
  const depth = new Uint8Array(n)
  for (let i = 0; i < n; i++) depth[i] = packed[i * 4 + 3] ?? 0
  const region = new Uint16Array(b, n * 16, n)
  return { positions, normals, depth, region }
}
