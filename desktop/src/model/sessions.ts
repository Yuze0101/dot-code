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
