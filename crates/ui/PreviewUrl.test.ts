import { expect, test } from "nsh/test";
import {
  normalizePreviewUrl,
  previewHostOf,
  previewNavigationAllowed,
} from "./src/preview-url";

test("preview URL validation rejects credentials, remote hosts and the app's own port", () => {
  expect(() => normalizePreviewUrl("http://user:pw@localhost:3000", null)).toThrow(
    "Credentials are not allowed",
  );
  expect(() => normalizePreviewUrl("https://example.com:3000", null)).toThrow(
    "localhost or 127.0.0.1",
  );
  expect(() => normalizePreviewUrl("file:///tmp/index.html", null)).toThrow(
    "http and https",
  );
  expect(() =>
    normalizePreviewUrl("http://localhost:8080", {
      hostname: "localhost",
      port: "8080",
    }),
  ).toThrow("different local development port");
  expect(
    normalizePreviewUrl("http://localhost:3000", {
      hostname: "localhost",
      port: "8080",
    }),
  ).toBe("http://127.0.0.1:3000/");
  expect(
    normalizePreviewUrl("http://127.0.0.1:3000", {
      hostname: "127.0.0.1",
      port: "8080",
    }),
  ).toBe("http://localhost:3000/");
});

test("preview navigation stays on loopback hosts and away from the app's own port", () => {
  const own = { hostname: "localhost", port: "8080" };
  expect(previewNavigationAllowed("http://127.0.0.1:3000/", own)).toBe(true);
  expect(previewNavigationAllowed("https://example.com/", own)).toBe(false);
  expect(previewNavigationAllowed("http://localhost:8080/", own)).toBe(false);
  expect(previewNavigationAllowed("http://user:pw@localhost:3000/", own)).toBe(false);
  expect(previewNavigationAllowed("about:blank", own)).toBe(true);
  expect(previewHostOf("http://127.0.0.1:3000/")).toBe("127.0.0.1");
  expect(previewHostOf("https://example.com/")).toBeNull();
});
