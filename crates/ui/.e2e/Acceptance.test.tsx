import { expect, open, test } from "nsh/test";

const root = "/tmp/dot-code-ui-e2e";
const project = `${root}/project`;
const captures = `${root}/captures`;

interface AccessibilityNode {
  label?: string | null;
  children: AccessibilityNode[];
}

function contains(app: { texts: () => string[] }, value: string): boolean {
  return app.texts().some((text) => text.includes(value));
}

function outputText(app: { texts: () => string[] }): string {
  return app.texts().find((text) => text.startsWith("1\n2\n3\n")) ?? "";
}

function findLabel(node: AccessibilityNode | null, prefix: string): string {
  if (!node) {
    return "";
  }
  if (node.label?.startsWith(prefix)) {
    return node.label;
  }
  for (const child of node.children) {
    const found = findLabel(child, prefix);
    if (found) {
      return found;
    }
  }
  return "";
}

test("acceptance: coding flow against fake server and isolated host", async () => {
  const app = await open("../App.tsx", {
    width: 1440,
    height: 900,
    platform: "macos",
  });
  const terminal = app.shows("id:terminal-shell");
  const prefix = terminal ? "tui" : "desktop";
  const extension = terminal ? "json" : "png";
  const shot = (name: string) =>
    app.screenshot(`${captures}/${prefix}-${name}.${extension}`);

  await app.waitFor("id:composer", { timeout: 15000 });
  await app.waitFor("id:composer-input", { timeout: 15000 });
  await app.waitFor("label:Add or switch project", { timeout: 15000 });

  await app.press("label:Add or switch project");
  await app.waitFor("id:project-panel");
  await app.clear("id:project-path");
  await app.type("id:project-path", project);
  await app.press("label:Check directory");
  await app.waitFor("PROJECT NOT TRUSTED");
  expect(contains(app, "BRANCH main")).toBe(true);
  await app.press("label:Add or switch to project");
  await app.waitFor("id:project-panel", { state: "gone" });
  await app.waitUntil(
    () => contains(app, "dot-code-ui-e2e/project") && contains(app, "BRANCH main"),
  );

  const trustLabel = findLabel(app.accessibility(), "Trust project ");
  expect(trustLabel.length).toBeGreaterThan(0);
  await app.press(`label:${trustLabel}`);
  await app.waitUntil(() => app.texts().includes("TRUSTED"));
  expect(app.texts()).not.toContain("UNTRUSTED");

  const newChatLabel = findLabel(app.accessibility(), "New chat in ");
  expect(newChatLabel.length).toBeGreaterThan(0);
  await app.press(`label:${newChatLabel}`);
  await app.waitUntil(() => contains(app, "Write the first message"), {
    timeout: 10000,
  });
  expect(contains(app, "NEW CHAT")).toBe(true);
  expect(contains(app, "NO SESSIONS")).toBe(true);
  await shot("01-new-chat");

  await app.type("id:composer-input", "Update notes and run the check");
  await app.keyboard.press("enter");
  await app.waitUntil(() => contains(app, "STREAMING"), { timeout: 15000 });
  await shot("02-streaming");
  await app.waitUntil(() => contains(app, "Check complete. notes.txt was updated."), {
    timeout: 20000,
  });
  await app.waitUntil(() => app.texts().includes("COMPLETED"), { timeout: 10000 });
  await app.waitFor("id:tool-call", { timeout: 10000 });
  expect(contains(app, "I will update notes.txt and run the check.")).toBe(true);
  expect(contains(app, "Append notes and run the output check")).toBe(true);
  expect(contains(app, "notes.txt")).toBe(true);
  expect(contains(app, "+2 -0")).toBe(true);
  expect(contains(app, "dot-code-ui-e2e/project")).toBe(true);
  expect(contains(app, "SESSION ")).toBe(true);
  await shot("03-tool");

  await app.press("label:Show diff");
  await app.waitFor("id:diff-view", { timeout: 10000 });
  await app.waitUntil(() => contains(app, "DIFF LOADED ·"), { timeout: 10000 });
  expect(app.texts().join("\n")).toContain("+");
  expect(contains(app, "alpha")).toBe(true);
  await shot("04-diff");

  await app.press("label:Show full output");
  await app.waitFor("label:Load more output", { timeout: 10000 });
  expect(outputText(app).length).toBeLessThanOrEqual(65536);
  expect(outputText(app)).not.toContain("FULL OUTPUT TAIL");
  await shot("05-output-chunk");
  for (let index = 0; index < 8 && app.shows("label:Load more output"); index += 1) {
    await app.press("label:Load more output");
  }
  await app.waitUntil(() => outputText(app).includes("FULL OUTPUT TAIL"), {
    timeout: 10000,
  });
  expect(app.shows("label:Load more output")).toBe(false);
  expect(
    app.texts().some((text) => /\d+(\.\d+)? (KB|B) \/ \d+(\.\d+)? (KB|B)/.test(text)),
  ).toBe(true);
  await shot("06-output-full");

  await app.type("id:composer-input", "Run the long command");
  await app.keyboard.press("enter");
  await app.waitFor("label:CANCEL", { timeout: 10000 });
  await app.waitUntil(() => contains(app, "Wait for a long-running command"), {
    timeout: 10000,
  });
  await app.waitUntil(() => contains(app, "sleep 30"), { timeout: 10000 });
  await shot("07-running-long");
  await app.press("label:CANCEL");
  await app.waitFor("id:cancelled-divider", { timeout: 10000 });
  await app.waitFor("label:Retry cancelled turn", { timeout: 10000 });
  expect(contains(app, "TURN CANCELLED")).toBe(true);
  expect(app.shows("label:CANCEL")).toBe(false);
  await shot("08-cancelled");

  await app.press("label:Retry cancelled turn");
  await app.waitUntil(() => contains(app, "Retry complete."), { timeout: 15000 });
  await app.waitFor("label:Retry cancelled turn", { state: "gone", timeout: 10000 });
  await app.waitUntil(() => app.texts().includes("COMPLETED"), { timeout: 10000 });
  await shot("09-retry");
  expect(contains(app, "Update notes and run the check")).toBe(true);
  expect(contains(app, "notes.txt")).toBe(true);

  await app.press("label:Attach image");
  await app.waitFor("id:attach-path", { timeout: 10000 });
  await app.type("id:attach-path", `${project}/shot.png`);
  await app.press("label:Add image path");
  await app.waitUntil(() => contains(app, "1 / 8 ATTACHED"), { timeout: 10000 });
  await app.press("label:Done attaching images");
  await app.waitFor("id:attach-path", { state: "gone", timeout: 10000 });
  expect(contains(app, "shot.png")).toBe(true);

  await app.type("id:composer-input", "Inspect the attached image");
  await app.keyboard.press("enter");
  await app.waitUntil(() => contains(app, "Image received."), { timeout: 20000 });
  await app.waitUntil(() => app.texts().includes("COMPLETED"), { timeout: 10000 });
  await app.waitFor("id:user-images", { timeout: 10000 });
  expect(contains(app, "attached")).toBe(true);
  await shot("10-image");
});
