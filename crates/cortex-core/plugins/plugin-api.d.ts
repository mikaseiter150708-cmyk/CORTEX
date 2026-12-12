// `@cortex/plugin-api` v1 — the plugin interface of spec 02 §10.4, word for word. Phase-8 limits
// (D-079): `ai.complete` answers CX-PLUGIN-008, `memory.recall` and `graph.neighbors` CX-PLUGIN-004,
// `ui.confirm` resolves false outside the app, `events.on` registers but no event is delivered yet.
declare module "@cortex/plugin-api" {
  // @cortex/plugin-api — version 1
  export interface PluginContext {
    readonly manifest: PluginManifest;
    readonly api: CortexAPI;
    readonly storage: PluginStorage;          // private key-value store, max 10 MB
    readonly log: PluginLogger;
  }
  
  export interface PluginModule {
    activate(ctx: PluginContext): void | Promise<void>;
    deactivate?(): void | Promise<void>;
  }
  
  export interface PluginManifest {
    id: string; name: string; version: string; apiVersion: "1";
    author?: string; description?: string; main: string;
    permissions: Permission[]; network: string[]; spaces: string[];
    minCortexVersion?: string;
  }
  
  export type Permission =
    | "read:records" | "read:notes" | "read:memory" | "read:graph"
    | "write:records" | "write:notes" | "write:fields"
    | "commands" | "views" | "importer" | "mcp" | "schedule" | "ai" | "network";
  
  export type Speaker = "user" | "assistant" | "machine" | "other";
  export type Author = "human" | "machine" | "quoted" | "system";
  export type RecordKind = "question" | "answer" | "code" | "error" | "decision" | "idea"
    | "fact" | "plan" | "correction" | "praise" | "file" | "log";
  export type SealState = "verified" | "unverified" | "open";
  
  export interface CortexRecord {
    id: string; conversationId: string | null; sourceId: string;
    speaker: Speaker; author: Author; kind: RecordKind; text: string;
    createdAt: string; claimedAt: string | null; sealedAt: string; seal: SealState;
    spaceId: string | null; projectId: string | null;
  }
  
  export interface CortexNote {
    id: string; title: string; slug: string; bodyMd: string;
    spaceId: string | null; projectId: string | null;
    createdAt: string; updatedAt: string; createdBy: "ai" | "user"; filePath: string | null;
  }
  
  export interface Lesson { id: string; title: string; rule: string; appliesWhen: string;
    neverWhen: string; severity: "low" | "med" | "high" | "critical"; status: "active" | "archived"; }
  export interface Decision { id: string; title: string; decision: string; reasoning: string; decidedAt: string; }
  export interface Direction { id: string; statement: string; kind: "hypothesis" | "idea" | "question" | "plan";
    status: "open" | "tested" | "held" | "failed" | "dropped"; createdAt: string; }
  export interface DeadEnd { id: string; statement: string; reason: string; createdAt: string; }
  export interface Entity { id: string; type: string; name: string; aliases: string[]; summary: string | null; }
  export interface Fact { id: string; subjectId: string; predicate: string; objectText: string | null;
    objectId: string | null; validFrom: string | null; validTo: string | null; confidence: number;
    status: "active" | "superseded" | "disputed" | "retracted"; }
  
  export interface SearchFilters { spaceIds?: string[]; projectIds?: string[]; speakers?: Speaker[];
    kinds?: RecordKind[]; from?: string; to?: string; authors?: Author[]; }
  export interface SearchHit { ref: { type: "record" | "note"; id: string }; score: number; snippet: string; }
  export interface Page<T> { items: T[]; nextCursor: string | null; }
  
