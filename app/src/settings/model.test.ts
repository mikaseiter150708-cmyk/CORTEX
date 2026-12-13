import { describe, expect, it } from 'vitest'
import { OVER, WITHIN } from './fixtures'
import { Memory, limitText, lineText, mb, reason, stateOf, verdict, view } from './model'

const MIB = 1024 * 1024

describe('memory numbers', () => {
  it('shows MB the way Activity Monitor counts, one decimal below 100', () => {
    expect(mb(38.44 * MIB)).toBe('38.4 MB')
    expect(mb(0)).toBe('0.0 MB')
    expect(mb(99.96 * MIB)).toBe('100 MB')
    expect(mb(573 * MIB)).toBe('573 MB')
    expect(mb(4312 * MIB)).toBe('4,312 MB')
  })

  it('writes a budget as the spec does', () => {
    expect(limitText(220 * MIB)).toBe('≤ 220 MB')
    expect(limitText(300 * MIB, 'peak')).toBe('≤ 300 MB peak')
    expect(limitText(4 * MIB, 'each')).toBe('≤ 4 MB each')
    expect(limitText(200 * MIB, 'growth')).toBe('+ ≤ 200 MB')
  })

  it('reads the state: a window the service cannot look into is at rest behind this page', () => {
    expect(stateOf('window')).toBe('idle')
    expect(stateOf('background')).toBe('background')
    expect(stateOf('load')).toBe('load')
    expect(stateOf('hidden')).toBe('hidden')
    expect(stateOf('else')).toBeNull()
  })
})

