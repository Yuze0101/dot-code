import type { WireImage } from "../store/daemon";

/** Capabilities from core::images: 8 images per message, 20 MB input / 4 MB prepared. */
export const MAX_IMAGES = 8;
export const MAX_IMAGE_INPUT_BYTES = 20 * 1024 * 1024;
const MAX_FILE_BYTES = 4 * 1024 * 1024;

export interface ComposerAttachment {
  id: string;
  name: string;
  kind: "image" | "file";
  /** Preview for image chips (`data:` URL). */
  previewUrl?: string;
  /** Local path for file references (file:// URIs, pasted/dropped paths). */
  path?: string;
  /** Base64 image bytes sent as WireImage. */
  dataBase64?: string;
  size?: number;
}

export interface ComposerSlashCommand {
  id: string;
  command: string;
  label: string;
  description: string;
  /** Handled directly by the desktop client rather than sent to the model. */
  local?: boolean;
}

export const SLASH_COMMANDS: ComposerSlashCommand[] = [
  { id: "help", command: "help", label: "Help", description: "show available commands and shortcuts" },
  { id: "new", command: "new", label: "New thread", description: "start a fresh thread", local: true },
  { id: "sessions", command: "sessions", label: "Sessions", description: "switch or manage threads (alias /ls)", local: true },
  { id: "model", command: "model", label: "Model", description: "pick a model (also in the composer footer)" },
  { id: "effort", command: "effort", label: "Effort", description: "set reasoning effort (also in the composer footer)" },
  { id: "tool", command: "tool", label: "Tool", description: "pick code mode auto/bash/javascript/sql" },
  { id: "clear", command: "clear", label: "Clear context", description: "clear the current thread context", local: true },
  { id: "restore", command: "restore", label: "Restore context", description: "restore cleared context", local: true },
  { id: "stats", command: "stats", label: "Stats", description: "show token usage and cost" },
  { id: "find", command: "find", label: "Find", description: "search in the current thread" },
  { id: "peers", command: "peers", label: "Peers", description: "show active sessions in this workspace" },
  { id: "jobs", command: "jobs", label: "Jobs", description: "show managed jobs", local: true },
  { id: "swarm", command: "swarm", label: "Swarm", description: "delegate a task to parallel sub-workers" },
  { id: "run", command: "run", label: "Run", description: "run a code cell directly (/run <tool> <code>)" },
  { id: "refresh", command: "refresh", label: "Refresh", description: "refresh threads and the model catalog", local: true },
  { id: "quit", command: "quit", label: "Quit", description: "close the app", local: true },
];

const IMAGE_EXTENSIONS = /\.(png|jpe?g|gif|webp)$/i;
const IMAGE_MIMES = new Set(["image/png", "image/jpeg", "image/gif", "image/webp"]);
const AUDIO_MIMES = new Set([
  "audio/mpeg", "audio/mp3", "audio/wav", "audio/x-wav", "audio/ogg", "audio/webm", "audio/flac", "audio/aac", "audio/mp4",
]);
const AUDIO_EXTENSIONS = /\.(mp3|wav|ogg|flac|aac|m4a)$/i;

let nextAttachmentId = 0;

function makeId(): string {
  nextAttachmentId += 1;
  return "att-" + nextAttachmentId;
}

/** Convert bytes to base64 without overflowing the call stack on large images. */
export function bytesToBase64(bytes: Uint8Array): string {
  const chunk = 0x8000;
  let out = "";
  for (let i = 0; i < bytes.length; i += chunk) {
    out += String.fromCharCode(...bytes.subarray(i, i + chunk));
  }
  return btoa(out);
}

export function formatBytes(bytes: number): string {
  if (bytes < 1024) return bytes + " B";
  if (bytes < 1024 * 1024) return Math.round(bytes / 1024) + " KB";
  return (bytes / (1024 * 1024)).toFixed(1) + " MB";
}

export function isImageFile(name: string, mime?: string): boolean {
  return (mime ? IMAGE_MIMES.has(mime.toLowerCase()) : false) || IMAGE_EXTENSIONS.test(name);
}

export function isAudioFile(name: string, mime?: string): boolean {
  return (mime ? AUDIO_MIMES.has(mime.toLowerCase()) : false) || AUDIO_EXTENSIONS.test(name);
}

/** Decode a `file:` URL's pathname to a local filesystem path. */
export function fileUrlToPath(uri: string): string | null {
  if (!uri.startsWith("file://")) return null;
  try {
    const url = new URL(uri);
    let path = decodeURIComponent(url.pathname);
    if (url.hostname && url.hostname !== "localhost") {
      path = "//" + url.hostname + path;
    }
    return /^\/[A-Za-z]:[\\/]/.test(path) ? path.slice(1) : path;
  } catch {
    return null;
  }
}

export function fileNameOf(path: string): string {
  const parts = path.split(/[\\/]/).filter(Boolean);
  return parts.length ? parts[parts.length - 1] : path;
}

/** Turn a plain absolute path or `file:` URI into a file/image attachment. */
export function attachmentFromUri(uri: string): ComposerAttachment | null {
  const path = fileUrlToPath(uri) ?? uri;
  if (!path || (!path.startsWith("/") && !/^[A-Za-z]:[\\/]/.test(path))) return null;
  const name = fileNameOf(path);
  return {
    id: makeId(),
    name,
    kind: IMAGE_EXTENSIONS.test(name) ? "image" : "file",
    path,
  };
}

