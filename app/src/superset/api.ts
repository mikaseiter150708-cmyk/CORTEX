// The phase-8 superset routes (docs/api/superset.md): Canvas board (02 §3), Collections & types
// (02 §4) and the Outliner (02 §5). Every answer is checked against its shape here; nothing of the
// record is asked for before the sign-in (the stores wait for `whenRecordOpen`).
import { z } from 'zod'
import { getJson, sendJson } from '../lib/api'

const enc = encodeURIComponent
const Any = z.unknown()

// ---------------------------------------------------------------- shared

export const ObjectRef = z.object({ type: z.string(), id: z.string() })
export type ObjectRef = z.infer<typeof ObjectRef>

export const Live = z.object({
  type: z.string(),
  id: z.string(),
  title: z.string(),
  excerpt: z.string(),
  at: z.number().nullable(),
  author: z.string().nullable(),
  verified: z.boolean(),
  tombstone: z.string().nullable(),
  version: z.number(),
})
export type Live = z.infer<typeof Live>

// ---------------------------------------------------------------- canvas board

export const BoardInfo = z.object({
  id: z.string(),
  name: z.string(),
  file: z.string(),
  cards: z.number(),
  created_by: z.string(),
  updated_at: z.number(),
})
export type BoardInfo = z.infer<typeof BoardInfo>

export const Card = z.object({
  id: z.string(),
  kind: z.string(),
  x: z.number(),
  y: z.number(),
  width: z.number(),
  height: z.number(),
  label: z.string(),
  ref: ObjectRef.nullable(),
  live: Live.nullable(),
  created_by: z.string(),
  fill: z.string().nullable(),
  color: z.string().nullable(),
})
export type Card = z.infer<typeof Card>

export const Arrow = z.object({
  id: z.string(),
  from: z.string(),
  to: z.string(),
  from_side: z.string().nullable(),
  to_side: z.string().nullable(),
  label: z.string().nullable(),
  link_id: z.string().nullable(),
  rel: z.string().nullable(),
  created_by: z.string(),
})
export type Arrow = z.infer<typeof Arrow>

export const Damage = z.object({
  line: z.number(),
  column: z.number(),
  message: z.string(),
  text: z.string(),
})

export const Board = z.object({
  info: BoardInfo,
  hash: z.string(),
  cards: z.array(Card),
  arrows: z.array(Arrow),
  doc: z.record(z.string(), z.unknown()).nullable(),
  damage: Damage.nullable(),
  problems: z.array(z.string()),
  banner: z
    .object({ fill_id: z.string(), cards: z.number(), groups: z.number(), text: z.string() })
    .nullable(),
})
export type Board = z.infer<typeof Board>

export const Ghost = z.object({
  key: z.string(),
  ref: ObjectRef,
  live: Live,
  x: z.number(),
  y: z.number(),
  width: z.number(),
  height: z.number(),
  group: z.string(),
})
export type Ghost = z.infer<typeof Ghost>

export const Proposal = z.object({
  fill_id: z.string(),
  question: z.string(),
  found: z.number(),
  cards: z.array(Ghost),
  groups: z.array(
    z.object({
      key: z.string(),
      label: z.string(),
      x: z.number(),
      y: z.number(),
      width: z.number(),
      height: z.number(),
    }),
  ),
  arrows: z.array(z.object({ key: z.string(), from: z.string(), to: z.string(), rel: z.string() })),
  text: z.string(),
  model: z.object({
    would_send: z.number(),
    held_back: z.number(),
    wired: z.boolean(),
    // how the fill was made (D-081): the model named the phases, or the rules laid it out
    made: z.object({ by: z.string(), model: z.string().optional(), note: z.string() }).optional(),
  }),
})
export type Proposal = z.infer<typeof Proposal>

export const ARROW_RELS = [
  'relates_to',
  'mentions',
  'contradicts',
  'caused',
  'fixed_by',
  'part_of',
  'supersedes',
] as const

