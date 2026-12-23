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
  | "xml"
  | "shell"
  | "python"
  | "go"
  | "java"
  | "kotlin"
  | "swift"
  | "c"
  | "cpp"
  | "csharp"
  | "ruby"
  | "php"
  | "lua"
  | "nix"
  | "r"
  | "sql"
  | "code"
  | "text"
  | "image"
  | "audio"
  | "video"
  | "font"
  | "binary"
  | "pdf"
  | "document"
  | "csv"
  | "archive"
  | "lock"
  | "config"
  | "unknown";

export interface FileTypeDescriptor {
  type: FileType;
  label: string;
  icon: string;
  language: string | null;
}

export const FILE_TYPES: Record<FileType, FileTypeDescriptor> = {
  folder: { type: "folder", label: "Folder", icon: "folder", language: null },
  rust: { type: "rust", label: "Rust", icon: "code", language: "rust" },
  ts: { type: "ts", label: "TypeScript", icon: "file-text", language: "typescript" },
  tsx: { type: "tsx", label: "TSX", icon: "react", language: "tsx" },
  js: { type: "js", label: "JavaScript", icon: "script", language: "javascript" },
  jsx: { type: "jsx", label: "JSX", icon: "react-solid", language: "jsx" },
  json: { type: "json", label: "JSON", icon: "braces", language: "json" },
  toml: { type: "toml", label: "TOML", icon: "sliders", language: "toml" },
  yaml: { type: "yaml", label: "YAML", icon: "list-box", language: "yaml" },
  md: { type: "md", label: "Markdown", icon: "book-open", language: "markdown" },
  css: { type: "css", label: "CSS", icon: "brush", language: "css" },
  scss: { type: "scss", label: "SCSS", icon: "pipette", language: "scss" },
  html: { type: "html", label: "HTML", icon: "brackets-angle", language: "html" },
  xml: { type: "xml", label: "XML", icon: "brackets", language: "xml" },
  shell: { type: "shell", label: "Shell", icon: "terminal", language: "shell" },
  python: { type: "python", label: "Python", icon: "snake", language: "python" },
  go: { type: "go", label: "Go", icon: "cpu", language: "go" },
  java: { type: "java", label: "Java", icon: "coffee", language: "java" },
  kotlin: { type: "kotlin", label: "Kotlin", icon: "letter-k", language: "kotlin" },
  swift: { type: "swift", label: "Swift", icon: "code", language: "swift" },
  c: { type: "c", label: "C", icon: "code", language: "c" },
  cpp: { type: "cpp", label: "C++", icon: "code", language: "cpp" },
  csharp: { type: "csharp", label: "C#", icon: "code", language: "csharp" },
  ruby: { type: "ruby", label: "Ruby", icon: "diamond-gem", language: "ruby" },
  php: { type: "php", label: "PHP", icon: "code", language: "php" },
  lua: { type: "lua", label: "Lua", icon: "moon", language: "lua" },
  nix: { type: "nix", label: "Nix", icon: "snowflake", language: "nix" },
  r: { type: "r", label: "R", icon: "chart-line", language: "r" },
  sql: { type: "sql", label: "SQL", icon: "database", language: "sql" },
  code: { type: "code", label: "Code", icon: "code", language: null },
  text: { type: "text", label: "Text", icon: "file-text", language: null },
  image: { type: "image", label: "Image", icon: "image", language: null },
  audio: { type: "audio", label: "Audio", icon: "music", language: null },
  video: { type: "video", label: "Video", icon: "video", language: null },
  font: { type: "font", label: "Font", icon: "text-cursor", language: null },
  binary: { type: "binary", label: "Binary", icon: "binary", language: null },
  pdf: { type: "pdf", label: "PDF", icon: "note", language: null },
  document: { type: "document", label: "Document", icon: "notebook", language: null },
  csv: { type: "csv", label: "Spreadsheet", icon: "grid-2x2-2", language: null },
  archive: { type: "archive", label: "Archive", icon: "archive", language: null },
  lock: { type: "lock", label: "Lockfile", icon: "lock", language: null },
  config: { type: "config", label: "Config", icon: "settings-cog", language: null },
  unknown: { type: "unknown", label: "File", icon: "file", language: null },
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
  containerfile: true,
  makefile: true,
  "cmakelists.txt": true,
  jenkinsfile: true,
  justfile: true,
  procfile: true,
  brewfile: true,
  gemfile: true,
  rakefile: true,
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

const DOC_NAMES: Record<string, FileType> = {
  readme: "md",
  changelog: "md",
  contributing: "md",
  license: "text",
  licence: "text",
};

const NAME_LANGUAGES: Record<string, string> = {
  dockerfile: "dockerfile",
  containerfile: "dockerfile",
  makefile: "make",
  "cmakelists.txt": "cmake",
  jenkinsfile: "groovy",
};

const EXTENSION_LANGUAGES: Record<string, string> = {
  vue: "vue",
  svelte: "svelte",
  astro: "astro",
  graphql: "graphql",
  graphqls: "graphql",
  gql: "graphql",
  proto: "protobuf",
  zig: "zig",
  zon: "zig",
  nim: "nim",
  ex: "elixir",
  exs: "elixir",
  erl: "erlang",
  hs: "haskell",
  scala: "scala",
  sc: "scala",
  sbt: "scala",
  dart: "dart",
  ml: "ocaml",
  mli: "ocaml",
  pl: "perl",
  pm: "perl",
  ps1: "powershell",
  bat: "batch",
  cmd: "batch",
  diff: "diff",
  patch: "diff",
};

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
  jsonl: "json",
  geojson: "json",
  webmanifest: "json",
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
  xhtml: "html",
  xml: "xml",
  xsd: "xml",
  xsl: "xml",
  xslt: "xml",
  xaml: "xml",
  plist: "xml",
  rss: "xml",
  atom: "xml",
  sh: "shell",
  bash: "shell",
  zsh: "shell",
  fish: "shell",
  ksh: "shell",
  ash: "shell",
  ps1: "shell",
  bat: "shell",
  cmd: "shell",
  py: "python",
  pyi: "python",
  pyw: "python",
  py3: "python",
  go: "go",
  java: "java",
  kt: "kotlin",
  kts: "kotlin",
  swift: "swift",
  c: "c",
  h: "c",
  cc: "cpp",
  cpp: "cpp",
  cxx: "cpp",
  "c++": "cpp",
  hpp: "cpp",
  hh: "cpp",
  hxx: "cpp",
  "h++": "cpp",
  ipp: "cpp",
  inl: "cpp",
  cs: "csharp",
  csx: "csharp",
  rb: "ruby",
  rake: "ruby",
  gemspec: "ruby",
  ru: "ruby",
  erb: "ruby",
  php: "php",
  phtml: "php",
  php3: "php",
  php4: "php",
  php5: "php",
  phps: "php",
  lua: "lua",
  nix: "nix",
  r: "r",
  sql: "sql",
  ddl: "sql",
  dml: "sql",
  vue: "code",
  svelte: "code",
  astro: "code",
  graphql: "code",
  graphqls: "code",
  gql: "code",
  proto: "code",
  zig: "code",
  zon: "code",
  nim: "code",
  ex: "code",
  exs: "code",
  erl: "code",
  hs: "code",
  scala: "code",
  sc: "code",
  sbt: "code",
  dart: "code",
  ml: "code",
  mli: "code",
  pl: "code",
  pm: "code",
  txt: "text",
  text: "text",
  log: "text",
  out: "text",
  diff: "text",
  patch: "text",
  rej: "text",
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
  heic: "image",
  svg: "image",
  mp3: "audio",
  wav: "audio",
  flac: "audio",
  ogg: "audio",
  m4a: "audio",
  aac: "audio",
  opus: "audio",
  mp4: "video",
  mov: "video",
  webm: "video",
  mkv: "video",
  avi: "video",
  m4v: "video",
  ttf: "font",
  otf: "font",
  woff: "font",
  woff2: "font",
  eot: "font",
  bin: "binary",
  exe: "binary",
  dll: "binary",
  so: "binary",
  dylib: "binary",
  o: "binary",
  a: "binary",
  wasm: "binary",
  class: "binary",
  jar: "binary",
  pdf: "pdf",
  doc: "document",
  docx: "document",
  odt: "document",
  rtf: "document",
  pages: "document",
  csv: "csv",
  tsv: "csv",
  xls: "csv",
  xlsx: "csv",
  ods: "csv",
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
  if (DOC_NAMES[name]) {
    return DOC_NAMES[name];
  }
  return EXTENSION_TYPES[extensionOf(name)] ?? "unknown";
}

