// Typed client for the local REST API of cortexd (spec/07 §7). In the Tauri window the Rust side
// injects `window.__CORTEX_API__ = { url, token }`; in the browser during development Vite proxies
// `/api` to the dev service and adds the token (vite.config.ts), so the UI never stores it.
import { z } from 'zod'

declare global {
  interface Window {
    __CORTEX_API__?: { url: string; token: string }
  }
}

const base = (): string => window.__CORTEX_API__?.url ?? ''

function headers(json: boolean): HeadersInit {
  const h: Record<string, string> = {}
  const t = window.__CORTEX_API__?.token
  if (t !== undefined) h['x-cortex-token'] = t
  if (json) h['Content-Type'] = 'application/json'
  return h
}

export class ApiError extends Error {
  constructor(
    readonly code: string,
    message: string,
    /** the service wants the person's Touch ID in the app for this request (D-069) */
    readonly touchId = false,
  ) {
    super(message)
  }
}

const ErrorBody = z.object({
  error: z.object({
    code: z.string(),
    message: z.string().default(''),
    /** the service's details stand in the error object itself (`touch_id`, `purpose`) */
    touch_id: z.boolean().optional(),
  }),
})

async function call<T>(schema: z.ZodType<T>, path: string, init?: RequestInit): Promise<T> {
  let res: Response
  try {
    // a plain GET carries the token too: without it the app's window (which has no dev proxy adding
    // it) was turned away, and the saved view settings, bookmarks and assignments never loaded
    res = await fetch(base() + path, init ?? { headers: headers(false) })
  } catch {
    throw new ApiError('CORTEX_UNAVAILABLE', 'The CORTEX service is not running.')
  }
  if (res.status === 423) lockedNow()
  const body: unknown = await res.json().catch(() => null)
  if (!res.ok) {
    const e = ErrorBody.safeParse(body)
    throw new ApiError(
      e.success ? e.data.error.code : 'INTERNAL',
      e.success ? e.data.error.message : `HTTP ${String(res.status)}`,
      e.success && e.data.error.touch_id === true,
    )
  }
  return schema.parse(body)
}

/** 423 `CORTEX_LOCKED`: the record locked (spec 06, docs/api/lock.md); the page goes back to the sign-in. */
function lockedNow(): void {
  window.dispatchEvent(new Event('cortex:locked'))
}

export const Hit = z.object({
  id: z.string(),
  short: z.string(),
  num: z.number().optional(),
  excerpt: z.string(),
  author: z.enum(['human', 'machine', 'quoted']),
  speaker: z.string(),
  kind: z.string().nullable(),
  created_at: z.number(),
  sealed_at: z.number(),
  claimed_at: z.number().nullable(),
  verified: z.boolean(),
  seq: z.number().nullable(),
  conversation: z.string().nullable(),
  project: z.string().nullable(),
  source: z.string(),
  /** the conversation's id (spec 25 §5: "Carry over…" in the row's context menu) */
  conversation_id: z.string().nullable().optional(),
})
export type Hit = z.infer<typeof Hit>

const Records = z.object({ records: z.array(Hit), took_ms: z.number() })

export const Status = z.object({
  service: z.string(),
  version: z.string(),
  counts: z.object({
    records: z.number(),
    conversations: z.number(),
    sealed_blocks: z.number(),
    head_seq: z.number().nullable(),
  }),
  head: z.object({ seq: z.number(), hash: z.string(), sealed_at: z.string() }).nullable(),
  open_block: z.object({ day: z.string(), entries: z.number() }).nullable(),
  last_block: z.object({ day: z.string(), status: z.string(), entries: z.number().nullable() }).nullable(),
  jobs: z.array(z.object({ id: z.string(), type: z.string(), progress: z.number(), detail: z.unknown() })),
  record_live: z.boolean(),
  stamping: z.object({ enabled: z.boolean(), rfc3161: z.array(z.string()), opentimestamps: z.boolean() }),
  last_verify: z.object({ result: z.string(), at: z.string() }).nullable(),
  /** spec 22 §1: the built-in AI's helper is working */
  builtin_running: z.boolean().optional(),
  /** 01 §4.10, T-46: the record holds the demo corpus or invented fixtures (status line DEMO CORPUS) */
  demo: z.boolean().optional(),
})
export type Status = z.infer<typeof Status>