export const canvasApi = {
  list: () => getJson(z.object({ boards: z.array(BoardInfo) }), '/api/canvas'),
  create: (name: string) => sendJson(z.object({ board: BoardInfo }), '/api/canvas', { name }),
  open: (id: string) => getJson(z.object({ board: Board }), `/api/canvas/${enc(id)}`),
  hash: (id: string) => getJson(z.object({ hash: z.string() }), `/api/canvas/${enc(id)}/hash`),
  layout: (id: string, doc: unknown, base: string) =>
    sendJson(
      z.object({ hash: z.string(), conflict: z.string().nullable(), inbox: z.string().nullable() }),
      `/api/canvas/${enc(id)}/layout`,
      { doc, base },
      'PUT',
    ),
  add: (id: string, body: { refs?: ObjectRef[]; text?: string; url?: string; x?: number; y?: number }) =>
    sendJson(z.object({ cards: z.array(z.string()) }), `/api/canvas/${enc(id)}/cards`, body),
  remove: (id: string, keys: string[]) =>
    sendJson(z.object({ removed: z.number() }), `/api/canvas/${enc(id)}/cards`, { keys }, 'DELETE'),
  edit: (id: string, key: string, text: string) =>
    sendJson(Any, `/api/canvas/${enc(id)}/cards/${enc(key)}`, { text }, 'PUT'),
  group: (id: string, keys: string[], label: string) =>
    sendJson(z.object({ group: z.string() }), `/api/canvas/${enc(id)}/groups`, { keys, label }),
  arrow: (id: string, from: string, to: string, fromSide?: string, toSide?: string) =>
    sendJson(z.object({ arrow: Arrow, toast: z.string() }), `/api/canvas/${enc(id)}/arrows`, {
      from,
      to,
      from_side: fromSide,
      to_side: toSide,
    }),
  rel: (id: string, edge: string, rel: string) =>
    sendJson(z.object({ arrow: Arrow }), `/api/canvas/${enc(id)}/arrows/${enc(edge)}`, { rel }, 'PATCH'),
  unarrow: (id: string, edge: string, everywhere: boolean) =>
    sendJson(
      z.object({ removed: z.number() }),
      `/api/canvas/${enc(id)}/arrows/${enc(edge)}${everywhere ? '?everywhere=true' : ''}`,
      {},
      'DELETE',
    ),
  arrange: (id: string, by: string) =>
    sendJson(z.object({ doc: z.unknown() }), `/api/canvas/${enc(id)}/arrange`, { by }),
  fill: (id: string, question: string) =>
    sendJson(z.object({ proposal: Proposal }), `/api/canvas/${enc(id)}/fill`, { question }),
  keep: (id: string, fill: string, keys: string[] | null) =>
    sendJson(
      z.object({ kept: z.number(), groups: z.number(), arrows: z.number(), text: z.string() }),
      `/api/canvas/${enc(id)}/fill/${enc(fill)}/keep`,
      { keys },
    ),
  discard: (id: string, fill: string) =>
    sendJson(Any, `/api/canvas/${enc(id)}/fill/${enc(fill)}/discard`, {}),
  undo: (id: string, fill: string) =>
    sendJson(z.object({ removed: z.number() }), `/api/canvas/${enc(id)}/fill/${enc(fill)}/undo`, {}),
}

// ---------------------------------------------------------------- types and collections

export const Field = z.object({
  id: z.string(),
  type_key: z.string(),
  key: z.string(),
  label: z.string(),
  field_type: z.string(),
  options: z.unknown(),
  choices: z.array(z.string()),
  ref_type: z.string().nullable(),
  multiple: z.boolean(),
  max: z.number(),
  storage: z.string(),
  sort: z.number(),
  required: z.boolean(),
  sensitive: z.boolean(),
  ai_fill: z.boolean(),
  builtin: z.boolean(),
})
export type Field = z.infer<typeof Field>

export const TypeInfo = z.object({
  key: z.string(),
  label: z.string(),
  plural: z.string(),
  mark: z.string(),
  color: z.string(),
  standard: z.boolean(),
  builtin: z.boolean(),
  count: z.number(),
  template: z.unknown(),
  fields: z.array(Field),
})
export type TypeInfo = z.infer<typeof TypeInfo>

export const Evidence = z.object({ record_id: z.string(), quote: z.string(), at: z.number() })

export const Ghost2 = z.object({
  id: z.string(),
  value: z.unknown(),
  display: z.string(),
  confidence: z.number().nullable(),
  evidence: z.array(Evidence),
})

export const Cell = z.object({
  field: z.string(),
  value: z.unknown(),
  display: z.string(),
  source: z.string(),
  confidence: z.number().nullable(),
  value_id: z.string().nullable(),
  valid_from: z.number().nullable(),
  has_history: z.boolean(),
  ghost: Ghost2.nullable(),
})
export type Cell = z.infer<typeof Cell>

export const Row = z.object({
  id: z.string(),
  name: z.string(),
  type: z.string(),
  cells: z.record(z.string(), Cell),
  first_seen: z.number().nullable(),
  last_seen: z.number().nullable(),
  mentions: z.number(),
  tags: z.array(z.string()),
  cover: z.string().nullable(),
})
export type Row = z.infer<typeof Row>

export const Answer = z.object({
  types: z.array(TypeInfo),
  columns: z.array(Field),
  rows: z.array(Row),
  total: z.number(),
  groups: z.array(z.object({ key: z.string(), count: z.number() })),
  suggestions: z.number(),
  view_hint: z.string(),
})
export type Answer = z.infer<typeof Answer>

export const History = z.array(
  z.object({
    id: z.string(),
    value: z.unknown(),
    display: z.string(),
    source: z.string(),
    status: z.string(),
    confidence: z.number().nullable(),
    valid_from: z.number().nullable(),
    valid_to: z.number().nullable(),
    recorded_at: z.number(),
    record_id: z.string().nullable(),
    current: z.boolean(),
    evidence: z.array(Evidence),
  }),
)
export type History = z.infer<typeof History>

export const Saved = z.object({
  id: z.string(),
  name: z.string(),
  query: z.object({ q: z.string().optional(), sort: z.array(z.string()).optional() }).loose(),
  view: z.string(),
  view_config: z.record(z.string(), z.unknown()),
  updated_at: z.number(),
})
export type Saved = z.infer<typeof Saved>

