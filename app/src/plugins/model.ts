// Settings → Plugins (02 §10): the plugins the service knows, their rights in plain words, and the
// sandboxed frame of a plugin view (02 §10.4 rule 4: no network, data only by postMessage).
import { z } from 'zod'

export const Plugin = z.object({
  id: z.string(),
  key: z.string(),
  manifest: z
    .object({
      id: z.string(),
      name: z.string(),
      version: z.string(),
      author: z.string().nullable().optional(),
      description: z.string().nullable().optional(),
      permissions: z.array(z.string()),
      network: z.array(z.string()),
      spaces: z.array(z.string()),
    })
    .loose(),
  state: z.enum(['installed', 'enabled', 'disabled']),
  disabled_reason: z.string().nullable(),
  files_hash: z.string(),
  rights: z.array(z.string()),
  running: z.boolean().optional(),
  registered: z
    .object({
      commands: z.array(z.object({ id: z.string(), title: z.string() })),
      views: z.array(z.object({ id: z.string(), title: z.string(), html: z.string() })),
      notices: z.array(z.object({ kind: z.unknown(), text: z.unknown() }).loose()),
    })
    .loose()
    .nullable()
    .optional(),
})
export type Plugin = z.infer<typeof Plugin>
export const PluginList = z.object({ plugins: z.array(Plugin) })

const REASONS: Record<string, string> = {
  memory: 'switched off: it used more than 64 MB',
  cpu: 'switched off: one call ran too long',
  rate: 'switched off: more than 100 calls a second',
  writes: 'switched off: more than 1,000 writes an hour',
  crashed: 'switched off: it stopped working',
  changed: 'changed since your yes: look at its rights again',
  by_you: 'switched off by you',
}

/** The state line of a plugin. */
export function stateLine(p: Plugin): string {
  if (p.state === 'installed') {
    return p.disabled_reason === 'changed' ? (REASONS['changed'] ?? '') : 'waits for your yes'
  }
  if (p.state === 'disabled') return REASONS[p.disabled_reason ?? 'by_you'] ?? 'switched off'
  return p.running === true ? 'on · running in its sandbox' : 'on'
}

/** The CSP of a plugin view: its own inline code and styles, pictures as data, nothing else — no
 *  fetch, no XHR, no WebSocket, no form, no frame (02 §10.3, 07 §8.8). */
export const VIEW_CSP =
  "default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; img-src data:; connect-src 'none'; form-action 'none'; frame-src 'none'; base-uri 'none'"

/** The document of a plugin view: the CSP first, then the plugin's HTML. */
export function viewDocument(html: string): string {
  return `<!doctype html><html><head><meta charset="utf-8"><meta http-equiv="Content-Security-Policy" content="${VIEW_CSP}"></head><body>${html}</body></html>`
}