export const RecordDetail = z.object({
  id: z.string(),
  short: z.string(),
  text: z.string(),
  speaker: z.string(),
  speaker_name: z.string().nullable(),
  author: z.enum(['human', 'machine', 'quoted']),
  kind: z.string().nullable(),
  claimed_at: z.number().nullable(),
  sealed_at: z.number(),
  created_at: z.number(),
  verified: z.boolean(),
  seq: z.number().nullable(),
  redacted: z.boolean(),
  reaction: z.string().nullable(),
  conversation: z.string().nullable(),
  project: z.string().nullable(),
  source: z.string(),
  entry_id: z.string().nullable(),
  entry_hash: z.string().nullable(),
  op: z.string().nullable(),
  block_day: z.string().nullable(),
  block_status: z.string().nullable(),
  version: z.number(),
  /** The entry's conversation (carry over, spec 25 §5); older services do not send it. */
  conversation_id: z.string().nullable().optional(),
  versions: z
    .array(
      z.object({
        id: z.string(),
        version: z.number(),
        sealed_at: z.number(),
        verified: z.boolean(),
        chars: z.number(),
        current: z.boolean(),
        /** the version's own record number; older services do not send it */
        short: z.string().optional(),
      }),
    )
    .optional(),
  context: z
    .array(
      z.object({
        id: z.string(),
        short: z.string(),
        position: z.number(),
        speaker: z.string(),
        author: z.string(),
        text: z.string(),
        created_at: z.number(),
        self: z.boolean(),
      }),
    )
    .optional(),
})
export type RecordDetail = z.infer<typeof RecordDetail>

export const api = {
  status: () => call(Status, '/api/status', { headers: headers(false) }),
  records: (q: string, limit = 200, offset = 0) =>
    call(Records, `/api/records?limit=${String(limit)}&offset=${String(offset)}&q=${encodeURIComponent(q)}`, {
      headers: headers(false),
    }),
  record: (id: string) =>
    call(RecordDetail, `/api/records/${encodeURIComponent(id)}`, { headers: headers(false) }),
  ticket: () =>
    call(z.object({ ticket: z.string() }), '/api/session', {
      method: 'POST',
      headers: headers(true),
      body: '{}',
    }),
}

/** Server-sent events with one-time tickets and automatic reconnect (07 §1.4). */
export function subscribe(
  onEvent: (kind: string, data: unknown) => void,
  only?: readonly string[],
): () => void {
  let es: EventSource | null = null
  let stopped = false
  const all = [
    'records.added',
    'job.progress',
    'job.done',
    'job.failed',
    'seal.block',
    'stamp.confirmed',
    'service.state',
    'source.state',
    'live.state',
    'export.arrived',
    'export.found',
    'export.needs_user',
    'export.expired',
    'memory.pressure',
    'lock.state',
    // the AI's moments (05 §18.12, 09 §9.7, §9.10): ai/events.ts
    'recall.started',
    'recall.finished',
    'lesson.created',
    // a tool call arrives and is answered: the Constellation's light dots (13 §2.1)
    'tool.call',
  ]
  const kinds = only ?? all
  const open = async (): Promise<void> => {
    try {
      const { ticket } = await api.ticket()
      if (stopped) return
      es = new EventSource(`${base()}/api/events?ticket=${ticket}`)
      for (const k of kinds) {
        es.addEventListener(k, (ev: MessageEvent<string>) => {
          let data: unknown = null
          try {
            data = JSON.parse(ev.data)
          } catch {
            data = null
          }
          onEvent(k, data)
        })
      }
      es.onerror = () => {
        es?.close()
        if (!stopped) window.setTimeout(() => void open(), 2000)
      }
    } catch {
      if (!stopped) window.setTimeout(() => void open(), 3000)
    }
  }
  void open()
  return () => {
    stopped = true
    es?.close()
  }
}

