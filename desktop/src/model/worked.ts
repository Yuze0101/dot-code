/** Pure projection of flat transcript rows into Codex-style "Worked" turns.
 *
 * Mirrors the TUI model (`src/model/mod.rs`, `src/model/event.rs`):
 * - each user/peer/queued boundary opens a fresh turn;
 * - assistant narration, reasoning and tool activity belong to the turn's work
 *   block, while the last assistant answer stays the final response;
 * - completed turns collapse to "Worked for … · N calls · N files changed",
 *   failed/cancelled turns stay expanded.
 */
import type { Row, ToolRow, TurnMeta } from "./types";

export type ActivityKind = "explore" | "commands" | "edits" | "notebook";

export interface WorkedActivity {
  kind: "activity";
  id: string;
  activityKind: ActivityKind;
  rows: ToolRow[];
}

export interface WorkedNarration {
  kind: "narration";
  id: string;
  text: string;
}

export interface WorkedReasoning {
  kind: "reasoning";
  id: string;
  text: string;
  streaming?: boolean;
}

export type WorkedItem = WorkedNarration | WorkedReasoning | WorkedActivity;

export interface WorkedFinal {
  id: string;
  text: string;
  streaming?: boolean;
}

export interface WorkedTurn {
  kind: "worked";
  id: string;
  anchorId: string;
  running: boolean;
  startedAtMs?: number;
  durationMs: number;
  status?: string;
  failed: boolean;
  collapsed: boolean;
  showWorkedHeader: boolean;
  calls: number;
  failures: number;
  files: number;
  added: number;
  removed: number;
  work: WorkedItem[];
  final?: WorkedFinal;
}

export type ThreadBlock =
  | { kind: "row"; row: Row }
  | WorkedTurn;

export interface GroupOptions {
  running: boolean;
  now?: number;
  /** Previously projected blocks. Unchanged turns, work items and final
   * answers are reused by reference so streaming updates only invalidate the
   * one block that actually changed. */
  previous?: ReadonlyArray<ThreadBlock>;
}

export function activityKind(row: ToolRow): ActivityKind {
  if (row.edits.length > 0) return "edits";
  if (row.action === "stack" || row.action === "pop" || row.action === "help") {
    return "notebook";
  }
  if (row.action === "inspect") return "explore";
  return "commands";
}

function isWorkRow(row: Row): boolean {
  return row.kind === "assistant" || row.kind === "reasoning" || row.kind === "tool";
}

function buildWork(entries: Row[]): WorkedItem[] {
  const work: WorkedItem[] = [];
  for (const row of entries) {
    switch (row.kind) {
      case "assistant":
        if (row.text.trim()) {
          work.push({ kind: "narration", id: row.id, text: row.text });
        }
        break;
      case "reasoning":
        if (row.text.trim()) {
          work.push({
            kind: "reasoning",
            id: row.id,
            text: row.text,
            streaming: row.streaming,
          });
        }
        break;
      case "tool": {
        const kind = activityKind(row);
        const last = work[work.length - 1];
        if (last && last.kind === "activity" && last.activityKind === kind) {
          last.rows.push(row);
        } else {
          work.push({
            kind: "activity",
            id: "activity-" + row.id,
            activityKind: kind,
            rows: [row],
          });
        }
        break;
      }
      default:
        break;
    }
  }
  return work;
}

function collectStats(work: WorkedItem[]): {
  calls: number;
  failures: number;
  files: number;
  added: number;
  removed: number;
} {
  let calls = 0;
  let failures = 0;
  const byPath = new Map<string, { added: number; removed: number }>();
  for (const item of work) {
    if (item.kind !== "activity") continue;
    for (const row of item.rows) {
      calls += 1;
      if (row.status === "error" || row.conflict) failures += 1;
      for (const edit of row.edits) {
        byPath.set(edit.path, { added: edit.added, removed: edit.removed });
      }
    }
  }
  let added = 0;
  let removed = 0;
  for (const edit of byPath.values()) {
    added += edit.added;
    removed += edit.removed;
  }
  return { calls, failures, files: byPath.size, added, removed };
}

function sameToolRows(a: ReadonlyArray<ToolRow>, b: ReadonlyArray<ToolRow>): boolean {
  if (a === b) return true;
  if (a.length !== b.length) return false;
  for (let i = 0; i < a.length; i += 1) {
    if (a[i] !== b[i]) return false;
  }
  return true;
}

/** Reuse unchanged work items so `Each` keeps their component instances and
 * the reasoning/tool panels are not refreshed by unrelated streaming deltas. */
function reuseWork(
  work: WorkedItem[],
  previous: WorkedTurn | undefined,
): WorkedItem[] {
  if (!previous) return work;
  const byId = new Map(previous.work.map((item) => [item.id, item]));
  let allReused = work.length === previous.work.length;
  const next = work.map((item) => {
    const prev = byId.get(item.id);
    if (!prev || prev.kind !== item.kind) {
      allReused = false;
      return item;
    }
    if (item.kind === "reasoning" && prev.kind === "reasoning") {
      if (prev.text === item.text && !!prev.streaming === !!item.streaming) return prev;
    } else if (item.kind === "narration" && prev.kind === "narration") {
      if (prev.text === item.text) return prev;
    } else if (item.kind === "activity" && prev.kind === "activity") {
      if (
        prev.activityKind === item.activityKind &&
        sameToolRows(prev.rows, item.rows)
      ) {
        return prev;
      }
    }
    allReused = false;
    return item;
  });
  return allReused ? previous.work : next;
}