/** Normalize an NSH `File` from paste/drop/picker into a composer chip. */
export async function attachmentFromFile(file: File): Promise<ComposerAttachment> {
  const name = file.name || "pasted-image";
  const mime = file.type.toLowerCase();
  const image = isImageFile(name, mime);
  if (image) {
    if (file.size > MAX_IMAGE_INPUT_BYTES) {
      throw new Error(`Image ${name} is too large (max 20 MB)`);
    }
    const bytes = new Uint8Array(await file.arrayBuffer());
    const base64 = bytesToBase64(bytes);
    const previewMime = mime.startsWith("image/") ? mime : "image/png";
    return {
      id: makeId(),
      name,
      kind: "image",
      previewUrl: `data:${previewMime};base64,${base64}`,
      dataBase64: base64,
      size: bytes.length,
    };
  }
  if (file.size > MAX_FILE_BYTES) {
    throw new Error(`File ${name} is too large (max 4 MB)`);
  }
  return {
    id: makeId(),
    name,
    kind: "file",
    size: file.size,
  };
}

/** Read an image path via `fs/promises`, returning an inline image attachment. */
export async function attachmentFromImagePath(path: string): Promise<ComposerAttachment> {
  const { readFile } = await import("fs/promises");
  const bytes = await readFile(path);
  if (bytes.length > MAX_IMAGE_INPUT_BYTES) {
    throw new Error("Image is too large (max 20 MB)");
  }
  const name = fileNameOf(path);
  const base64 = bytesToBase64(bytes);
  const lower = name.toLowerCase();
  const mime = lower.endsWith(".jpg") || lower.endsWith(".jpeg")
    ? "image/jpeg"
    : lower.endsWith(".gif")
      ? "image/gif"
      : lower.endsWith(".webp")
        ? "image/webp"
        : "image/png";
  return {
    id: makeId(),
    name,
    kind: "image",
    path,
    previewUrl: `data:${mime};base64,${base64}`,
    dataBase64: base64,
    size: bytes.length,
  };
}

/** Convert a clipboard image URL (`Clipboard.readImage`) into an image attachment. */
export async function attachmentFromClipboardImage(url: string): Promise<ComposerAttachment> {
  const response = await fetch(url);
  const bytes = new Uint8Array(await response.arrayBuffer());
  if (bytes.length > MAX_IMAGE_INPUT_BYTES) {
    throw new Error("Clipboard image is too large (max 20 MB)");
  }
  const base64 = bytesToBase64(bytes);
  const mime = response.headers.get("content-type")?.split(";")[0] || "image/png";
  return {
    id: makeId(),
    name: "clipboard.png",
    kind: "image",
    previewUrl: `data:${mime};base64,${base64}`,
    dataBase64: base64,
    size: bytes.length,
  };
}

/** Wire images sent with submit_turn / queue_message (host re-validates them). */
export function wireImages(attachments: ReadonlyArray<ComposerAttachment>): WireImage[] {
  return attachments
    .filter((item) => item.kind === "image" && item.dataBase64)
    .slice(0, MAX_IMAGES)
    .map((item) => ({
      data_base64: item.dataBase64!,
      name: item.name,
    }));
}

/** Compose the user text with file references, matching the TUI's [FileN] tokens. */
export function composeTextWithAttachments(
  text: string,
  attachments: ReadonlyArray<ComposerAttachment>,
): string {
  const files = attachments.filter((item) => item.kind === "file");
  if (!files.length) return text;
  const refs = files.map((item, index) => {
    const path = item.path ?? item.name;
    return "[File" + (index + 1) + "] " + path;
  });
  return text.trim() ? text + "\n\n" + refs.join("\n") : refs.join("\n");
}

/** Parse a single absolute path pasted as text (file manager copy path). */
export function pastedFilePath(text: string): string | null {
  let trimmed = text.trim();
  if (trimmed.startsWith('"') && trimmed.endsWith('"') && trimmed.length > 1) {
    trimmed = trimmed.slice(1, -1).trim();
  }
  if (!trimmed || !trimmed.startsWith("/") && !/^[A-Za-z]:[\\/]/.test(trimmed)) return null;
  return trimmed;
}

/** Visually formatted chip size label. */
export function attachmentLabel(item: ComposerAttachment): string {
  return item.size !== undefined ? formatBytes(item.size) : item.kind === "image" ? "Image" : "File";
}

/** Keep the slash token range for the composer menu. */
export function slashTokenAt(value: string, caret: number): { start: number; end: number; query: string } | null {
  const before = value.slice(0, Math.min(Math.max(0, caret), value.length));
  const match = before.match(/(?:^|\s)\/([^\s/@]*)$/);
  if (!match) return null;
  const query = match[1] ?? "";
  return { start: before.length - query.length - 1, end: before.length, query };
}

export function filterSlashCommands(query: string): ComposerSlashCommand[] {
  const q = query.toLowerCase();
  return SLASH_COMMANDS.filter(
    (cmd) =>
      cmd.command.toLowerCase().includes(q) ||
      cmd.label.toLowerCase().includes(q) ||
      cmd.description.toLowerCase().includes(q),
  );
}
