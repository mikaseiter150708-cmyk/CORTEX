// Invented answers of `GET /api/memory` for tests and screenshots. The window-open numbers are the
// measured baseline of docs/RAM.md (window open at rest, 573 MB); nothing here is a new measurement.
const MIB = 1024 * 1024

const BUDGETS = [
  { id: 'background', what: 'Background: window closed, service only', limit_bytes: 45 * MIB, kind: 'rest' },
  { id: 'mcp', what: 'Each `cortex mcp` bridge', limit_bytes: 4 * MIB, kind: 'each' },
  { id: 'idle', what: 'Window open, brain at rest', limit_bytes: 220 * MIB, kind: 'rest' },
  { id: 'load', what: 'Window open, full load', limit_bytes: 300 * MIB, kind: 'peak' },
  { id: 'hidden', what: 'Window minimised, covered or screen off', limit_bytes: 130 * MIB, kind: 'rest' },
  { id: 'million', what: 'Record with 1,000,000 entries', limit_bytes: 320 * MIB, kind: 'rest' },
  { id: 'import', what: 'Import of a 1 GB export', limit_bytes: 200 * MIB, kind: 'growth' },
  { id: 'embed', what: 'Embedding job', limit_bytes: 70 * MIB, kind: 'growth' },
].map((b) => ({ ...b, checked_here: true }))

function answer(mibs: Record<string, number>, bridges: number[], external: [string, number][]): unknown {
  const processes = [
    ...Object.entries(mibs).map(([role, v], i) => ({
      pid: 4100 + i * 7,
      role,
      name: role,
      bytes: Math.round(v * MIB),
    })),
    ...bridges.map((v, i) => ({
      pid: 4300 + i * 11,
      role: 'mcp',
      name: 'cortex',
      bytes: Math.round(v * MIB),
    })),
  ]
  const total = processes.reduce((n, p) => n + p.bytes, 0)
  const extra = bridges.length * 4 * MIB
  return {
    measured: 'phys_footprint',
    state: 'window',
    total_bytes: total,
    limit_bytes: 300 * MIB + extra,
    rest_limit_bytes: 220 * MIB + extra,
    over_at_rest: total > 220 * MIB + extra,
    over: [],
    processes,
    budgets: BUDGETS,
    external_models_shown: true,
    external_models: external.map(([name, v], i) => ({ pid: 5120 + i, name, bytes: Math.round(v * MIB) })),
    service: { pressure: 'normal', caches: [] },
  }
}

/** Window open at rest, inside the budget, two bridges, one model of another program. */
export const WITHIN = answer(
  { service: 38.4, app: 41.2, web_content: 74.6, web_gpu: 49.1, web_network: 6.3 },
  [2.1, 2.4],
  [['ollama', 4312]],
)

/** The measured state before the memory work: 573 MB with the window open at rest. */
export const OVER = answer({ service: 147, app: 44, web_content: 237, web_gpu: 137, web_network: 8 }, [], [])