  export interface CortexAPI {
    readonly version: "1";
    records: {
      get(id: string): Promise<CortexRecord | null>;                                   // read:records
      search(query: string, filters?: SearchFilters, limit?: number): Promise<SearchHit[]>;
      list(filters: SearchFilters, cursor?: string): Promise<Page<CortexRecord>>;
      add(input: { text: string; kind?: RecordKind; spaceId?: string; projectId?: string;
                   meta?: Record<string, string | number | boolean> }): Promise<CortexRecord>; // write:records
    };
    notes: {
      get(idOrTitle: string): Promise<CortexNote | null>;                              // read:notes
      list(filter?: { spaceId?: string; projectId?: string }, cursor?: string): Promise<Page<CortexNote>>;
      create(input: { title: string; bodyMd: string; spaceId?: string }): Promise<CortexNote>; // write:notes
      update(id: string, bodyMd: string): Promise<CortexNote>;  // creates amend; refused if note is user-owned
    };
    memory: {                                                                          // read:memory
      lessons(task?: string): Promise<Lesson[]>;
      decisions(projectId?: string): Promise<Decision[]>;
      directions(status?: Direction["status"]): Promise<Direction[]>;
      deadEnds(topic?: string): Promise<DeadEnd[]>;
      recall(query: string, budgetTokens?: number): Promise<{ text: string; sources: string[] }>;
    };
    graph: {                                                                           // read:graph
      entity(id: string): Promise<Entity | null>;
      facts(entityId: string, asOf?: string): Promise<Fact[]>;
      neighbors(id: string, depth?: 1 | 2): Promise<{ nodes: Entity[]; links: { from: string; to: string; rel: string }[] }>;
    };
    fields: {
      suggest(entityId: string, fieldKey: string, value: unknown, sources: string[]): Promise<void>; // write:fields
    };
    commands: {
      register(cmd: { id: string; title: string; run: (args: { selection: string[] }) => Promise<void> }): Disposable; // commands
    };
    views: {
      register(view: { id: string; title: string; html: string }): Disposable;        // views: rendered in sandboxed iframe
    };
    importers: {
      register(imp: { id: string; title: string; extensions: string[];
        parse: (file: { name: string; bytes: Uint8Array }) => Promise<ImportedConversation[]> }): Disposable; // importer
    };
    mcp: {
      registerTool(tool: { name: string; description: string; inputSchema: object;
        handler: (input: unknown) => Promise<unknown> }): Disposable;                // mcp; name is prefixed "plugin_<id>_"
    };
    schedule: {
      every(minutes: number, task: () => Promise<void>): Disposable;                  // schedule, minutes >= 15
    };
    ai: {
      complete(input: { system?: string; prompt: string; maxTokens: number;
        jsonSchema?: object }): Promise<{ text: string; tokensIn: number; tokensOut: number }>; // ai
    };
    net: {
      fetch(url: string, init?: { method?: "GET" | "POST"; headers?: Record<string, string>;
        body?: string }): Promise<{ status: number; headers: Record<string, string>; body: string }>; // network
    };
    ui: {
      notify(message: string): void;              // status line, max 120 chars, no permission needed
      confirm(message: string): Promise<boolean>; // modal-free inline confirm in the banner
    };
    events: {
      on(event: "record.added" | "note.updated" | "lesson.created" | "block.sealed",
         handler: (payload: { id: string }) => void): Disposable;                    // needs matching read permission
    };
  }
  
  export interface ImportedConversation {
    externalId: string; title: string; startedAt: string | null;
    messages: { speaker: Speaker; text: string; createdAt: string | null; author?: "machine" | "quoted" }[];
  }
  export interface PluginStorage { get(key: string): Promise<unknown>; set(key: string, value: unknown): Promise<void>;
    delete(key: string): Promise<void>; keys(): Promise<string[]>; }
  export interface PluginLogger { info(msg: string, fields?: Record<string, unknown>): void;
    warn(msg: string, fields?: Record<string, unknown>): void; error(msg: string, fields?: Record<string, unknown>): void; }
  export interface Disposable { dispose(): void; }
  
  export class CortexPluginError extends Error {
    constructor(code: string, message: string);
    readonly code: string;
  }
}
