import { expect, test } from "nsh/test";
import {
  filterSessions,
  groupSessionsByDate,
  groupSessionsByProject,
  sameSessionList,
  sessionIsRunning,
  sessionOrderMs,
  sessionRelativeTime,
  sortSessions,
} from "./sessions";
import type { Project, SessionMeta } from "./types";

function meta(id: string, updated: number, archived = false): SessionMeta {
  return { id, title: id, cwd: "/repo", updated_at_ms: updated, archived };
}

test("sessions are flat, newest first, archived hidden", () => {
  const list = sortSessions(
    [meta("a", 10), meta("b", 30), meta("c", 20), meta("z", 99, true)],
    "a",
    false,
  );
  expect(list.map((item) => item.id)).toEqual(["b", "c", "a"]);
});

test("a running active session keeps its update order", () => {
  const list = sortSessions([meta("old", 10), meta("newer", 30)], "old", true);
  expect(list.map((item) => item.id)).toEqual(["newer", "old"]);
});

test("a running indicator follows each session's running flag, not only the active one", () => {
  const running = { ...meta("a", 10), running: true };
  const idle = meta("b", 20);
  expect(sessionIsRunning(running, null, false)).toBe(true);
  expect(sessionIsRunning(running, "b", false)).toBe(true);
  expect(sessionIsRunning(idle, "a", true)).toBe(false);
  expect(sessionIsRunning(idle, "b", true)).toBe(true);
});

test("session order follows last update time, not creation time", () => {
  const session = (id: string, createdMs: number, updatedMs: number): SessionMeta => ({
    ...meta(id, updatedMs),
    created_at_ms: createdMs,
  });
  const list = [
    session("older", 100, 900),
    session("newer", 300, 400),
    session("middle", 200, 500),
  ];
  // Updated descending wins over creation order.
  expect(sortSessions(list, null, false).map((item) => item.id)).toEqual([
    "older",
    "middle",
    "newer",
  ]);
  // A turn bumping updated_at_ms moves that session to the top and it stays there.
  const bumped = list.map((item) =>
    item.id === "newer" ? { ...item, updated_at_ms: 10_000 } : item,
  );
  expect(sortSessions(bumped, null, false).map((item) => item.id)).toEqual([
    "newer",
    "older",
    "middle",
  ]);
  // A busy active session does not hoist itself before updated_at_ms changes.
  expect(sortSessions(list, "newer", true).map((item) => item.id)).toEqual([
    "older",
    "middle",
    "newer",
  ]);
  // Legacy sessions without updated_at_ms fall back to created_at_ms.
  expect(sessionOrderMs(meta("legacy", 42))).toBe(42);
  expect(
    sessionOrderMs({ ...meta("created-only", 0), updated_at_ms: undefined, created_at_ms: 7 }),
  ).toBe(7);
});

test("equal update times fall back to creation time then id deterministically", () => {
  const same = [
    { ...meta("b", 50), created_at_ms: 10 },
    { ...meta("a", 50), created_at_ms: 10 },
    { ...meta("c", 50), created_at_ms: 20 },
  ];
  expect(sortSessions(same, null, false).map((item) => item.id)).toEqual(["c", "a", "b"]);
  expect(sortSessions(same.slice().reverse(), null, false).map((item) => item.id)).toEqual([
    "c",
    "a",
    "b",
  ]);
});

test("search matches title and workspace, and archived rows are opt-in", () => {
  const list = [
    meta("a", 10),
    meta("b", 30),
    { ...meta("c", 20), title: "Refactor desktop", cwd: "/repo/desktop" },
    meta("z", 99, true),
  ];
  expect(
    filterSessions(list, null, false, { query: "desktop" }).map((item) => item.id),
  ).toEqual(["c"]);
  expect(
    filterSessions(list, null, false, {}).map((item) => item.id),
  ).toEqual(["b", "c", "a"]);
  expect(
    filterSessions(list, null, false, { includeArchived: true }).map((item) => item.id),
  ).toEqual(["b", "c", "a", "z"]);
  expect(filterSessions(list, null, false, { query: "zzz" }).length).toBe(0);
});

test("threads group by recency like ChatGPT chats", () => {
  const now = new Date(2026, 11, 29, 12, 0, 0).getTime();
  const day = 24 * 60 * 60 * 1000;
  const list = [
    meta("today", now - 1000),
    // Created long ago but updated today: grouped by last update, not creation.
    { ...meta("revived", now - 500), created_at_ms: now - 60 * day },
    meta("yesterday", now - day),
    meta("week", now - 3 * day),
    meta("month", now - 10 * day),
    meta("old", now - 60 * day),
    meta("arch", now, true),
  ];
  const groups = groupSessionsByDate(list, null, false, now);
  expect(groups.map((group) => group.label)).toEqual([
    "Today",
    "Yesterday",
    "Previous 7 days",
    "Previous 30 days",
    "Older",
  ]);
  expect(groups[0].items.map((item) => item.id)).toEqual(["revived", "today"]);
  expect(groups[4].items.map((item) => item.id)).toEqual(["old"]);
});

test("pinned threads lead the list in a Pinned group and leave their date group", () => {
  const now = new Date(2026, 11, 29, 12, 0, 0).getTime();
  const list = [
    { ...meta("pinned-a", now - 1000), created_at_ms: now - 1000 },
    { ...meta("today-b", now - 2000), created_at_ms: now - 2000 },
    { ...meta("old-c", now - 60 * 24 * 60 * 60 * 1000), created_at_ms: now - 60 * 24 * 60 * 60 * 1000 },
  ];
  const groups = groupSessionsByDate(list, null, false, now, { pinnedIds: ["old-c", "pinned-a"] });
  expect(groups.map((group) => group.label)).toEqual(["Pinned", "Today"]);
  expect(groups[0].items.map((item) => item.id)).toEqual(["pinned-a", "old-c"]);
  expect(groups[1].items.map((item) => item.id)).toEqual(["today-b"]);
});

