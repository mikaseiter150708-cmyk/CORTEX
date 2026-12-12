import { describe, expect, it } from 'vitest'
import {
  PARTS,
  agentWord,
  blocked,
  diffLines,
  finished,
  initialConnect,
  plan,
  retryable,
  tilde,
  type Agent,
} from './model'

const agent = (slug: string, p: Partial<Agent> = {}): Agent => ({
  slug,
  name: slug,
  found: true,
  found_by: '',
  config_path: `/h/.${slug}/mcp.json`,
  connected: false,
  running: false,
  ...p,
})

describe('Set-Up screen (08 §5.32, 07 §8.9)', () => {
  it('plans the required steps, then the optional parts and the agents switched on', () => {
    const agents = [agent('claude-code'), agent('cursor'), agent('windsurf', { found: false })]
    const steps = plan({ command: true, hooks: true, extension: false }, agents, {
      'claude-code': true,
      cursor: false,
    })
    expect(steps.map((s) => s.key)).toEqual([
      'record',
      'service',
      'servers',
      'command',
      'hooks',
      'agent:claude-code',
    ])
    expect(steps.filter((s) => s.required)).toHaveLength(3)
    // hooks only when Claude Code was found
    expect(plan({ hooks: true }, [agent('cursor')], {}).map((s) => s.key)).not.toContain('hooks')
  })
  it('switch on = connected: every found agent starts on, off disconnects a connected one', () => {
    const agents = [agent('a'), agent('b', { connected: true }), agent('c', { found: false })]
    expect(initialConnect(agents)).toEqual({ a: true, b: true })
    // on for a connected agent changes nothing; off for it plans a disconnect
    expect(plan({}, agents, { a: true, b: true }).map((s) => s.key)).toEqual([
      'record',
      'service',
      'servers',
      'agent:a',
    ])
    const off = plan({}, agents, { a: false, b: false })
    expect(off.map((s) => s.key)).toEqual(['record', 'service', 'servers', 'remove:b'])
    expect(off[3]?.text).toBe('Disconnect b')
    expect(agentWord({ connected: true }, true)).toBe('CONNECTED')
    expect(agentWord({ connected: true }, false)).toBe('WILL DISCONNECT')
    expect(agentWord({ connected: false }, true)).toBe('WILL CONNECT')
    // after a run that could not connect it: what is true, not what "will" happen (critic round 2)
    expect(agentWord({ connected: false }, true, true)).toBe('NOT CONNECTED')
  })
  it('offers the optional steps that failed again; the Chrome extension says why it is off', () => {
    const s = plan({ command: true }, [agent('cursor')], { cursor: true }).map((x) => ({
      ...x,
      state: x.key === 'agent:cursor' ? ('failed' as const) : ('done' as const),
    }))
    expect(retryable(s).map((x) => x.key)).toEqual(['agent:cursor'])
    const ext = PARTS.find((p) => p.key === 'extension')
    expect(ext?.later).toBe('Comes in a later version. Nothing is installed for it now.')
    // nothing is planned for it, even when asked
    expect(plan({ extension: true }, [], {}).map((x) => x.key)).not.toContain('extension')
  })
  it('knows when a run is over and when a required step stops it', () => {
    const s = plan({}, [], {})
    expect(finished(s)).toBe(false)
    const done = s.map((x) => ({ ...x, state: 'done' as const }))
    expect(finished(done)).toBe(true)
    expect(blocked(done)).toBe(false)
    expect(blocked([{ ...done[0], state: 'failed' as const, key: 'record', text: '', required: true }])).toBe(
      true,
    )
  })
  it('shows paths from the home and diffs by line kind', () => {
    expect(tilde('/h/.cursor/mcp.json', '/h')).toBe('~/.cursor/mcp.json')
    expect(tilde('/other/x', '/h')).toBe('/other/x')
    expect(diffLines('--- a\n+++ b\n@@ -1 +1 @@\n-old\n+new\n same\n').map((l) => l.kind)).toEqual([
      'same',
      'same',
      'hunk',
      'del',
      'add',
      'same',
    ])
  })
})