/** Binary GET (canvas snapshot, 09 §1.3 / D-022). */
export async function fetchBinary(path: string): Promise<ArrayBuffer> {
  let res: Response
  try {
    res = await fetch(base() + path, { headers: headers(false) })
  } catch {
    throw new ApiError('CORTEX_UNAVAILABLE', 'The CORTEX service is not running.')
  }
  if (res.status === 423) lockedNow()
  if (!res.ok) throw new ApiError('INTERNAL', `HTTP ${String(res.status)}`)
  return res.arrayBuffer()
}

/** The picture the window closed with (20 §3.1, `viz_snapshot.bin`); null when none is saved. */
export async function getLayoutSnapshot(): Promise<ArrayBuffer | null> {
  const early = window.__CORTEX_EARLY__
  if (early?.layout !== undefined) {
    const answer = early.layout
    delete early.layout
    return answer
  }
  const res = await fetch(base() + '/api/viz/layout', { headers: headers(false) })
  if (res.status !== 200) return null
  return res.arrayBuffer()
}

/** Hands the picture on screen to the service; the parts go out as they are, uncopied. */
export async function putLayoutSnapshot(parts: BlobPart[]): Promise<void> {
  const h = headers(false) as Record<string, string>
  h['Content-Type'] = 'application/octet-stream'
  const res = await fetch(base() + '/api/viz/layout', { method: 'PUT', headers: h, body: new Blob(parts) })
  if (!res.ok) throw new ApiError('INTERNAL', `HTTP ${String(res.status)}`)
}

/** All hits of a search as record nums (09 §9.9); the list pages, the canvas lights every match. */
export async function searchNums(q: string): Promise<Uint32Array> {
  return new Uint32Array(await fetchBinary(`/api/search/nums?q=${encodeURIComponent(q)}`))
}

const VizTextItem = z.object({
  layer: z.number(),
  ref: z.number(),
  id: z.string(),
  text: z.string(),
  at: z.number(),
  verified: z.boolean().optional(),
  source: z.string().optional(),
  author: z.string().optional(),
  count: z.number().optional(),
})
export type VizTextItem = z.infer<typeof VizTextItem>

/** Excerpts for canvas tooltips (09 §1.3 `viz_text`, ≤ 200 per call). */
export async function vizText(refs: [number, number][]): Promise<VizTextItem[]> {
  const r = await call(z.object({ items: z.array(VizTextItem) }), '/api/viz/text', {
    method: 'POST',
    headers: headers(true),
    body: JSON.stringify({ refs }),
  })
  return r.items
}

/** View drawer settings (08 §5.16, `settings.ui.view`). */
export async function getViewSettings(): Promise<Record<string, unknown>> {
  const schema = z.record(z.string(), z.unknown())
  // a reopened window has asked already, before this code was loaded (lib/shellBridge.ts)
  const early = window.__CORTEX_EARLY__
  if (early?.view !== undefined) {
    const answer = early.view
    delete early.view
    const v = schema.safeParse(await answer)
    if (v.success) return v.data
  }
  return call(schema, '/api/ui/view')
}

export async function putViewSettings(v: Record<string, unknown>): Promise<void> {
  await call(z.record(z.string(), z.unknown()), '/api/ui/view', {
    method: 'PUT',
    headers: headers(true),
    body: JSON.stringify(v),
  })
}

// ---------- camera bookmarks (spec 16, test 22) ----------
const CameraJson = z.object({
  target: z.tuple([z.number(), z.number(), z.number()]),
  distance: z.number(),
  yaw: z.number(),
  pitch: z.number(),
  fovY: z.number(),
  panX: z.number(),
  panY: z.number(),
  roll: z.number().optional(),
})
export type CameraJson = z.infer<typeof CameraJson>
const Bookmark = z.object({ id: z.string(), name: z.string(), camera: CameraJson, created_at: z.number() })
export type Bookmark = z.infer<typeof Bookmark>

