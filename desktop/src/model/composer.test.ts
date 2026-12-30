import { expect, test } from "nsh/test";
import {
  attachmentFromUri,
  bytesToBase64,
  composeTextWithAttachments,
  fileNameOf,
  fileUrlToPath,
  commandHelpText,
  filterSlashCommands,
  findSlashCommand,
  isImageFile,
  parseSlashCommand,
  parseWindowSize,
  pastedFilePath,
  slashTokenAt,
  suggestCommand,
  swarmTaskPrompt,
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
  expect(filterSlashCommands("cle").map((c) => c.name)).toContain("clear");
  expect(filterSlashCommands("new").map((c) => c.name)).toContain("new");
});


test("desktop slash command table mirrors the TUI commands and aliases", () => {
  expect(findSlashCommand("?")?.name).toBe("help");
  expect(findSlashCommand("ls")?.name).toBe("sessions");
  expect(findSlashCommand("resume")?.name).toBe("sessions");
  expect(findSlashCommand("search")?.name).toBe("find");
  expect(findSlashCommand("delete")?.name).toBe("rm");
  expect(findSlashCommand("reload")?.name).toBe("refresh");
  expect(findSlashCommand("restart-daemon")?.name).toBe("restart");
  expect(findSlashCommand("exit")?.name).toBe("quit");
  expect(findSlashCommand("q")?.name).toBe("quit");
  expect(findSlashCommand("context")?.description).toContain("transcript items");
  expect(findSlashCommand("window")?.takesArg).toBe(true);
  expect(findSlashCommand("rename")?.takesArg).toBe(true);
  expect(findSlashCommand("drop")?.takesArg).toBe(false);
  expect(commandHelpText()).toContain("/sessions [id|prefix] (alias /resume, /ls)");
});

test("slash parsing strips aliases and trims arguments", () => {
  expect(parseSlashCommand("/ls abc")).toEqual({
    command: "ls",
    rest: "abc",
    spec: findSlashCommand("ls"),
  });
  expect(parseSlashCommand("//window   200k").spec?.name).toBe("window");
  expect(parseSlashCommand("//window   200k").rest).toBe("200k");
  expect(parseSlashCommand("/")).toEqual({ command: "", rest: "", spec: undefined });
  expect(suggestCommand("clera")).toBe("clear");
  expect(swarmTaskPrompt("fix parser")).toContain("[/swarm] fix parser");
});

test("window sizes match the TUI k/m parsing rules", () => {
  expect(parseWindowSize("200000")).toBe(200000);
  expect(parseWindowSize("200k")).toBe(200000);
  expect(parseWindowSize("128K")).toBe(128000);
  expect(parseWindowSize("1m")).toBe(1000000);
  expect(parseWindowSize("1.5m")).toBe(1500000);
  expect(parseWindowSize("")).toBe(null);
  expect(parseWindowSize("0")).toBe(null);
  expect(parseWindowSize("-1")).toBe(null);
  expect(parseWindowSize("k")).toBe(null);
  expect(parseWindowSize("1.2.3m")).toBe(null);
  expect(parseWindowSize("abc")).toBe(null);
  expect(parseWindowSize("1e5")).toBe(null);
});
