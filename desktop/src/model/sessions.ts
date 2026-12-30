import type { Project, SessionMeta } from "./types";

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

function matchesQuery(haystack: string, query: string): boolean {
  const needle = query.trim().toLowerCase();
  if (!needle) return true;
  const lower = haystack.toLowerCase();
  return needle.split(/\s+/).every((token) => lower.includes(token));
}

export function sessionMatches(item: SessionMeta, query: string): boolean {
  const haystack = [item.title, item.cwd, item.id, item.name, item.role]
    .filter(Boolean)
    .join(" ");
  return matchesQuery(haystack, query);
}

export interface SessionListFilter {
  query?: string;
  includeArchived?: boolean;
  /** Session ids pinned to the top of the sidebar. */
  pinnedIds?: ReadonlyArray<string>;
  /** Registered project folders; each gets a stable sidebar group. */
  projects?: ReadonlyArray<Project>;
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
  /** Stable group key (project cwd for project-grouped lists). */
  key?: string;
  /** Registered project id when this group is an added project. */
  projectId?: string;
  /** True when the group comes from the persisted project registry. */
  registered?: boolean;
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

const MINUTE_MS = 60 * 1000;
const HOUR_MS = 60 * MINUTE_MS;
const RELATIVE_DAY_MS = 24 * HOUR_MS;

/** Compact Codex-style relative timestamp ("now", "5m", "2h", "3d", "2w"). */
export function sessionRelativeTime(
  updatedAtMs: number | undefined,
  nowMs: number,
): string {
  if (!updatedAtMs || !Number.isFinite(updatedAtMs) || updatedAtMs <= 0) return "";
  const diff = Math.max(0, nowMs - updatedAtMs);
  if (diff < MINUTE_MS) return "now";
  if (diff < HOUR_MS) return Math.floor(diff / MINUTE_MS) + "m";
  if (diff < RELATIVE_DAY_MS) return Math.floor(diff / HOUR_MS) + "h";
  if (diff < 7 * RELATIVE_DAY_MS) return Math.floor(diff / RELATIVE_DAY_MS) + "d";
  if (diff < 30 * RELATIVE_DAY_MS) {
    return Math.floor(diff / (7 * RELATIVE_DAY_MS)) + "w";
  }
  if (diff < 365 * RELATIVE_DAY_MS) {
    return Math.floor(diff / (30 * RELATIVE_DAY_MS)) + "mo";
  }
  return Math.floor(diff / (365 * RELATIVE_DAY_MS)) + "y";
}

export function normalizeProjectPath(path: string): string {
  const trimmed = (path || "").trim();
  if (!trimmed) return "";
  if (trimmed === "/") return "/";
  return trimmed.replace(/\/+$/, "");
}

/** Whether a session's workspace is the project folder or a folder inside it. */
export function isWithinProject(cwd: string, projectPath: string): boolean {
  const child = normalizeProjectPath(cwd);
  const parent = normalizeProjectPath(projectPath);
  if (!child || !parent) return false;
  if (child === parent) return true;
  if (parent === "/") return child.startsWith("/");
  return child.startsWith(parent + "/");
}

/** Longest registered project containing `cwd` (nested projects win). */
function projectForCwd(
  cwd: string,
  projects: ReadonlyArray<Project>,
): Project | undefined {
  const normalized = normalizeProjectPath(cwd);
  if (!normalized) return undefined;
  let best: Project | undefined;
  let bestLength = -1;
  for (const project of projects) {
    const path = normalizeProjectPath(project.path);
    if (!path || !isWithinProject(normalized, path)) continue;
    if (path.length > bestLength) {
      best = project;
      bestLength = path.length;
    }
  }
  return best;
}

/** Sidebar project label for a thread: the workspace folder name. */
export function sessionProjectLabel(item: SessionMeta): string {
  const cwd = normalizeProjectPath(item.cwd || "");
  return cwd ? baseName(cwd) : "No workspace";
}

/** Threads grouped by project like the Codex app sidebar: pinned threads lead,
 * then registered projects in their saved order (including empty ones), then
 * remaining workspaces grouped by folder ordered by newest activity. */
export function groupSessionsByProject(
  list: readonly SessionMeta[],
  activeId: string | null,
  activeBusy: boolean,
  options: SessionListFilter = {},
): SessionGroup[] {
  const query = options.query ?? "";
  const projects = options.projects ?? [];
  const ordered = sortSessions(list, activeId, activeBusy);
  const pinnedIds = new Set(options.pinnedIds ?? []);
  const groups: SessionGroup[] = [];
  const pinned = ordered.filter(
    (item) => pinnedIds.has(item.id) && sessionMatches(item, query),
  );
  if (pinned.length > 0) {
    groups.push({ label: "Pinned", key: "pinned", items: pinned });
  }

  const assigned = new Map<string, SessionMeta[]>();
  for (const project of projects) assigned.set(project.id, []);
  const implicit = new Map<string, SessionMeta[]>();
  for (const item of ordered) {
    if (pinnedIds.has(item.id)) continue;
    const project = projectForCwd(item.cwd, projects);
    if (project) {
      assigned.get(project.id)!.push(item);
      continue;
    }
    if (!sessionMatches(item, query)) continue;
    const key = normalizeProjectPath(item.cwd || "");
    const bucket = implicit.get(key);
    if (bucket) bucket.push(item);
    else implicit.set(key, [item]);
  }

  for (const project of projects) {
    const bucket = assigned.get(project.id) ?? [];
    const projectMatches = matchesQuery([project.name, project.path].join(" "), query);
    const items = !query || projectMatches
      ? bucket
      : bucket.filter((item) => sessionMatches(item, query));
    if (query && !projectMatches && items.length === 0) continue;
    groups.push({
      label: project.name,
      key: normalizeProjectPath(project.path),
      projectId: project.id,
      registered: true,
      items,
    });
  }

  for (const [cwd, items] of implicit) {
    groups.push({
      label: sessionProjectLabel(items[0]!),
      key: cwd || "no-workspace",
      items,
    });
  }
  return groups;
}