describe('memory view', () => {
  it('lists the processes in a fixed order and numbers several bridges', () => {
    const v = view(Memory.parse(WITHIN))
    expect(v.processes.map((p) => p.label)).toEqual([
      'Service',
      'App',
      'Web content',
      'Graphics',
      'Network',
      'MCP bridge 1',
      'MCP bridge 2',
    ])
    expect(v.bridges).toBe(2)
    expect(v.largest?.label).toBe('Web content')
  })

  it('compares the total with the budget of the state plus 4 MB per bridge', () => {
    const v = view(Memory.parse(WITHIN))
    expect(v.state).toBe('idle')
    expect(v.limit).toBe(228 * MIB)
    expect(v.over).toBe(0)
    expect(mb(v.total)).toBe('214 MB')
    expect(verdict(v)).toBe('Within budget · 13.9 MB left')
    expect(lineText(v)).toBe('budget 228 MB with 2 MCP bridges')
    expect(v.budgets.filter((b) => b.current).map((b) => b.id)).toEqual(['idle'])
  })

  it('says over budget plainly and names the largest process', () => {
    const v = view(Memory.parse(OVER))
    expect(v.over).toBe(353 * MIB)
    expect(verdict(v)).toBe('Over budget by 353 MB · largest: Web content, 237 MB')
    expect(lineText(v)).toBe('budget 220 MB')
  })

  it('never counts the models of other programs', () => {
    const raw = Memory.parse(WITHIN)
    const v = view(raw)
    expect(v.external).toEqual([{ key: 'ollama:5120', name: 'ollama', pid: 5120, bytes: 4312 * MIB }])
    expect(v.total).toBe(raw.processes.reduce((n, p) => n + p.bytes, 0))
    expect(v.total).toBeLessThan(4312 * MIB)
  })

  it('orders the budgets by state first and writes each as the spec does', () => {
    const v = view(Memory.parse(WITHIN))
    expect(v.budgets.map((b) => `${b.label} ${b.limit}`)).toEqual([
      'Window open, at rest ≤ 220 MB',
      'Window open, full load ≤ 300 MB peak',
      'Minimised, covered or screen off ≤ 130 MB',
      'Background, window closed ≤ 45 MB',
      'Each MCP bridge ≤ 4 MB each',
      'Record with 1,000,000 entries, at rest ≤ 320 MB',
      'Import of a 1 GB export, service above rest + ≤ 200 MB',
      'Embedding job, service above rest + ≤ 70 MB',
    ])
  })

  it('marks a bridge that is over its own budget', () => {
    const v = view(
      Memory.parse({
        total_bytes: 36 * MIB,
        state: 'background',
        limit_bytes: 49 * MIB,
        processes: [
          { pid: 9, role: 'mcp', bytes: 6 * MIB },
          { pid: 2, role: 'service', bytes: 30 * MIB },
        ],
        budgets: [
          { id: 'background', limit_bytes: 45 * MIB },
          { id: 'mcp', limit_bytes: 4 * MIB },
        ],
      }),
    )
    expect(v.processes.map((p) => [p.label, p.over])).toEqual([
      ['Service', 0],
      ['MCP bridge', 2 * MIB],
    ])
    expect(v.state).toBe('background')
    // the page reading this is open: a service that sees no app window is read from outside the app, so
    // the "window closed" line is not compared (critic 7A finding 8: "OVER BUDGET · 119 MB")
    expect(v.outside).toBe(true)
    expect(v.limit).toBeNull()
    expect(v.over).toBe(0)
    expect(verdict(v)).toMatch(/outside the CORTEX window/)
    // and no budget row is "now": "NOW · 118 MB" stood against the 45 MB window-closed line (critic 7A
    // round 2, finding 4; D-120)
    expect(v.budgets.some((b) => b.current)).toBe(false)
  })

  it('reads the short form too: budgets by state, `external`, extra fields ignored', () => {
    const v = view(
      Memory.parse({
        total_bytes: 140 * MIB,
        state: 'hidden',
        processes: [{ pid: 1, role: 'service', bytes: 40 * MIB, threads: 7 }],
        budgets: [
          { state: 'hidden', bytes: 130 * MIB },
          { state: 'idle', bytes: 220 * MIB },
        ],
        external: [{ name: 'ollama', pid: 77, bytes: 900 * MIB }],
        new_field: true,
      }),
    )
    expect(v.state).toBe('hidden')
    expect(v.over).toBe(10 * MIB)
    expect(v.budgets.map((b) => [b.id, b.current])).toEqual([
      ['idle', false],
      ['hidden', true],
    ])
    expect(v.external).toHaveLength(1)
    expect(v.externalShown).toBe(true)
    expect(v.pressure).toBeNull()
  })

  it('has no verdict without a budget for the state, and names unknown processes', () => {
    const v = view(
      Memory.parse({
        total_bytes: 9 * MIB,
        state: 'window',
        processes: [{ pid: 3, role: 'helper', name: 'cortex-helper', bytes: 9 * MIB }],
        external_models_shown: false,
        external_models: [],
        service: { pressure: 'warn' },
      }),
    )
    expect(v.limit).toBeNull()
    expect(v.over).toBe(0)
    expect(verdict(v)).toBe('No budget is known for this state.')
    expect(v.processes[0]?.label).toBe('cortex-helper')
    expect(v.budgets).toEqual([])
    expect(v.externalShown).toBe(false)
    expect(v.pressure).toBe('warn')
  })

  it('refuses an answer without the numbers the page is about', () => {
    expect(Memory.safeParse({ state: 'window', processes: [] }).success).toBe(false)
    expect(Memory.safeParse({ total_bytes: '9', state: 'window', processes: [] }).success).toBe(false)
  })

  it('says why memory could not be read', () => {
    expect(reason('INTERNAL', 'HTTP 404')).toBe('This service does not report its memory yet.')
    expect(reason('NOT_FOUND', 'no such route')).toBe('This service does not report its memory yet.')
    expect(reason('CORTEX_UNAVAILABLE', 'The CORTEX service is not running.')).toBe(
      'The CORTEX service is not running.',
    )
    expect(reason('FORMAT', 'x')).toBe('The service answered in a form this page does not know.')
  })
})