function sameRowContent(a: Row, b: Row): boolean {
  if (a === b) return true;
  if (a.kind !== b.kind || a.id !== b.id) return false;
  switch (a.kind) {
    case "user": {
      const other = b as Extract<Row, { kind: "user" }>;
      return a.text === other.text && !!a.local === !!other.local;
    }
    case "peer": {
      const other = b as Extract<Row, { kind: "peer" }>;
      return a.from === other.from && a.text === other.text;
    }
    case "assistant": {
      const other = b as Extract<Row, { kind: "assistant" }>;
      return a.text === other.text && !!a.streaming === !!other.streaming;
    }
    case "reasoning": {
      const other = b as Extract<Row, { kind: "reasoning" }>;
      return a.text === other.text && !!a.streaming === !!other.streaming;
    }
    case "notice":
      return a.message === (b as Extract<Row, { kind: "notice" }>).message;
    case "error":
      return a.message === (b as Extract<Row, { kind: "error" }>).message;
    case "queued":
      return a.text === (b as Extract<Row, { kind: "queued" }>).text;
    case "tool":
      return false;
  }
}

function sameTurn(a: WorkedTurn, b: WorkedTurn): boolean {
  return (
    a.id === b.id &&
    a.anchorId === b.anchorId &&
    a.running === b.running &&
    a.startedAtMs === b.startedAtMs &&
    // A running turn's elapsed duration is recomputed from its start time by
    // the view; keep the turn identity stable across delta frames.
    (a.running || a.durationMs === b.durationMs) &&
    a.status === b.status &&
    a.failed === b.failed &&
    a.collapsed === b.collapsed &&
    a.showWorkedHeader === b.showWorkedHeader &&
    a.calls === b.calls &&
    a.failures === b.failures &&
    a.files === b.files &&
    a.added === b.added &&
    a.removed === b.removed &&
    a.work === b.work &&
    a.final === b.final
  );
}

export function groupThreadBlocks(
  rows: ReadonlyArray<Row>,
  turnMeta: Record<string, TurnMeta>,
  options: GroupOptions,
): ThreadBlock[] {
  const blocks: ThreadBlock[] = [];
  const now = options.now ?? Date.now();
  let segment: Row[] = [];
  let anchor = "__start";
  const previousTurns = new Map<string, WorkedTurn>();
  const previousRows = new Map<string, Row>();
  for (const block of options.previous ?? []) {
    if (block.kind === "worked") previousTurns.set(block.id, block);
    else previousRows.set(block.row.id, block.row);
  }
  const pushRow = (row: Row) => {
    const prev = previousRows.get(row.id);
    blocks.push({ kind: "row", row: prev && sameRowContent(prev, row) ? prev : row });
  };

  const flush = (isLast: boolean) => {
    if (segment.length === 0) return;
    const entries = segment;
    segment = [];

    let lastWork = -1;
    for (let i = entries.length - 1; i >= 0; i -= 1) {
      if (isWorkRow(entries[i])) {
        lastWork = i;
        break;
      }
    }
    const standalone = entries.filter((row) => !isWorkRow(row));
    if (lastWork < 0) {
      for (const row of standalone) pushRow(row);
      return;
    }

    const lastRow = entries[lastWork];
    const finalRow =
      lastRow && lastRow.kind === "assistant"
        ? (lastRow as Extract<Row, { kind: "assistant" }>)
        : null;
    const workEntries = entries.filter(
      (row, index) => isWorkRow(row) && (!finalRow || index !== lastWork),
    );
    const turnId = "turn-" + anchor;
    const previousTurn = previousTurns.get(turnId);
    const work = reuseWork(buildWork(workEntries), previousTurn);
    const stats = collectStats(work);
    const meta = turnMeta[anchor] ?? {};
    const status = meta.status;
    const running =
      options.running &&
      isLast &&
      (status === "running" || status === undefined);
    const failed = stats.failures > 0 || status === "error";
    const completed = status === "completed" || status === undefined;
    const collapsed = !running && !failed && completed;
    const showWorkedHeader = !!meta.showWorkedHeader || stats.calls > 0;
    const startedAt = meta.startedAtMs;
    const durationMs = running
      ? startedAt !== undefined
        ? Math.max(0, now - startedAt)
        : (meta.durationMs ?? 0)
      : (meta.durationMs ?? 0);

    const rawFinal: WorkedFinal | undefined = finalRow
      ? { id: finalRow.id, text: finalRow.text, streaming: finalRow.streaming }
      : undefined;
    const final =
      rawFinal &&
      previousTurn?.final &&
      previousTurn.final.id === rawFinal.id &&
      previousTurn.final.text === rawFinal.text &&
      !!previousTurn.final.streaming === !!rawFinal.streaming
        ? previousTurn.final
        : rawFinal;

    if (!showWorkedHeader && stats.calls === 0 && !running) {
      if (final) {
        pushRow({
          kind: "assistant",
          id: final.id,
          text: final.text,
          streaming: final.streaming,
        });
        for (const row of standalone) pushRow(row);
        return;
      }
    }

    const turn: WorkedTurn = {
      kind: "worked",
      id: turnId,
      anchorId: anchor,
      running,
      startedAtMs: startedAt,
      durationMs,
      status,
      failed,
      collapsed,
      showWorkedHeader,
      ...stats,
      work,
      final,
    };
    blocks.push(
      previousTurn && sameTurn(previousTurn, turn) ? previousTurn : turn,
    );
    for (const row of standalone) pushRow(row);
  };

  for (const row of rows) {
    if (row.kind === "queued") {
      flush(false);
      anchor = row.id;
      continue;
    }
    if (row.kind === "user" || row.kind === "peer") {
      flush(false);
      blocks.push({ kind: "row", row });
      anchor = row.id;
      continue;
    }
    segment.push(row);
  }
  flush(true);
  return blocks;
}
