import { expect, test } from "nsh/test";
import { parseUnifiedDiff } from "./diff";

test("unified diff parses hunks, kinds and line numbers", () => {
  const hunks = parseUnifiedDiff(
    "--- a/a.ts\n+++ b/a.ts\n@@ -1,3 +1,4 @@\n line1\n-old\n+new\n+extra\n line3\n",
    "a.ts",
  );
  expect(hunks.length).toBe(1);
  expect(hunks[0].header).toContain("@@ -1,3 +1,4 @@");
  expect(hunks[0].lines.map((line) => line.kind)).toEqual([
    "context",
    "del",
    "add",
    "add",
    "context",
  ]);
  expect(hunks[0].lines[1].oldLine).toBe(2);
  expect(hunks[0].lines[2].newLine).toBe(2);
  expect(hunks[0].lines[3].newLine).toBe(3);
  expect(hunks[0].lines[4].oldLine).toBe(3);
});

test("diff without hunk headers falls back to a single hunk", () => {
  const hunks = parseUnifiedDiff("-old\n+new", "x.ts");
  expect(hunks.length).toBe(1);
  expect(hunks[0].header).toBe("Changes");
  expect(hunks[0].lines.map((line) => line.kind)).toEqual(["del", "add"]);
});

test("empty diff yields no hunks", () => {
  expect(parseUnifiedDiff("", "x.ts").length).toBe(0);
});