export interface QueryIn {
  q: string
  sort?: string[]
  group?: string | null
  limit?: number
  offset?: number
}

export const collectionsApi = {
  types: () => getJson(z.object({ types: z.array(TypeInfo) }), '/api/types'),
  query: (q: QueryIn) => sendJson(Answer, '/api/collections/query', q),
  set: (entity: string, field: string, value: unknown) =>
    sendJson(
      z.object({ changed: z.boolean(), ledger_seq: z.number().nullable() }).loose(),
      `/api/entities/${enc(entity)}/fields/${enc(field)}`,
      { value },
      'PUT',
    ),
  history: (entity: string, field: string) =>
    getJson(z.object({ history: History }), `/api/entities/${enc(entity)}/fields/${enc(field)}`),
  accept: (valueId: string) => sendJson(Any, `/api/values/${enc(valueId)}/accept`, {}),
  reject: (valueId: string) => sendJson(Any, `/api/values/${enc(valueId)}/reject`, {}),
  create: (type: string, name: string) =>
    sendJson(z.object({ entity: z.object({ id: z.string() }).loose() }), '/api/entities', { type, name }),
  fill: (type: string) =>
    sendJson(
      z.object({ entities: z.number(), proposed: z.number(), set: z.number(), asked: z.number() }).loose(),
      '/api/collections/fill',
      { type },
    ),
  saved: () => getJson(z.object({ collections: z.array(Saved) }), '/api/collections'),
  save: (name: string, q: QueryIn, view: string, viewConfig: Record<string, unknown>) =>
    sendJson(z.object({ collection: Saved }), '/api/collections', {
      name,
      query: q,
      view,
      view_config: viewConfig,
    }),
  exportAs: (q: QueryIn, format: 'csv' | 'md' | 'json') =>
    sendJson(z.object({ text: z.string() }), '/api/collections/export', { ...q, format }),
}

// ---------------------------------------------------------------- outliner

export const Block = z.object({
  id: z.string(),
  parent_id: z.string().nullable(),
  sort: z.number(),
  depth: z.number(),
  text: z.string(),
  record_id: z.string().nullable(),
  seq: z.number().nullable(),
  version: z.number(),
  verified: z.boolean(),
  collapsed: z.boolean(),
  has_children: z.boolean(),
  referenced_by: z.number(),
  edited_at: z.number().nullable(),
})
export type Block = z.infer<typeof Block>

export const Outline = z.object({
  note_id: z.string(),
  title: z.string(),
  mode: z.string(),
  version: z.number(),
  blocks: z.array(Block),
})
export type Outline = z.infer<typeof Outline>

export const BlockView = z.object({
  id: z.string(),
  note_id: z.string(),
  note_title: z.string(),
  text: z.string(),
  version: z.number(),
  current_version: z.number(),
  edited: z.string().nullable(),
  versions: z.array(
    z.object({
      version: z.number(),
      record_id: z.string(),
      seq: z.number().nullable(),
      at: z.number(),
      text: z.string(),
      author: z.string(),
    }),
  ),
  referenced_by: z.number(),
  missing: z.boolean(),
})
export type BlockView = z.infer<typeof BlockView>

export const Committed = z.object({
  block_id: z.string(),
  changed: z.boolean(),
  record_id: z.string().nullable(),
  seq: z.number().nullable(),
  version: z.number(),
})
export type Committed = z.infer<typeof Committed>

const O = z.object({ outline: Outline })

export const outlineApi = {
  load: (note: string) => getJson(O, `/api/outline/${enc(note)}`),
  mode: (note: string, mode: 'document' | 'outline') =>
    sendJson(O, `/api/outline/${enc(note)}/mode`, { mode }),
  insert: (note: string, after: string | null, parent: string | null) =>
    sendJson(z.object({ block: z.unknown(), committed: z.unknown() }), `/api/outline/${enc(note)}/blocks`, {
      after,
      parent_id: parent,
    }),
  commit: (block: string, text: string) => sendJson(Committed, `/api/blocks/${enc(block)}`, { text }, 'PUT'),
  move: (block: string, op: 'indent' | 'outdent' | 'up' | 'down') =>
    sendJson(O, `/api/blocks/${enc(block)}/move`, { op }),
  collapse: (block: string, collapsed: boolean) =>
    sendJson(Any, `/api/blocks/${enc(block)}/collapse`, { collapsed }),
  remove: (block: string) => sendJson(O, `/api/blocks/${enc(block)}`, {}, 'DELETE'),
  get: (block: string, version?: number) =>
    getJson(
      z.object({ block: BlockView }),
      `/api/blocks/${enc(block)}${version === undefined ? '' : `?version=${String(version)}`}`,
    ),
  search: (q: string) =>
    getJson(
      z.object({
        blocks: z.array(
          z.object({ id: z.string(), text: z.string(), note_title: z.string(), note_id: z.string() }),
        ),
      }),
      `/api/blocks/search?q=${enc(q)}`,
    ),
}