export function fileTypeDescriptor(path: string, directory = false): FileTypeDescriptor {
  return FILE_TYPES[detectFileType(path, directory)];
}

export function fileLanguage(path: string, directory = false): string | null {
  if (directory) {
    return null;
  }
  const name = fileNameOf(path).toLowerCase();
  if (NAME_LANGUAGES[name]) {
    return NAME_LANGUAGES[name];
  }
  const extension = extensionOf(name);
  if (EXTENSION_LANGUAGES[extension]) {
    return EXTENSION_LANGUAGES[extension];
  }
  return fileTypeDescriptor(path).language;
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
    jsonc: "JSON",
    json5: "JSON",
    toml: "TOML",
    yaml: "YAML",
    yml: "YAML",
    markdown: "Markdown",
    md: "Markdown",
    css: "CSS",
    scss: "SCSS",
    sass: "Sass",
    less: "Less",
    html: "HTML",
    xml: "XML",
    shell: "Shell",
    bash: "Shell",
    sh: "Shell",
    zsh: "Shell",
    fish: "Shell",
    python: "Python",
    py: "Python",
    go: "Go",
    golang: "Go",
    java: "Java",
    kotlin: "Kotlin",
    kt: "Kotlin",
    swift: "Swift",
    c: "C",
    cpp: "C++",
    "c++": "C++",
    csharp: "C#",
    cs: "C#",
    ruby: "Ruby",
    rb: "Ruby",
    php: "PHP",
    lua: "Lua",
    nix: "Nix",
    r: "R",
    sql: "SQL",
    vue: "Vue",
    svelte: "Svelte",
    astro: "Astro",
    graphql: "GraphQL",
    gql: "GraphQL",
    protobuf: "Protocol Buffers",
    proto: "Protocol Buffers",
    zig: "Zig",
    nim: "Nim",
    elixir: "Elixir",
    erlang: "Erlang",
    haskell: "Haskell",
    scala: "Scala",
    dart: "Dart",
    ocaml: "OCaml",
    perl: "Perl",
    powershell: "PowerShell",
    batch: "Batch",
    dockerfile: "Dockerfile",
    make: "Makefile",
    cmake: "CMake",
    groovy: "Groovy",
    diff: "Diff",
  };
  return labels[normalized] ?? language;
}