test("threads group by project folder ordered by newest activity", () => {
  const list = [
    { ...meta("api-new", 50), cwd: "/work/api" },
    { ...meta("web-old", 10), cwd: "/work/web" },
    { ...meta("api-old", 30), cwd: "/work/api/" },
    { ...meta("pinned-web", 40), cwd: "/work/web" },
    { ...meta("draft", 60), cwd: "" },
    { ...meta("archived", 70, true), cwd: "/work/api" },
  ];
  const groups = groupSessionsByProject(list, null, false, {
    pinnedIds: ["pinned-web"],
  });
  expect(groups.map((group) => group.label)).toEqual([
    "Pinned",
    "No workspace",
    "api",
    "web",
  ]);
  expect(groups[0]!.items.map((item) => item.id)).toEqual(["pinned-web"]);
  expect(groups[1]!.items.map((item) => item.id)).toEqual(["draft"]);
  expect(groups[2]!.items.map((item) => item.id)).toEqual(["api-new", "api-old"]);
  expect(groups[3]!.items.map((item) => item.id)).toEqual(["web-old"]);
  expect(groups[2]!.key).toBe("/work/api");
});

test("registered projects keep empty groups, custom names and nested threads", () => {
  const projects: Project[] = [
    { id: "api-id", name: "Backend API", path: "/work/api/" },
    { id: "web-id", name: "Website", path: "/work/web" },
    { id: "empty-id", name: "Empty", path: "/work/empty" },
  ];
  const list = [
    { ...meta("api-root", 50), cwd: "/work/api" },
    { ...meta("api-nested", 45), cwd: "/work/api/crates/server" },
    { ...meta("web-old", 10), cwd: "/work/web" },
    { ...meta("other", 60), cwd: "/work/other" },
    { ...meta("scratch", 70), cwd: "" },
  ];
  const groups = groupSessionsByProject(list, null, false, { projects });
  expect(groups.map((group) => group.label)).toEqual([
    "Backend API",
    "Website",
    "Empty",
    "No workspace",
    "other",
  ]);
  expect(groups[0]!.registered).toBe(true);
  expect(groups[0]!.projectId).toBe("api-id");
  expect(groups[0]!.key).toBe("/work/api");
  expect(groups[0]!.items.map((item) => item.id)).toEqual(["api-root", "api-nested"]);
  expect(groups[2]!.items).toEqual([]);

  // A project name match surfaces its threads, including ones whose titles
  // and paths do not contain the query.
  const searched = groupSessionsByProject(list, null, false, {
    projects,
    query: "backend",
  });
  expect(searched.map((group) => group.label)).toEqual(["Backend API"]);
  expect(searched[0]!.items.map((item) => item.id)).toEqual(["api-root", "api-nested"]);

  // Nested project paths win over an outer project.
  const nested = groupSessionsByProject(list, null, false, {
    projects: [
      { id: "outer", name: "Work", path: "/work" },
      { id: "inner", name: "Server", path: "/work/api" },
    ],
  });
  expect(nested.map((group) => group.label)).toEqual(["Work", "Server", "No workspace"]);
  expect(nested[0]!.items.map((item) => item.id)).toEqual(["other", "web-old"]);
  expect(nested[1]!.items.map((item) => item.id)).toEqual(["api-root", "api-nested"]);
});

test("relative timestamps stay compact like the Codex sidebar", () => {
  const now = new Date(2026, 11, 29, 12, 0, 0).getTime();
  const minute = 60 * 1000;
  const hour = 60 * minute;
  const day = 24 * hour;
  expect(sessionRelativeTime(now - 10 * 1000, now)).toBe("now");
  expect(sessionRelativeTime(now - 5 * minute, now)).toBe("5m");
  expect(sessionRelativeTime(now - 3 * hour, now)).toBe("3h");
  expect(sessionRelativeTime(now - 18 * hour, now)).toBe("18h");
  expect(sessionRelativeTime(now - 2 * day, now)).toBe("2d");
  expect(sessionRelativeTime(now - 9 * day, now)).toBe("1w");
  expect(sessionRelativeTime(now - 70 * day, now)).toBe("2mo");
  expect(sessionRelativeTime(now - 400 * day, now)).toBe("1y");
  expect(sessionRelativeTime(undefined, now)).toBe("");
  expect(sessionRelativeTime(now + 5000, now)).toBe("now");
});

test("a refreshed list with identical records is not treated as a change", () => {
  const first = [meta("b", 30), meta("a", 10)];
  const refreshed = first.map((item) => ({ ...item }));
  expect(sameSessionList(first, refreshed)).toBe(true);
  expect(sameSessionList([], [])).toBe(true);

  expect(sameSessionList(first, [meta("b", 30)])).toBe(false);
  const reordered = [first[1]!, first[0]!];
  expect(sameSessionList(first, reordered)).toBe(false);
  expect(sameSessionList(first, [{ ...first[0]!, running: true }, first[1]!])).toBe(false);
  expect(sameSessionList(first, [{ ...first[0]!, updated_at_ms: 31 }, first[1]!])).toBe(false);
});
