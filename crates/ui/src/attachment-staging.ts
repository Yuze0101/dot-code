import type { WorkbenchClient } from "./workspace-types";

export const MAX_STAGE_BYTES = 20_000_000;

const stagedPaths = new Set<string>();

export function normalizeAttachmentPath(path: string): string {
  return path
    .replace(/\\/g, "/")
    .replace(/\/+/g, "/")
    .replace(/^\/private\/(var|tmp|etc)\//, "/$1/");
}

export function sanitizeAttachmentName(name: string, fallback = "file"): string {
  const base = String(name || "").split(/[/\\]/).pop() ?? "";
  const cleaned = base
    .replace(/[^A-Za-z0-9._ -]/g, "_")
    .replace(/^\.+/, "")
    .trim();
  if (!cleaned) {
    return fallback;
  }
  return cleaned.length > 100 ? cleaned.slice(0, 100) : cleaned;
}

export function extensionForMime(mime: string): string {
  const normalized = mime.toLowerCase();
  if (normalized.includes("jpeg") || normalized.includes("jpg")) {
    return ".jpg";
  }
  if (normalized.includes("gif")) {
    return ".gif";
  }
  if (normalized.includes("webp")) {
    return ".webp";
  }
  if (normalized.includes("pdf")) {
    return ".pdf";
  }
  return ".png";
}

export function stagedNameFor(name: string, mime = "", fallback = "file"): string {
  let safe = sanitizeAttachmentName(name, fallback);
  if (!/\.[A-Za-z0-9]{1,8}$/.test(safe) && mime.startsWith("image/")) {
    safe += extensionForMime(mime);
  }
  return safe;
}

export function rememberStagedAttachment(path: string): void {
  if (path) {
    stagedPaths.add(normalizeAttachmentPath(path));
  }
}

export function isStagedAttachmentPath(path: string): boolean {
  return stagedPaths.has(normalizeAttachmentPath(path));
}

function encodeBase64(bytes: Uint8Array): string {
  return Buffer.from(bytes).toString("base64");
}

export interface StageAttachmentResult {
  ok: boolean;
  path?: string;
  error?: string;
}

export function stageAttachmentBytes(
  client: WorkbenchClient,
  name: string,
  bytes: Uint8Array,
  mime = "",
  fallback = "file",
): StageAttachmentResult {
  if (bytes.byteLength > MAX_STAGE_BYTES) {
    return { ok: false, error: "attachment_too_large" };
  }
  if (!client.stageAttachment) {
    return { ok: false, error: "stage_unavailable" };
  }
  let raw = "";
  try {
    raw = client.stageAttachment(stagedNameFor(name, mime, fallback), encodeBase64(bytes));
  } catch (error) {
    return {
      ok: false,
      error: error instanceof Error ? error.message : String(error),
    };
  }
  let parsed: { ok?: boolean; path?: string; error?: string } | null = null;
  try {
    parsed = JSON.parse(raw) as { ok?: boolean; path?: string; error?: string };
  } catch {
    parsed = null;
  }
  if (parsed?.ok && parsed.path) {
    rememberStagedAttachment(parsed.path);
    return { ok: true, path: parsed.path };
  }
  return { ok: false, error: parsed?.error ?? "stage_failed" };
}

export function discardStagedAttachment(client: WorkbenchClient, path: string): void {
  stagedPaths.delete(normalizeAttachmentPath(path));
  try {
    client.discardAttachment?.(path);
  } catch {
    void 0;
  }
}
