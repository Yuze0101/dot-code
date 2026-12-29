/** Domain and wire types shared by the desktop model, store and UI. */

export type ConnectionStatus = "connecting" | "ready" | "error";

export interface ConnectionState {
  status: ConnectionStatus;
  error: string;
  home: string;
}

export interface SessionMeta {
  id: string;
  title: string;
  cwd: string;
  created_at_ms?: number;
  updated_at_ms?: number;
  archived?: boolean;
  turns?: number;
  calls?: number;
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
  | { kind: "user"; id: string; text: string; local?: boolean }
  | { kind: "assistant"; id: string; text: string; streaming?: boolean }
  | { kind: "reasoning"; id: string; text: string; streaming?: boolean }
  | { kind: "notice"; id: string; message: string }
  | { kind: "error"; id: string; message: string }
  | { kind: "queued"; id: string; text: string }
  | ToolRow;

export interface SessionHistory {
  transcript_items?: unknown[];
  edits?: Record<string, unknown[]>;
}

export interface SessionSnapshot {
  session_id: string;
  title: string;
  cwd: string;
  running: boolean;
  archived?: boolean;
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
}