export async function listBookmarks(view: string): Promise<Bookmark[]> {
  const r = await call(
    z.object({ bookmarks: z.array(Bookmark) }),
    `/api/camera/bookmarks?view=${encodeURIComponent(view)}`,
  )
  return r.bookmarks
}

export async function saveBookmark(view: string, name: string, camera: CameraJson): Promise<string> {
  const r = await call(z.object({ id: z.string() }), '/api/camera/bookmarks', {
    method: 'POST',
    headers: headers(true),
    body: JSON.stringify({ view, name, camera }),
  })
  return r.id
}

export async function deleteBookmark(id: string): Promise<void> {
  await call(z.object({ deleted: z.boolean() }), `/api/camera/bookmarks/${encodeURIComponent(id)}`, {
    method: 'DELETE',
    headers: headers(false),
  })
}

// ---------- group → anatomical region (spec 16, test 13) ----------
export async function getAssignments(): Promise<Record<string, string>> {
  const r = await call(
    z.object({
      assignments: z.array(z.object({ group_kind: z.string(), group_id: z.string(), region: z.string() })),
    }),
    '/api/anatomy/assignment',
  )
  return Object.fromEntries(r.assignments.map((a) => [`${a.group_kind}:${a.group_id}`, a.region]))
}

export async function saveAssignments(items: [string, string, string][]): Promise<void> {
  await call(z.object({ changed: z.number() }), '/api/anatomy/assignment', {
    method: 'POST',
    headers: headers(true),
    body: JSON.stringify({ items }),
  })
}

// ---------- Ledger screen (08 §5.12) ----------
export const LedgerDay = z.object({
  day: z.string(),
  status: z.string(),
  seal: z.enum(['open', 'sealed', 'pending', 'stamped']),
  first_seq: z.number(),
  last_seq: z.number(),
  entries: z.number(),
  matching: z.number(),
  fingerprint: z.string().nullable(),
  sealed_at: z.number().nullable(),
  stamped_at: z.number().nullable(),
  services: z.array(z.string()),
  verify: z.string().nullable(),
})
export type LedgerDay = z.infer<typeof LedgerDay>

export const LedgerDays = z.object({
  total: z.number(),
  matching: z.number(),
  has_content: z.boolean(),
  last_verify: z
    .object({
      result: z.string().nullable(),
      at: z.number().nullable(),
      first_bad_seq: z.number().nullable(),
      broken_seqs: z.array(z.number()),
    })
    .nullable(),
  days: z.array(LedgerDay),
})
export type LedgerDays = z.infer<typeof LedgerDays>

export const LedgerEntry = z.object({
  seq: z.number(),
  entry_id: z.string(),
  op: z.string(),
  refers_to: z.number().nullable(),
  author: z.enum(['human', 'machine', 'quoted', 'system']),
  client: z.string().nullable(),
  sealed_at: z.number(),
  claimed_at: z.number().nullable(),
  verified: z.boolean(),
  hash: z.string(),
  object: z.string(),
  record_id: z.string().nullable(),
  forgotten: z.boolean(),
  hidden: z.string().nullable(),
  reason: z.string().nullable(),
  content: z.string().nullable(),
})
export type LedgerEntry = z.infer<typeof LedgerEntry>

export const VerifyOutcome = z.object({
  result: z.string(),
  exit_code: z.number(),
  report: z.object({
    started_at: z.number(),
    finished_at: z.number(),
    entries_checked: z.number(),
    blocks_checked: z.number(),
    first_bad_seq: z.number().nullable(),
    days: z.array(
      z.object({ day: z.string(), status: z.string(), entries: z.number(), block_status: z.string() }),
    ),
    findings: z.array(
      z.object({
        check: z.string(),
        severity: z.string(),
        seq: z.number().optional(),
        day: z.string().optional(),
        message: z.string(),
      }),
    ),
    triggers_restored: z.boolean(),
  }),
})
export type VerifyOutcome = z.infer<typeof VerifyOutcome>

export interface LedgerFilter {
  author: string
  op: string
}

function filterQuery(f: LedgerFilter): string {
  return `author=${encodeURIComponent(f.author)}&op=${encodeURIComponent(f.op)}`
}

