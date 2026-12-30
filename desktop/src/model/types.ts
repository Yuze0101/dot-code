/** Domain and wire types shared by the desktop model, store and UI. */

export type ConnectionStatus = "connecting" | "ready" | "error";

export interface ConnectionState {
  status: ConnectionStatus;
  error: string;
  home: string;
}

export interface Usage {
  input_tokens: number;
  output_tokens: number;
  cached_tokens: number;
}

export interface ModelInfo {
  id: string;
  display_name?: string | null;
  provider?: string | null;
  context_window?: number | null;
  reasoning_efforts?: string[] | null;
}

export interface WireJob {
  id: number;
  command: string;
  state: string;
  lifetime?: string;
  exit_code?: number | null;
  pid?: number;
  elapsed_s?: number;
  finished_at_ms?: number | null;
  output_path?: string;
}

export interface JobOutput {
  text: string;
  truncated: boolean;
}

export interface ContextItem {
  index: number;
  type: string;
  role?: string;
  text: string;
  name?: string;
  callId?: string;
  images: number;
  tokens: number;
}

export interface ContextSnapshot {
  items: ContextItem[];
  tokens: number;
}

export interface WorkspaceFileNode {
  path: string;
  name: string;
  dir: boolean;
  truncated?: boolean;
}

export interface WorkspaceFiles {
  cwd: string;
  entries: WorkspaceFileNode[];
  truncated: boolean;
  /** Maximum directory depth included in this listing. */
  depth: number;
}

export interface WorkspaceFileContent {
  path: string;
  text: string;
  truncated: boolean;
}

export interface PeerMessage {
  id: string;
  from: string;
  from_name?: string;
  to: string;
  text: string;
  timestamp_ms?: number;
}

export interface StatsSummary {
  turns?: number;
  completed?: number;
  cancelled?: number;
  errors?: number;
  duration_ms?: number;
  avg_turn_ms?: number;
  model_requests?: number;
  tool_calls?: number;
  input_tokens?: number;
  output_tokens?: number;
  cached_tokens?: number;
  cost_usd?: number;
  cache_hit_rate?: number;
  output_tokens_per_sec?: number;
  edited_files?: number;
  lines_added?: number;
  lines_removed?: number;
  priced_turns?: number;
}

export interface RestoredUsage {
  contextTokens: number;
  contextWindow: number | null;
  inputTokens: number;
  outputTokens: number;
  cachedTokens: number;
  costUsd: number | null;
}

/** A workspace folder added to the sidebar as a project. */
export interface Project {
  id: string;
  name: string;
  path: string;
  created_at_ms?: number;
}

export interface SessionMeta {
  id: string;
  title: string;
  cwd: string;
  name?: string | null;
  role?: string | null;
  created_at_ms?: number;
  updated_at_ms?: number;
  tool?: string;
  model?: string | null;
  reasoning_effort?: string | null;
  context_window_override?: number | null;
  turns?: number;
  calls?: number;
  archived?: boolean;
  title_auto?: boolean;
  running?: boolean;
}

export type ToolStatus = "running" | "success" | "error";

export interface EditFile {
  path: string;
  status: string;
  added: number;
  removed: number;
  diff: string;
}

export interface ToolTable {
  columns: string[];
  rows: string[][];
}

export interface ToolRow {
  kind: "tool";
  id: string;
  callId: string;
  tool: string;
  action: string;
  description: string;
  code: string;
  status: ToolStatus;
  durationMs?: number;
  exitCode?: number;
  outputPreview?: string;
  conflict?: boolean;
  table?: ToolTable;
  edits: EditFile[];
}

export type Row =
  | { kind: "user"; id: string; text: string; local?: boolean; timestampMs?: number }
  | { kind: "peer"; id: string; from: string; text: string; timestampMs?: number }
  | { kind: "assistant"; id: string; text: string; streaming?: boolean; timestampMs?: number }
  | { kind: "reasoning"; id: string; text: string; streaming?: boolean }
  | { kind: "notice"; id: string; message: string }
  | { kind: "error"; id: string; message: string }
  | { kind: "queued"; id: string; text: string }
  | ToolRow;

export interface TurnMetric {
  started_at_ms?: number;
  finished_at_ms?: number;
  duration_ms?: number;
  status?: string;
  turn?: number;
  tool_calls?: number;
  steps?: number;
}

export interface ThinkingBlockInfo {
  after_calls?: number;
  text?: string;
}

export interface TurnThinkingInfo {
  started_at_ms?: number;
  blocks?: ThinkingBlockInfo[];
}

export interface TurnMeta {
  startedAtMs?: number;
  durationMs?: number;
  status?: string;
  showWorkedHeader?: boolean;
}

export interface SessionHistory {
  transcript_items?: unknown[];
  edits?: Record<string, unknown[]>;
  metrics?: TurnMetric[];
  thinking?: TurnThinkingInfo[];
}

export interface SessionSnapshot {
  session_id: string;
  title: string;
  cwd: string;
  tool?: string;
  model?: string | null;
  effort?: string | null;
  name?: string | null;
  role?: string | null;
  context_window_override?: number | null;
  archived?: boolean;
  tools?: string[];
  running: boolean;
  jobs_running?: WireJob[];
  peer_alerts?: string[];
  history?: SessionHistory | null;
}

export interface EventEnvelope {
  seq: number;
  session_id: string;
  timestamp_ms: number;
  event: Record<string, any>;
}

export interface AttachResponse {
  session_id: string;
  snapshot: SessionSnapshot;
  cursor: number;
  replayed: EventEnvelope[];
  truncated?: boolean;
}

/** Pure session view state: history plus the live event projection. */
export interface SessionState {
  sessionId: string | null;
  title: string;
  cwd: string;
  running: boolean;
  streaming: boolean;
  rows: Row[];
  edits: EditFile[];
  lastSeq: number;
  nextRowId: number;
  model: string | null;
  effort: string | null;
  tool: string;
  tools: string[];
  contextTokens: number;
  contextWindow: number | null;
  costUsd: number | null;
  inputTokens: number;
  outputTokens: number;
  cachedTokens: number;
  jobs: WireJob[];
  peerAlerts: string[];
  /** Peer message ids already projected into rows (avoids duplicates). */
  shownPeerIds: string[];
  /** Per-turn timing/status keyed by the user/peer/queued row that anchors it. */
  turnMeta: Record<string, TurnMeta>;
  /** Anchor row for the current (or most recent) turn segment. */
  currentTurnKey: string | null;
  /** TurnStarted arrived before its user row was projected. */
  pendingTurnStartMs: number | null;
}
