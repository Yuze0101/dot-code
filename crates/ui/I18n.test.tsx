import { expect, open, test } from "nsh/test";

const window = {
  width: 1000,
  height: 760,
  platform: "macos",
} as const;

function contains(app: { texts: () => string[] }, value: string): boolean {
  return app.texts().some((text) => text.includes(value));
}

test("language setting switches locale and restores the saved choice", async () => {
  const app = await open("./tests/I18nHarness.tsx", {
    ...window,
  });
  await app.waitFor("id:settings-page-title");
  expect(contains(app, "Interface language")).toBe(true);
  expect(contains(app, "Follow system")).toBe(true);

  await app.press("label:简体中文");
  await app.waitUntil(() => contains(app, "界面语言"));
  await app.waitUntil(() => app.storage()["dot-code.language"] === "zh-CN");
  expect(contains(app, "跟随系统")).toBe(true);

  const restored = await open("./tests/I18nHarness.tsx", {
    ...window,
    storage: app.storage(),
  });
  await restored.waitUntil(() => contains(restored, "界面语言"));
  expect(contains(restored, "跟随系统")).toBe(true);
});

test("locale fallback tries the base language before English", async () => {
  const app = await open("./tests/I18nFallbackHarness.tsx", window);
  await app.waitFor("id:base-fallback");
  expect(contains(app, "跟随系统")).toBe(true);
  expect(contains(app, "Follow system")).toBe(true);
});
