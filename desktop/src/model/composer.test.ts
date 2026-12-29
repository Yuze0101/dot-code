import { expect, test } from "nsh/test";
import {
  attachmentFromUri,
  bytesToBase64,
  composeTextWithAttachments,
  fileNameOf,
  fileUrlToPath,
  filterSlashCommands,
  isImageFile,
  pastedFilePath,
  slashTokenAt,
  wireImages,
} from "./composer";
import type { ComposerAttachment } from "./composer";

test("file URL decoding handles unix paths and spaces", () => {
  expect(fileUrlToPath("file:///home/nevermore/My%20Project/a.png")).toBe(
    "/home/nevermore/My Project/a.png",
  );
  expect(fileNameOf("/home/nevermore/notes.txt")).toBe("notes.txt");
  expect(attachmentFromUri("file:///tmp/shot.png")?.kind).toBe("image");
  expect(attachmentFromUri("file:///tmp/notes.txt")?.kind).toBe("file");
  expect(attachmentFromUri("not a path")).toBe(null);
});

test("image detection and base64 encoding", () => {
  expect(isImageFile("a.PNG")).toBe(true);
  expect(isImageFile("a.webp", "image/webp")).toBe(true);
  expect(isImageFile("notes.txt", "text/plain")).toBe(false);
  expect(bytesToBase64(new Uint8Array([72, 105]))).toBe("SGk=");
});

test("wire images only include prepared image bytes", () => {
  const attachments: ComposerAttachment[] = [
    { id: "1", name: "a.png", kind: "image", dataBase64: "SGk=" },
    { id: "2", name: "b.txt", kind: "file", path: "/tmp/b.txt" },
  ];
  expect(wireImages(attachments)).toEqual([{ data_base64: "SGk=", name: "a.png" }]);
});

test("text composition appends file references", () => {
  const attachments: ComposerAttachment[] = [
    { id: "1", name: "a.png", kind: "image", dataBase64: "SGk=" },
    { id: "2", name: "b.txt", kind: "file", path: "/tmp/b.txt" },
  ];
  expect(composeTextWithAttachments("look at this", attachments)).toBe(
    "look at this\n\n[File1] /tmp/b.txt",
  );
  expect(composeTextWithAttachments("", attachments)).toBe("[File1] /tmp/b.txt");
});

test("pasted file paths and slash tokens", () => {
  expect(pastedFilePath("/tmp/a.txt")).toBe("/tmp/a.txt");
  expect(pastedFilePath('"/tmp/My Notes.txt"')).toBe("/tmp/My Notes.txt");
  expect(pastedFilePath("hello world")).toBe(null);
  expect(slashTokenAt("hello /cle", 10)).toEqual({ start: 6, end: 10, query: "cle" });
  expect(filterSlashCommands("cle").map((c) => c.command)).toContain("clear");
  expect(filterSlashCommands("new").map((c) => c.command)).toContain("new");
});
