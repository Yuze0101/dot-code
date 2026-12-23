import { t } from "nsh/i18n";

export interface LoopbackOrigin {
  hostname: string;
  port: string;
}

function isLoopbackHost(hostname: string): boolean {
  return hostname === "localhost" || hostname === "127.0.0.1";
}

function otherLoopbackHost(hostname: string): string {
  return hostname === "localhost" ? "127.0.0.1" : "localhost";
}

function effectivePort(url: URL): string {
  return url.port || (url.protocol === "https:" ? "443" : "80");
}

export function currentPreviewOrigin(): LoopbackOrigin | null {
  const candidate: unknown = Reflect.get(globalThis, "location");
  if (!candidate || typeof candidate !== "object") {
    return null;
  }
  if (
    !("protocol" in candidate) ||
    typeof candidate.protocol !== "string" ||
    !("hostname" in candidate) ||
    typeof candidate.hostname !== "string"
  ) {
    return null;
  }
  const portValue = "port" in candidate && typeof candidate.port === "string" ? candidate.port : "";
  if (candidate.protocol !== "http:" && candidate.protocol !== "https:") {
    return null;
  }
  const hostname = candidate.hostname.toLowerCase();
  if (!isLoopbackHost(hostname)) {
    return null;
  }
  const port =
    portValue.length > 0
      ? portValue
      : candidate.protocol === "https:"
        ? "443"
        : "80";
  return { hostname, port };
}

export function normalizePreviewUrl(
  raw: string,
  own: LoopbackOrigin | null = currentPreviewOrigin(),
): string {
  const typed = raw.trim() || "localhost:3000";
  const withScheme = /^[a-z]+:\/\//i.test(typed) ? typed : `http://${typed}`;
  let url: URL;
  try {
    url = new URL(withScheme);
  } catch {
    throw new Error(t("drawer.preview.error.invalid_address"));
  }
  if (url.protocol !== "http:" && url.protocol !== "https:") {
    throw new Error(t("drawer.preview.error.scheme"));
  }
  if (!isLoopbackHost(url.hostname.toLowerCase())) {
    throw new Error(t("drawer.preview.error.host"));
  }
  if (url.username || url.password) {
    throw new Error(t("drawer.preview.error.credentials"));
  }
  if (own && effectivePort(url) === own.port) {
    throw new Error(t("drawer.preview.error.own_port"));
  }
  if (own) {
    url.hostname = otherLoopbackHost(own.hostname);
  }
  return url.href;
}

export function previewHostOf(href: string): string | null {
  try {
    const url = new URL(href);
    const hostname = url.hostname.toLowerCase();
    return isLoopbackHost(hostname) ? hostname : null;
  } catch {
    return null;
  }
}

export function previewNavigationAllowed(
  href: string,
  own: LoopbackOrigin | null = currentPreviewOrigin(),
): boolean {
  if (href.startsWith("about:")) {
    return true;
  }
  let url: URL;
  try {
    url = new URL(href);
  } catch {
    return false;
  }
  if (url.protocol !== "http:" && url.protocol !== "https:") {
    return false;
  }
  if (!isLoopbackHost(url.hostname.toLowerCase())) {
    return false;
  }
  if (url.username || url.password) {
    return false;
  }
  if (own && effectivePort(url) === own.port) {
    return false;
  }
  return true;
}
