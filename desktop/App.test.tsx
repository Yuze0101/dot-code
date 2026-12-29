import { expect, open, test } from "nsh/test";
import { Daemon } from "dot-code-native";

test("desktop shell connects to the daemon and renders the workspace", async () => {
  const app = await open("./App.tsx", { width: 1440, height: 900, platform: "linux" });
  expect(app.texts()).toContain("dot-code");
  expect(app.texts()).toContain("New thread");
  await app.waitUntil(() => app.texts().includes("daemon online"), { timeout: 20000 });
  await app.waitUntil(() => app.texts().includes("What are we building?"), { timeout: 5000 });
  expect(app.texts()).toContain("What are we building?");
  expect(app.texts()).toContain("Explain this repository");
  expect(app.texts()).toContain("commands");
  expect(app.texts()).toContain("Inspector");
  expect(app.texts()).toContain("Changes");
  expect(app.texts()).toContain("Jobs");
  expect(app.texts()).toContain("Session");
  await app.press("id:inspector-tabs-tab-jobs");
  await app.waitUntil(() => app.texts().includes("No background jobs"), { timeout: 3000 });
  await app.press("id:inspector-tabs-tab-session");
  await app.waitUntil(() => app.texts().includes("Workspace"), { timeout: 3000 });
  expect(app.texts()).toContain("Daemon");
});

test("submitting a message puts it into the live thread", async () => {
  const app = await open("./App.tsx", { width: 1440, height: 900, platform: "linux" });
  await app.waitUntil(() => app.texts().includes("daemon online"), { timeout: 20000 });
  await app.type("id:composer-input", "hello from the desktop test");
  await app.press("id:composer-send");
  await app.waitUntil(
    () => app.texts().some((text) => text.includes("hello from the desktop test")),
    { timeout: 10000 },
  );
});

test("reconnects after the daemon restarts", async () => {
  const app = await open("./App.tsx", { width: 1440, height: 900, platform: "linux" });
  await app.waitUntil(() => app.texts().includes("daemon online"), { timeout: 20000 });

  const control = new Daemon();
  await control.connect();
  await control.request(JSON.stringify({ method: "shutdown" }));

  await app.waitUntil(() => !app.texts().includes("daemon online"), { timeout: 10000 });
  await app.waitUntil(() => app.texts().includes("daemon online"), { timeout: 25000 });
});

test("renames the thread title inline", async () => {
  const app = await open("./App.tsx", { width: 1440, height: 900, platform: "linux" });
  await app.waitUntil(() => app.texts().includes("daemon online"), { timeout: 20000 });
  await app.press("id:thread-title");
  await app.type("id:thread-title", "Renamed desktop thread");
  await app.press("id:thread-title-save");
  await app.waitUntil(() => app.texts().includes("Renamed desktop thread"), { timeout: 5000 });
});
