// The Set-Up screen (08 §5.32, 07 §8.9, §2.12): what will be installed, the AI agents found on this Mac,
// and the run as a list of steps. Shapes of `GET /api/agents/detect`, `POST /api/agents/{slug}/config/
// preview|apply`, `GET /api/agents/{slug}/snippet` (07 §7 "Agenten") and `POST /api/hooks/install`
// (the hooks branch). The service writes every file; the page never touches an agent's config.
import { z } from 'zod'

export const Agent = z.object({
  slug: z.string(),
  name: z.string(),
  found: z.boolean(),
  /** "~/.claude exists", "claude in PATH", "/Applications/Cursor.app" */
  found_by: z.string(),
  config_path: z.string(),
  connected: z.boolean(),
  running: z.boolean(),
})
export type Agent = z.infer<typeof Agent>

export const Detect = z.object({
  /** the home the service looked in (an invented one in development) */
  home: z.string(),
  invented: z.boolean(),
  agents: z.array(Agent),
  hooks: z.object({ available: z.boolean(), installed: z.boolean(), settings: z.string() }),
  setup: z.object({ completed_version: z.string().nullable() }),
})
export type Detect = z.infer<typeof Detect>

export const Preview = z.object({
  path: z.string(),
  diff: z.string(),
  changed: z.boolean(),
  existed: z.boolean(),
})
export type Preview = z.infer<typeof Preview>

export const Applied = z.object({
  path: z.string(),
  applied: z.boolean(),
  backup: z.string().nullable(),
  /** "Restart Claude Desktop to connect." when the agent was running */
  restart: z.string().nullable(),
})
export type Applied = z.infer<typeof Applied>

export const Snippet = z.object({ snippet: z.string(), format: z.string(), target: z.string() })
export type Snippet = z.infer<typeof Snippet>

export const HooksAnswer = z.object({
  settings: z.string(),
  changed: z.boolean(),
  diff: z.string(),
  applied: z.boolean(),
})
export type HooksAnswer = z.infer<typeof HooksAnswer>

/** A part of the install (07 §8.9 list): required ones have no switch. */
export interface Part {
  key: 'service' | 'record' | 'servers' | 'command' | 'hooks' | 'extension' | 'updates'
  text: string
  required: boolean
  /** on unless said otherwise */
  on: boolean
  /** not in this version: shown, switched off, with the word why (critic round 2) */
  later?: string
}

export const PARTS: readonly Part[] = [
  { key: 'service', text: 'A background service that keeps your record', required: true, on: true },
  { key: 'record', text: 'An empty, private record on this Mac', required: true, on: true },
  { key: 'servers', text: 'Local servers for MCP and the API (127.0.0.1 only)', required: true, on: true },
  { key: 'command', text: 'The cortex command', required: false, on: true },
  { key: 'hooks', text: 'Claude Code hooks', required: false, on: true },
  {
    key: 'extension',
    text: 'Chrome extension',
    required: false,
    on: false,
    later: 'Comes in a later version. Nothing is installed for it now.',
  },
  { key: 'updates', text: 'Check for updates', required: false, on: true },
]

export type StepState = 'waiting' | 'running' | 'done' | 'failed' | 'skipped'

export interface Step {
  key: string
  text: string
  required: boolean
  state: StepState
  note?: string
}

/** The steps of a run (07 §8.9 point 3: a–h), from the parts switched on and the agents to connect. */
export function plan(
  on: Record<string, boolean>,
  agents: readonly Agent[],
  connect: Record<string, boolean>,
): Step[] {
  const steps: Step[] = [
    { key: 'record', text: 'Create the record and its key', required: true, state: 'waiting' },
    { key: 'service', text: 'Start the background service', required: true, state: 'waiting' },
    { key: 'servers', text: 'Check the local servers (127.0.0.1)', required: true, state: 'waiting' },
  ]
  if (on['command'] === true)
    steps.push({ key: 'command', text: 'Install the cortex command', required: false, state: 'waiting' })
  if (on['hooks'] === true && agents.some((a) => a.slug === 'claude-code' && a.found))
    steps.push({ key: 'hooks', text: 'Add the Claude Code hooks', required: false, state: 'waiting' })
  // the switch is the state the person wants: on connects an agent that is not connected yet, off
  // disconnects one that is (its cortex entry is taken out of the config, with a backup)
  for (const a of agents) {
    if (!a.found) continue
    const want = connect[a.slug] === true
    if (want && !a.connected)
      steps.push({ key: `agent:${a.slug}`, text: `Connect ${a.name}`, required: false, state: 'waiting' })
    if (!want && a.connected)
      steps.push({ key: `remove:${a.slug}`, text: `Disconnect ${a.name}`, required: false, state: 'waiting' })
  }
  return steps
}

/** The first switch state of every found agent: on. A connected agent's switch is on because it is
 *  connected (switching it off disconnects it); one not connected yet is on to be connected. */
export function initialConnect(agents: readonly Agent[]): Record<string, boolean> {
  return Object.fromEntries(agents.filter((a) => a.found).map((a) => [a.slug, true]))
}

/** The word beside an agent's switch: what is true now, or what Set Up will do. After a run that
 *  could not connect it (`failed`), it says so: the run is over, nothing "will" happen by itself. */
export function agentWord(a: Pick<Agent, 'connected'>, want: boolean, failed = false): string {
  if (a.connected) return want ? 'CONNECTED' : 'WILL DISCONNECT'
  if (failed) return 'NOT CONNECTED'
  return want ? 'WILL CONNECT' : 'NOT CONNECTED'
}

/** Optional steps the run could not do: Set Up offers them again (critic round 2). */
export function retryable(steps: readonly Step[]): Step[] {
  return steps.filter((s) => !s.required && s.state === 'failed')
}

/** `/Users/x/.cursor/mcp.json` → `~/.cursor/mcp.json` when it lies in the home looked at. */
export function tilde(path: string, home: string): string {
  if (home !== '' && path.startsWith(`${home}/`)) return `~${path.slice(home.length)}`
  return path
}

/** Lines of a unified diff with their kind, for the mono view. */
export function diffLines(diff: string): { text: string; kind: 'add' | 'del' | 'hunk' | 'same' }[] {
  return diff
    .split('\n')
    .filter((l, i, all) => !(i === all.length - 1 && l === ''))
    .map((l) => ({
      text: l,
      kind:
        l.startsWith('+') && !l.startsWith('+++')
          ? ('add' as const)
          : l.startsWith('-') && !l.startsWith('---')
            ? ('del' as const)
            : l.startsWith('@@')
              ? ('hunk' as const)
              : ('same' as const),
    }))
}

/** The run is over: every step has an end state. */
export function finished(steps: readonly Step[]): boolean {
  return (
    steps.length > 0 &&
    steps.every((s) => s.state === 'done' || s.state === 'failed' || s.state === 'skipped')
  )
}

/** A required step failed: nothing half-done stays, the person can try again (07 §8.9). */
export function blocked(steps: readonly Step[]): boolean {
  return steps.some((s) => s.required && s.state === 'failed')
}
