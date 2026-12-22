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
  expect(contains(app, "Language")).toBe(true);
  expect(contains(app, "Follow system")).toBe(true);

  await app.press("label:Language");
  await app.wait(100);
  await app.press("text:简体中文");
  await app.waitUntil(() => contains(app, "语言"));
  await app.waitUntil(() => app.storage()["dot-code.language"] === "zh-CN");
  expect(contains(app, "跟随系统")).toBe(true);

  const restored = await open("./tests/I18nHarness.tsx", {
    ...window,
    storage: app.storage(),
  });
  await restored.waitUntil(() => contains(restored, "跟随系统"));
  expect(contains(restored, "语言")).toBe(true);
});

test("locale fallback tries the base language before English", async () => {
  const app = await open("./tests/I18nFallbackHarness.tsx", window);
  await app.waitFor("id:base-fallback");
  expect(contains(app, "跟随系统")).toBe(true);
  expect(contains(app, "Follow system")).toBe(true);
});

test("locale files have aligned keys, placeholders and no empty values", async () => {
  const app = await open("./tests/I18nParityHarness.tsx", window);
  await app.waitFor("id:parity-status");
  expect(app.texts()).toContain("ok");
  expect(contains(app, "en_only=0 zh_only=0")).toBe(true);
  expect(contains(app, "mismatches=0")).toBe(true);
  expect(contains(app, "empty=0")).toBe(true);
});

test("fixed host messages localize while authored content stays raw", async () => {
  const english = await open("./tests/I18nHostMessagesHarness.tsx", window);
  await english.waitFor("id:host-busy");
  expect(contains(english, "session is busy: s1")).toBe(true);
  expect(contains(english, "saved OPENAI_API_KEY")).toBe(true);
  expect(contains(english, "Allow this command?")).toBe(true);
  expect(contains(english, "Moved session s1 to trash")).toBe(true);
  expect(contains(english, "invalid request: bad payload")).toBe(true);
  expect(contains(english, "server closed the connection")).toBe(true);
  expect(contains(english, "model authored content stays raw")).toBe(true);

  const chinese = await open("./tests/I18nHostMessagesHarness.tsx", {
    ...window,
    storage: { "dot-code.language": "zh-CN" },
  });
  await chinese.waitUntil(() => contains(chinese, "会话正忙：s1"));
  expect(contains(chinese, "已保存 OPENAI_API_KEY")).toBe(true);
  expect(contains(chinese, "缺少 OPENAI_API_KEY")).toBe(true);
  expect(contains(chinese, "允许执行此命令？")).toBe(true);
  expect(contains(chinese, "已将会话 s1 移至回收站")).toBe(true);
  expect(contains(chinese, "无效请求：bad payload")).toBe(true);
  expect(contains(chinese, "服务器已关闭连接")).toBe(true);
  expect(contains(chinese, "model authored content stays raw")).toBe(true);
});
