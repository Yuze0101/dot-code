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

  await app.waitFor("id:welcome", { timeout: 15000 });
  await app.waitFor("id:composer-input", { timeout: 15000 });

  await app.press("label:Choose a project");
  await app.press("Add project by path…");
  await app.waitFor("text:Add project");
  await app.type("label:Add project", project);
  await app.press("Add project");
  await app.waitFor("label:Add project", { state: "gone", timeout: 10000 });
  await app.waitUntil(() => app.shows("label:Trust project and continue"), {
    timeout: 10000,
  });
  await app.waitFor("text:Project not trusted", { timeout: 10000 });
  await app.waitUntil(() => app.texts().includes("project"), { timeout: 10000 });

  await app.press("Trust project and continue");
  await app.waitUntil(
    () =>
      app.shows("label:Trust project and continue") === false &&
      app.texts().includes("Project not trusted") === false,
    { timeout: 10000 },
  );
  await shot("01-new-chat");

  await app.type("id:composer-input", "Update notes and run the check");
  await app.keyboard.press("enter");
  await app.waitUntil(
    () =>
      app.shows("label:Stop") &&
      contains(app, "I will update notes.txt and run the check."),
    { timeout: 15000 },
  );
  await shot("02-streaming");
  await app.waitUntil(() => contains(app, "Check complete. notes.txt was updated."), {
    timeout: 20000,
  });
  await app.waitUntil(() => app.shows("label:Stop") === false, { timeout: 10000 });
  await app.waitUntil(() => contains(app, "1 file changed"), { timeout: 10000 });

  await app.waitUntil(() => findLabel(app.accessibility(), "Worked").length > 0);
  const workLabel = findLabel(app.accessibility(), "Worked");
  await app.press(`label:${workLabel}`);
  await app.waitFor("id:tool-call", { timeout: 10000 });
  const toolLabel = findLabel(app.accessibility(), "Append notes and run the output check");
  expect(toolLabel.length).toBeGreaterThan(0);
  await app.press(`label:${toolLabel}`);
  await app.waitUntil(() => contains(app, "$ printf 'alpha"), { timeout: 10000 });
  expect(contains(app, "notes.txt")).toBe(true);
  expect(contains(app, "+2 -0")).toBe(true);
  await shot("03-tool");

  await app.press("Show diff");
  await app.waitFor("text:Hide diff", { timeout: 10000 });
  await app.waitUntil(() => contains(app, "alpha"), { timeout: 10000 });
  expect(app.texts().join("\n")).toContain("+");
  await shot("04-diff");

  await app.press("Show full output");
  await app.waitFor("label:Load more output", { timeout: 10000 });
  await app.waitUntil(() => outputText(app).length > 0, { timeout: 10000 });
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
    app.texts().some((text) => /\d+(\.\d+)? (KB|MB|B) of \d+(\.\d+)? (KB|MB|B)/.test(text)),
  ).toBe(true);
  await shot("06-output-full");

  await app.type("id:composer-input", "Run the long command");
  await app.keyboard.press("enter");
  await app.waitFor("label:Stop", { timeout: 10000 });
  await app.waitUntil(() => contains(app, "Wait for a long-running command"), {
    timeout: 10000,
  });
  await shot("07-running-long");
  await app.press("label:Stop");
  await app.waitFor("label:Retry", { timeout: 10000 });
  await app.waitUntil(() => contains(app, "STOPPED"), { timeout: 10000 });
  expect(app.shows("label:Stop")).toBe(false);
  expect(contains(app, "The turn was cancelled")).toBe(true);
  await shot("08-cancelled");

  await app.press("label:Retry");
  await app.waitUntil(() => contains(app, "Retry complete."), { timeout: 15000 });
  await app.waitUntil(() => app.shows("label:Retry") === false, { timeout: 10000 });
  await shot("09-retry");
  expect(contains(app, "Update notes and run the check")).toBe(true);
  expect(contains(app, "notes.txt")).toBe(true);

  await app.press("label:Attach images or files");
  await app.press("Attach file by path…");
  await app.waitFor("text:Attach file", { timeout: 10000 });
  await app.type("label:Attach file", `${project}/shot.png`);
  await app.press("Attach");
  await app.waitUntil(() => contains(app, "shot.png"), { timeout: 10000 });
  expect(app.shows("label:Attached image shot.png")).toBe(true);

  await app.type("id:composer-input", "Inspect the attached image");
  await app.keyboard.press("enter");
  await app.waitUntil(() => contains(app, "Image received."), { timeout: 20000 });
  await app.waitUntil(() => app.shows("label:Stop") === false, { timeout: 10000 });
  expect(contains(app, "One attached image was included.")).toBe(true);
  await app.waitFor("label:Attached image shot.png", { timeout: 10000 });
  await shot("10-image");
}, 120_000);
