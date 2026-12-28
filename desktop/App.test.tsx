import { expect, open, test } from "nsh/test";

test("desktop shell connects and renders the workspace", async () => {
  const app = await open("./App.tsx", { width: 1440, height: 900, platform: "linux" });
  expect(app.texts()).toContain("dot-code");
  expect(app.texts()).toContain("New session");
  await app.waitUntil(() => app.texts().includes("daemon online"), { timeout: 20000 });
  expect(app.texts()).toContain("Changes");
  expect(app.texts()).toContain("Jobs");
  expect(app.texts()).toContain("Session");
  expect(app.texts()).toContain("Inspector");
});

test("submitting a message shows it in the thread", async () => {
  const app = await open("./App.tsx", { width: 1440, height: 900, platform: "linux" });
  await app.waitUntil(() => app.texts().includes("daemon online"), { timeout: 20000 });
  await app.type("id:composer-input", "hello from the desktop test");
  await app.press("id:composer-send");
  await app.waitUntil(() => app.texts().includes("hello from the desktop test"), { timeout: 20000 });
});
