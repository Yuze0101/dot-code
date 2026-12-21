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
    width: 960,
    height: 640,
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
  await app.clear("id:project-picker-path");
  await app.type("id:project-picker-path", project);
  await app.press("label:Check directory");
  await app.waitFor("id:project-picker-status");
  await app.waitUntil(() => contains(app, "[OK] git · main"));
  expect(contains(app, "UNTRUSTED")).toBe(true);
  await app.waitUntil(() => app.enabled("label:Add project"));
  await app.press("label:Add project");
  await app.waitFor("id:project-panel", { state: "gone" });
  await app.waitUntil(
    () => contains(app, "dot-code-ui-e2e/project") && contains(app, "BRANCH main"),
  );

  await app.press("label:Trust project and continue");
  await app.waitUntil(() => contains(app, "[OK] TRUSTED"));
  expect(contains(app, "UNTRUSTED")).toBe(false);

  const newChatLabel = findLabel(app.accessibility(), "New chat in ");
  expect(newChatLabel.length).toBeGreaterThan(0);
  await app.press(`label:${newChatLabel}`);
  await app.waitFor("id:home-start", { timeout: 10000 });
  expect(contains(app, "NEW CHAT")).toBe(true);
  expect(contains(app, "NO SESSIONS")).toBe(true);
  await shot("01-new-chat");

  await app.type("id:composer-input", "Update notes and run the check");
  await app.keyboard.press("enter");
  await app.waitUntil(
    () =>
      app.shows("label:CANCEL") &&
      contains(app, "I will update notes.txt and run the check."),
    { timeout: 15000 },
  );
  await shot("02-streaming");
  await app.waitUntil(() => contains(app, "Check complete. notes.txt was updated."), {
    timeout: 20000,
  });
  await app.waitUntil(() => app.texts().includes("COMPLETED"), { timeout: 10000 });
  await app.waitFor("id:checkpoint-decision", { timeout: 10000 });
  await app.press("label:Keep");
  await app.waitFor("id:checkpoint-decision", { state: "gone", timeout: 10000 });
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
  if (app.shows("label:Scroll to latest")) {
    await app.press("label:Scroll to latest");
    await app.waitFor("label:Scroll to latest", { state: "gone", timeout: 10000 });
  }
  await app.waitUntil(
    () => {
      const list = app.layout("id:transcript-list");
      const control = app.layout("label:Load more output");
      return Boolean(
        list &&
          control &&
          !control.clipped &&
          control.y + control.height > list.y &&
          control.y < list.y + list.height,
      );
    },
    { timeout: 10000 },
  );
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
}, 120_000);
