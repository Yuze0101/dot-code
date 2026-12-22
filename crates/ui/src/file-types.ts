import { t } from "nsh/i18n";

export type FileType =
  | "folder"
  | "rust"
  | "ts"
  | "tsx"
  | "js"
  | "jsx"
  | "json"
  | "toml"
  | "yaml"
  | "md"
  | "css"
  | "scss"
  | "html"
  | "shell"
  | "python"
  | "go"
  | "sql"
  | "image"
  | "pdf"
  | "csv"
  | "archive"
  | "lock"
  | "config"
  | "unknown";

export interface FileTypeDescriptor {
  type: FileType;
  label: string;
  language: string | null;
}

export const FILE_TYPES: Record<FileType, FileTypeDescriptor> = {
  folder: { type: "folder", label: "Folder", language: null },
  rust: { type: "rust", label: "Rust", language: "rust" },
  ts: { type: "ts", label: "TypeScript", language: "typescript" },
  tsx: { type: "tsx", label: "TSX", language: "tsx" },
  js: { type: "js", label: "JavaScript", language: "javascript" },
  jsx: { type: "jsx", label: "JSX", language: "jsx" },
  json: { type: "json", label: "JSON", language: "json" },
  toml: { type: "toml", label: "TOML", language: "toml" },
  yaml: { type: "yaml", label: "YAML", language: "yaml" },
  md: { type: "md", label: "Markdown", language: "markdown" },
  css: { type: "css", label: "CSS", language: "css" },
  scss: { type: "scss", label: "SCSS", language: "scss" },
  html: { type: "html", label: "HTML", language: "html" },
  shell: { type: "shell", label: "Shell", language: "shell" },
  python: { type: "python", label: "Python", language: "python" },
  go: { type: "go", label: "Go", language: "go" },
  sql: { type: "sql", label: "SQL", language: "sql" },
  image: { type: "image", label: "Image", language: null },
  pdf: { type: "pdf", label: "PDF", language: null },
  csv: { type: "csv", label: "CSV", language: null },
  archive: { type: "archive", label: "Archive", language: null },
  lock: { type: "lock", label: "Lockfile", language: null },
  config: { type: "config", label: "Config", language: null },
  unknown: { type: "unknown", label: "File", language: null },
};

const LOCK_FILES: Record<string, true> = {
  "cargo.lock": true,
  "package-lock.json": true,
  "npm-shrinkwrap.json": true,
  "pnpm-lock.yaml": true,
  "yarn.lock": true,
  "bun.lock": true,
  "bun.lockb": true,
  "poetry.lock": true,
  "pipfile.lock": true,
  "composer.lock": true,
  "gemfile.lock": true,
  "flake.lock": true,
  "pubspec.lock": true,
};

const CONFIG_FILES: Record<string, true> = {
  dockerfile: true,
  makefile: true,
  "cmakelists.txt": true,
  jenkinsfile: true,
  ".editorconfig": true,
  ".gitignore": true,
  ".gitattributes": true,
  ".dockerignore": true,
  ".npmrc": true,
  ".nvmrc": true,
  ".prettierrc": true,
  ".eslintrc": true,
  ".babelrc": true,
};

const CONFIG_PREFIXES = [".env.", ".prettierrc", ".eslintrc"];

const EXTENSION_TYPES: Record<string, FileType> = {
  rs: "rust",
  ts: "ts",
  mts: "ts",
  cts: "ts",
  tsx: "tsx",
  js: "js",
  mjs: "js",
  cjs: "js",
  jsx: "jsx",
  json: "json",
  jsonc: "json",
  json5: "json",
  toml: "toml",
  yaml: "yaml",
  yml: "yaml",
  md: "md",
  markdown: "md",
  mdx: "md",
  css: "css",
  scss: "scss",
  sass: "scss",
  less: "scss",
  html: "html",
  htm: "html",
  xml: "html",
  svg: "html",
  sh: "shell",
  bash: "shell",
  zsh: "shell",
  fish: "shell",
  ksh: "shell",
  py: "python",
  pyi: "python",
  pyw: "python",
  go: "go",
  sql: "sql",
  png: "image",
  jpg: "image",
  jpeg: "image",
  gif: "image",
  webp: "image",
  bmp: "image",
  ico: "image",
  avif: "image",
  tif: "image",
  tiff: "image",
  pdf: "pdf",
  csv: "csv",
  tsv: "csv",
  zip: "archive",
  tar: "archive",
  gz: "archive",
  tgz: "archive",
  bz2: "archive",
  xz: "archive",
  "7z": "archive",
  rar: "archive",
  zst: "archive",
  lock: "lock",
  ini: "config",
  cfg: "config",
  conf: "config",
  properties: "config",
};

export function fileNameOf(path: string): string {
  const parts = path.replace(/\\/g, "/").split("/").filter((part) => part.length > 0);
  return parts.length > 0 ? parts[parts.length - 1] : path;
}

export function extensionOf(path: string): string {
  const name = fileNameOf(path).toLowerCase();
  if (!name) {
    return "";
  }
  if (name.startsWith(".") && !name.slice(1).includes(".")) {
    return name.slice(1);
  }
  const dot = name.lastIndexOf(".");
  return dot < 0 ? "" : name.slice(dot + 1);
}

function isConfigFile(name: string): boolean {
  if (name === ".env" || CONFIG_FILES[name] === true) {
    return true;
  }
  return CONFIG_PREFIXES.some((prefix) => name.startsWith(prefix));
}

export function detectFileType(path: string, directory = false): FileType {
  if (directory) {
    return "folder";
  }
  const name = fileNameOf(path).toLowerCase();
  if (!name) {
    return "unknown";
  }
  if (LOCK_FILES[name] === true || name.endsWith(".lock") || name.endsWith(".lockb")) {
    return "lock";
  }
  if (isConfigFile(name)) {
    return "config";
  }
  if (name.endsWith(".d.ts")) {
    return "ts";
  }
  return EXTENSION_TYPES[extensionOf(name)] ?? "unknown";
}

export function fileTypeDescriptor(path: string, directory = false): FileTypeDescriptor {
  return FILE_TYPES[detectFileType(path, directory)];
}

export function fileLanguage(path: string, directory = false): string | null {
  return fileTypeDescriptor(path, directory).language;
}

export function languageLabel(language: string | null): string {
  if (!language) {
    return t("components.code_preview.plain_text");
  }
  const normalized = language.toLowerCase();
  const labels: Record<string, string> = {
    rust: "Rust",
    typescript: "TypeScript",
    ts: "TypeScript",
    tsx: "TSX",
    javascript: "JavaScript",
    js: "JavaScript",
    jsx: "JSX",
    json: "JSON",
    toml: "TOML",
    yaml: "YAML",
    yml: "YAML",
    markdown: "Markdown",
    md: "Markdown",
    css: "CSS",
    scss: "SCSS",
    html: "HTML",
    xml: "XML",
    shell: "Shell",
    bash: "Shell",
    sh: "Shell",
    python: "Python",
    go: "Go",
    sql: "SQL",
  };
  return labels[normalized] ?? language;
}
