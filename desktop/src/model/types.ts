/** Domain types shared by the desktop model, store and UI. */

export type ConnectionStatus = "connecting" | "ready" | "error";

export type ConnectionState = {
  status: ConnectionStatus;
  error: string;
  home: string;
};

export type SessionMeta = {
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
};

export type WireJob = {
  id: number;
  command: string;
  state: string;
  lifetime?: string;
  exit_code?: number | null;
  pid?: number;
  elapsed_s?: number;
  finished_at_ms?: number | null;
  output_path?: string;
};

export type EditFile = {
  path: string;
  status: string;
  added: number;
  removed: number;
  diff: string;
};

export type ToolTable = {
  columns: string[];
  rows: (string | number | boolean | null)[][];
};

export type ToolStatus = "queued" | "running" | "success" | "error" | "cancelled";

export type ToolRow = {
  kind: "tool";
  id: string;
  callId: string;
  tool: string;
  action: string;
  description: string;
  code: string;
  editing: string[];
  status: ToolStatus;
  durationMs?: number;
  exitCode?: number;
  outputPreview?: string;
  outputPath?: string;
  conflict?: boolean;
  table?: ToolTable;
  edits: EditFile[];
};

export type UiRow =
  | { kind: "user"; id: string; text: string; local?: boolean }
  | { kind: "assistant"; id: string; text: string; streaming?: boolean }
  | { kind: "reasoning"; id: string; text: string; streaming?: boolean }
  | { kind: "error"; id: string; message: string }
  | { kind: "notice"; id: string; message: string }
  | { kind: "queued"; id: string; text: string }
  | ToolRow;

export type ModelOption = {
  value: string;
  label: string;
  description?: string;
  contextWindow?: number | null;
  reasoningEfforts?: string[] | null;
};

export type SessionHistory = {
  transcript_items?: unknown[];
  edits?: Record<string, unknown[]>;
  metrics?: Record<string, unknown>[];
  thinking?: Record<string, unknown>[];
};

export type SessionSnapshot = {
  session_id: string;
  title: string;
  cwd: string;
  tool: string;
  model: string | null;
  effort: string | null;
  name?: string | null;
  role?: string | null;
  context_window_override?: number | null;
  archived?: boolean;
  tools?: string[];
  running: boolean;
  jobs_running: WireJob[];
  peer_alerts: string[];
  history?: SessionHistory | null;
};

export type EventEnvelope = {
  seq: number;
  session_id: string;
  timestamp_ms: number;
  event: Record<string, any>;
};

export type AttachResponse = {
  session_id: string;
  snapshot: SessionSnapshot;
  cursor: number;
  replayed: EventEnvelope[];
  truncated: boolean;
  writer?: boolean;
  writer_client?: string | null;
};

/** Pure session view state: history + live event projection. */
export type SessionState = {
  sessionId: string | null;
  title: string;
  cwd: string;
  tool: string;
  model: string;
  effort: string | null;
  running: boolean;
  streaming: boolean;
  rows: UiRow[];
  edits: EditFile[];
  jobs: WireJob[];
  peerAlerts: string[];
  contextTokens?: number;
  contextWindow?: number;
  contextPercent?: number;
  costUsd?: number;
  lastSeq: number;
  nextRowId: number;
};
