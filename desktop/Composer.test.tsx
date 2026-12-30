import { expect, open, test } from "nsh/test";

const PNG = new Uint8Array([
  137, 80, 78, 71, 13, 10, 26, 10,
  0, 0, 0, 13, 73, 72, 68, 82,
  0, 0, 0, 1, 0, 0, 0, 1,
  8, 6, 0, 0, 0, 31, 21, 196, 137,
  0, 0, 0, 10, 73, 68, 65, 84,
  120, 156, 99, 0, 1, 0, 0, 5,
  0, 1, 13, 10, 45, 180,
  0, 0, 0, 0, 73, 69, 78, 68,
  174, 66, 96, 130,
]);

async function readyApp() {
  const app = await open("./App.tsx", {
    width: 1440,
    height: 900,
    platform: "linux",
  });
  await app.waitUntil(() => app.texts().includes("Connected"), { timeout: 20000 });
  await app.press("id:new-session");
  await app.waitUntil(() => app.texts().includes("What are we building?"), { timeout: 10000 });
  return app;
}

test("slash menu opens on / and completes a local command", async () => {
  const app = await readyApp();
  await app.type("id:composer-input", "/cle");
  await app.waitFor("id:composer-menu", { timeout: 3000 });
  expect(app.texts()).toContain("/clear");
  await app.press("id:composer-menu-option-0");
  await app.waitUntil(() => !app.shows("id:composer-menu"), { timeout: 3000 });
  expect(app.shows("id:composer-menu")).toBe(false);
});

test("pasting an image creates an attachment chip that can be removed", async () => {
  const app = await readyApp();
  await app.paste("id:composer-input", {
    files: ["/tmp/dot-code-composer-fixtures/shot.png"],
  });
  await app.waitFor("id:composer-attachments", { timeout: 5000 });
  expect(app.texts()).toContain("shot.png");
  expect(app.shows("id:composer-attachment-att-1-preview")).toBe(true);
  await app.press("id:composer-attachment-att-1-remove");
  await app.waitUntil(() => !app.shows("id:composer-attachments"), { timeout: 3000 });
});

test("dropping a file URI creates a file chip", async () => {
  const app = await readyApp();
  await app.dropFiles("id:composer", [
    "file:///tmp/dot-code-composer-fixtures/notes.txt",
  ]);
  await app.waitFor("id:composer-attachments", { timeout: 5000 });
  expect(app.texts()).toContain("notes.txt");
});

test("slash menu does not grow the composer card", async () => {
  const app = await readyApp();
  const before = app.layout("id:composer")!;
  await app.type("id:composer-input", "/cl");
  await app.waitFor("id:composer-menu", { timeout: 3000 });
  const after = app.layout("id:composer")!;
  expect(after.height).toBeCloseTo(before.height, 0);
  expect(app.shows("id:composer-menu")).toBe(true);
  const menu = app.layout("id:composer-menu")!;
  expect(menu.width).toBeCloseTo(after.width, 0);
});

test("slash commands execute locally, show help and suggest unknown commands", async () => {
  const app = await readyApp();
  await app.type("id:composer-input", "/help");
  await app.press("id:composer-send");
  await app.waitUntil(
    () => app.texts().some((text) => text.includes("/window <size|off>")),
    { timeout: 5000 },
  );
  expect(app.texts().join("\n")).toContain("(alias /resume, /ls)");
  expect(app.value("id:composer-input")).toBe("");

  await app.type("id:composer-input", "/clera");
  await app.press("id:composer-send");
  await app.waitUntil(
    () => app.texts().some((text) => text.includes("did you mean /clear")),
    { timeout: 5000 },
  );
});

test("slash menu moves the highlight with up/down keys and commits on Enter", async () => {
  const app = await readyApp();
  await app.type("id:composer-input", "/");
  await app.waitFor("id:composer-menu", { timeout: 3000 });
  expect(app.accessibility("id:composer-menu-option-0")!.selected).toBe(true);
  await app.keyboard.press("ArrowDown");
  expect(app.accessibility("id:composer-menu-option-1")!.selected).toBe(true);
  expect(app.accessibility("id:composer-menu-option-0")!.selected).toBe(false);
  await app.keyboard.press("ArrowUp");
  await app.keyboard.press("ArrowUp");
  const last = app.accessibility("id:composer-menu-option-21")!;
  expect(last.selected).toBe(true);
  await app.keyboard.press("ArrowDown");
  expect(app.accessibility("id:composer-menu-option-0")!.selected).toBe(true);
  await app.keyboard.press("ArrowDown");
  await app.keyboard.press("Enter");
  await app.waitUntil(() => app.value("id:composer-input") === "/sessions ", { timeout: 3000 });
  expect(app.shows("id:composer-menu")).toBe(false);
});
