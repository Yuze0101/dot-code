import { expect, test } from "nsh/test";
import { filterSessions, groupSessionsByDate, sortSessions } from "./sessions";
import type { SessionMeta } from "./types";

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

test("a running active session sorts first", () => {
  const list = sortSessions([meta("old", 10), meta("newer", 30)], "old", true);
  expect(list.map((item) => item.id)).toEqual(["old", "newer"]);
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
  expect(groups[0].items.map((item) => item.id)).toEqual(["today"]);
  expect(groups[4].items.map((item) => item.id)).toEqual(["old"]);
});
