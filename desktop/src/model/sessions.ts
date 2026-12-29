import type { SessionMeta } from "./types";

export function baseName(path: string): string {
  const parts = (path || "").split("/").filter(Boolean);
  return parts.length ? parts[parts.length - 1] : path || "Workspace";
}

/**
 * Flat session list for the sidebar: archived sessions are hidden and
 * attention comes first (the running active session, then most recently
 * updated). There is no project-level hierarchy.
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
      return (b.updated_at_ms ?? 0) - (a.updated_at_ms ?? 0);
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
    .sort((a, b) => (b.updated_at_ms ?? 0) - (a.updated_at_ms ?? 0));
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