/** Day blocks with seal state and the count of entries that pass the filter. */
export function ledgerDays(f: LedgerFilter): Promise<LedgerDays> {
  return call(LedgerDays, `/api/ledger/days?${filterQuery(f)}`, { headers: headers(false) })
}

/** One page of the entries of a day block, newest first. */
export async function ledgerDayEntries(
  day: string,
  f: LedgerFilter,
  offset: number,
  limit: number,
): Promise<LedgerEntry[]> {
  const r = await call(
    z.object({ entries: z.array(LedgerEntry) }),
    `/api/ledger/days/${encodeURIComponent(day)}?${filterQuery(f)}&offset=${String(offset)}&limit=${String(limit)}`,
    { headers: headers(false) },
  )
  return r.entries
}

/** Verify ledger (06 §3): checks the whole chain and every block, stores the result. */
export function verifyLedger(): Promise<VerifyOutcome> {
  return call(VerifyOutcome, '/api/verify', { method: 'POST', headers: headers(true), body: '{}' })
}

// --- generic helpers for pages with their own schemas (hub) ---

/** GET a JSON answer checked against `schema`. */
export function getJson<T>(schema: z.ZodType<T>, path: string): Promise<T> {
  return call(schema, path, { headers: headers(false) })
}

/** Send a JSON body (POST unless said otherwise) and check the answer against `schema`. */
export function sendJson<T>(schema: z.ZodType<T>, path: string, body: unknown, method = 'POST'): Promise<T> {
  return call(schema, path, { method, headers: headers(true), body: JSON.stringify(body) })
}

const ShellAnswer = z.object({ status: z.number(), body: z.unknown() })

/** The request once more through the app's shell, which asks for Touch ID and sends it as the signed
 *  app (D-069, `confirmed_call` in app/src-tauri/src/la_key.rs). The page's token cannot do these. */
async function viaShell<T>(schema: z.ZodType<T>, method: string, path: string, body: unknown): Promise<T> {
  const shell = window.__TAURI_INTERNALS__
  if (shell === undefined) {
    throw new ApiError('NEEDS_CONFIRMATION', 'This needs your Touch ID in the CORTEX app.', true)
  }
  const r = ShellAnswer.parse(await shell.invoke('confirmed_call_command', { method, path, body }))
  if (r.status >= 200 && r.status < 300) return schema.parse(r.body)
  const e = ErrorBody.safeParse(r.body)
  const code = e.success ? e.data.error.code : 'INTERNAL'
  const text = e.success && e.data.error.message !== '' ? e.data.error.message : null
  throw new ApiError(
    code,
    text ?? (code === 'CANCELLED' ? 'Touch ID was cancelled.' : `HTTP ${String(r.status)}`),
  )
}

/** Like [`sendJson`]; when the service answers that the person must confirm it with Touch ID (a way
 *  out of this Mac, opening a space to more agents, a new agent token, an export), the app's shell
 *  asks for Touch ID and sends it again. Everything else goes out and comes back as with `sendJson`. */
export async function sendConfirmed<T>(
  schema: z.ZodType<T>,
  path: string,
  body: unknown,
  method = 'POST',
): Promise<T> {
  try {
    return await sendJson(schema, path, body, method)
  } catch (e) {
    if (!(e instanceof ApiError) || !e.touchId) throw e
    return viaShell(schema, method, path, body)
  }
}

/** [`sendConfirmed`] for a GET (Copy Config makes a new agent token). */
export async function getConfirmed<T>(schema: z.ZodType<T>, path: string): Promise<T> {
  try {
    return await getJson(schema, path)
  } catch (e) {
    if (!(e instanceof ApiError) || !e.touchId) throw e
    return viaShell(schema, 'GET', path, null)
  }
}

/** Read routes of the ANSWERS views Seals, Strata and Directions (`/api/answers/…`,
 *  crates/cortex/src/answers_b_api.rs); the shape is checked by the caller (canvas/answers/store.ts). */
export async function answersData(name: 'seals' | 'directions'): Promise<unknown> {
  return call(z.unknown(), `/api/answers/${name}`)
}
