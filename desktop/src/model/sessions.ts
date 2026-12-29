import type { SessionMeta } from "./types";

export function baseName(path: string): string {
  const parts = (path || "").split("/").filter(Boolean);
  return parts.length ? parts[parts.length - 1] : path || "Workspace";
}

/** Order key: last update time, falling back to creation time for legacy
 * sessions written before `updated_at_ms` was recorded. */
export function sessionOrderMs(item: SessionMeta): number {
  const updated = item.updated_at_ms;
  if (typeof updated === "number" && Number.isFinite(updated) && updated > 0) {
    return updated;
  }
  const created = item.created_at_ms;
  if (typeof created === "number" && Number.isFinite(created) && created > 0) {
    return created;
  }
  return 0;
}

/** Whether a sidebar row should show the running spinner: daemon-reported
 * running state for any session, plus the active session's local busy flag
 * before the next sessions refresh arrives. */
export function sessionIsRunning(
  item: SessionMeta,
  activeId: string | null,
  activeBusy: boolean,
): boolean {
  return item.running === true || (item.id === activeId && activeBusy);
}

/** Shallow equality over every field a daemon session record carries: an
 * unchanged poll response must not look like a list update. */
function sameSessionMeta(a: SessionMeta, b: SessionMeta): boolean {
  const left = a as unknown as Record<string, unknown>;
  const right = b as unknown as Record<string, unknown>;
  const keys = new Set([...Object.keys(left), ...Object.keys(right)]);
  for (const key of keys) {
    if (!Object.is(left[key], right[key])) return false;
  }
  return true;
}

/** Whether two session lists are identical. Polling returns a fresh array
 * every tick; callers use this to keep an unchanged list from invalidating
 * the sidebar and tearing down open context menus. */
export function sameSessionList(a: readonly SessionMeta[], b: readonly SessionMeta[]): boolean {
  if (a === b) return true;
  if (a.length !== b.length) return false;
  for (let i = 0; i < a.length; i += 1) {
    if (!sameSessionMeta(a[i]!, b[i]!)) return false;
  }
  return true;
}

function compareStable(a: SessionMeta, b: SessionMeta): number {
  const byTime = sessionOrderMs(b) - sessionOrderMs(a);
  if (byTime !== 0) return byTime;
  const byCreated = (b.created_at_ms ?? 0) - (a.created_at_ms ?? 0);
  if (byCreated !== 0) return byCreated;
  return a.id < b.id ? -1 : a.id > b.id ? 1 : 0;
}

/**
 * Flat session list for the sidebar: archived sessions are hidden and rows
 * are ordered by last update time (newest activity first). The active
 * session's running state is only a row indicator — it must not hoist the
 * row, or a busy snapshot would reshuffle the list before `updated_at_ms`
 * changes. `activeId` / `activeBusy` are kept for callers that pass them but
 * no longer affect order.
 */
export function sortSessions(
  list: readonly SessionMeta[],
  _activeId: string | null,
  _activeBusy: boolean,
): SessionMeta[] {
  return list
    .filter((item) => !item.archived)
    .slice()
    .sort(compareStable);
}

export function sessionMatches(item: SessionMeta, query: string): boolean {
  const needle = query.trim().toLowerCase();
  if (!needle) return true;
  const haystack = [item.title, item.cwd, item.id, item.name, item.role]
    .filter(Boolean)
    .join(" ")
    .toLowerCase();
  return needle
    .split(/\s+/)
    .every((token) => haystack.includes(token));
}

export interface SessionListFilter {
  query?: string;
  includeArchived?: boolean;
  /** Session ids pinned to the top of the sidebar. */
  pinnedIds?: ReadonlyArray<string>;
}

/** Filtered, attention-ordered session list. Archived rows are appended after
 * live ones when included, newest first. */
export function filterSessions(
  list: readonly SessionMeta[],
  activeId: string | null,
  activeBusy: boolean,
  options: SessionListFilter = {},
): SessionMeta[] {
  const query = options.query ?? "";
  const visible = sortSessions(list, activeId, activeBusy).filter((item) =>
    sessionMatches(item, query),
  );
  if (!options.includeArchived) return visible;
  const archived = list
    .filter((item) => item.archived && sessionMatches(item, query))
    .slice()
    .sort(compareStable);
  return [...visible, ...archived];
}

export function archivedCount(list: readonly SessionMeta[]): number {
  return list.filter((item) => item.archived).length;
}

export function sessionSubtitle(item: SessionMeta): string {
  const workspace = baseName(item.cwd || "");
  const turns = item.turns ?? 0;
  const parts = [workspace];
  if (turns > 0) parts.push(turns + (turns === 1 ? " turn" : " turns"));
  if (item.archived) parts.push("archived");
  return parts.join(" · ");
}

const DAY_MS = 24 * 60 * 60 * 1000;
export const SESSION_DATE_GROUPS = [
  "Today",
  "Yesterday",
  "Previous 7 days",
  "Previous 30 days",
  "Older",
] as const;

export function sessionDateGroup(
  updatedAtMs: number | undefined,
  nowMs: number,
): string {
  if (!updatedAtMs || !Number.isFinite(updatedAtMs)) return "Older";
  const now = new Date(nowMs);
  const todayStart = new Date(now.getFullYear(), now.getMonth(), now.getDate()).getTime();
  if (updatedAtMs >= todayStart) return "Today";
  if (updatedAtMs >= todayStart - DAY_MS) return "Yesterday";
  if (updatedAtMs >= todayStart - 7 * DAY_MS) return "Previous 7 days";
  if (updatedAtMs >= todayStart - 30 * DAY_MS) return "Previous 30 days";
  return "Older";
}

export interface SessionGroup {
  label: string;
  items: SessionMeta[];
}

/** Non-archived threads ordered and bucketed like ChatGPT's chat list.
 * Pinned threads form a leading "Pinned" group and leave their date group. */
export function groupSessionsByDate(
  list: readonly SessionMeta[],
  activeId: string | null,
  activeBusy: boolean,
  nowMs: number,
  options: SessionListFilter = {},
): SessionGroup[] {
  const ordered = sortSessions(list, activeId, activeBusy).filter((item) =>
    sessionMatches(item, options.query ?? ""),
  );
  const pinnedIds = new Set(options.pinnedIds ?? []);
  const groups: SessionGroup[] = [];
  const pinned = ordered.filter((item) => pinnedIds.has(item.id));
  if (pinned.length > 0) groups.push({ label: "Pinned", items: pinned });
  const unpinned = ordered.filter((item) => !pinnedIds.has(item.id));
  for (const label of SESSION_DATE_GROUPS) {
    const items = unpinned.filter(
      (item) => sessionDateGroup(sessionOrderMs(item), nowMs) === label,
    );
    if (items.length > 0) groups.push({ label, items });
  }
  return groups;
}
