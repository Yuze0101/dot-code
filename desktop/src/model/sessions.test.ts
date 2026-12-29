import { expect, test } from "nsh/test";
import { sortSessions } from "./sessions";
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
