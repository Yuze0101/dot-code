import type { SessionMeta } from "./types";

export function baseName(path: string): string {
  const parts = (path || "").split("/").filter(Boolean);
  return parts.length ? parts[parts.length - 1] : path || "Workspace";
}

/** Stable age key: creation time, falling back to update time for legacy
 * sessions written before `created_at_ms` was recorded. Using creation time
 * keeps the list from reshuffling whenever a background session finishes a
 * turn and bumps `updated_at_ms`. */
export function sessionOrderMs(item: SessionMeta): number {
  const created = item.created_at_ms;
  if (typeof created === "number" && Number.isFinite(created) && created > 0) {
    return created;
  }
  return item.updated_at_ms ?? 0;
}

function compareStable(a: SessionMeta, b: SessionMeta): number {
  const byTime = sessionOrderMs(b) - sessionOrderMs(a);
  if (byTime !== 0) return byTime;
  return a.id < b.id ? 1 : a.id > b.id ? -1 : 0;
}

/**
 * Flat session list for the sidebar: archived sessions are hidden and
 * attention comes first (the running active session, then newest created).
 * There is no project-level hierarchy.
 */
export function sortSessions(
  list: readonly SessionMeta[],
  activeId: string | null,
  activeBusy: boolean,
): SessionMeta[] {
  return list
    .filter((item) => !item.archived)
    .slice()
    .sort((a, b) => {
      const aRunning = a.id === activeId && activeBusy ? 1 : 0;
      const bRunning = b.id === activeId && activeBusy ? 1 : 0;
      if (aRunning !== bRunning) return bRunning - aRunning;
      return compareStable(a, b);
    });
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
