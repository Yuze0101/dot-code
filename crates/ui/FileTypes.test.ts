import { expect, test } from "nsh/test";
import {
  detectFileType,
  FILE_TYPES,
  fileLanguage,
  languageLabel,
  type FileType,
} from "./src/file-types";

test("detects every file type category and common names", () => {
  const cases: [string, boolean, FileType][] = [
    ["src", true, "folder"],
    ["src/main.rs", false, "rust"],
    ["src/app.ts", false, "ts"],
    ["src/types.d.ts", false, "ts"],
    ["src/App.tsx", false, "tsx"],
    ["src/util.js", false, "js"],
    ["src/Widget.jsx", false, "jsx"],
    ["package.json", false, "json"],
    ["Cargo.toml", false, "toml"],
    ["config.yml", false, "yaml"],
    ["README.md", false, "md"],
    ["README", false, "md"],
    ["CHANGELOG", false, "md"],
    ["LICENSE", false, "text"],
    ["theme.css", false, "css"],
    ["theme.scss", false, "scss"],
    ["index.html", false, "html"],
    ["config.xml", false, "xml"],
    ["icon.svg", false, "image"],
    ["scripts/run.sh", false, "shell"],
    ["tool.py", false, "python"],
    ["main.go", false, "go"],
    ["Main.java", false, "java"],
    ["Main.kt", false, "kotlin"],
    ["App.swift", false, "swift"],
    ["main.c", false, "c"],
    ["main.cpp", false, "cpp"],
    ["Program.cs", false, "csharp"],
    ["app.rb", false, "ruby"],
    ["index.php", false, "php"],
    ["init.lua", false, "lua"],
    ["flake.nix", false, "nix"],
    ["analysis.R", false, "r"],
    ["App.vue", false, "code"],
    ["schema.graphql", false, "code"],
    ["query.sql", false, "sql"],
    ["notes.txt", false, "text"],
    ["run.log", false, "text"],
    ["change.diff", false, "text"],
    ["assets/shot.png", false, "image"],
    ["song.flac", false, "audio"],
    ["clip.mp4", false, "video"],
    ["font.woff2", false, "font"],
    ["module.wasm", false, "binary"],
    ["docs/guide.pdf", false, "pdf"],
    ["report.docx", false, "document"],
    ["data/table.csv", false, "csv"],
    ["data/table.xlsx", false, "csv"],
    ["release/archive.tar.gz", false, "archive"],
    ["Cargo.lock", false, "lock"],
    ["package-lock.json", false, "lock"],
    ["pnpm-lock.yaml", false, "lock"],
    [".env", false, "config"],
    [".env.local", false, "config"],
    ["Dockerfile", false, "config"],
    ["justfile", false, "config"],
    [".gitignore", false, "config"],
    ["mystery.xyz", false, "unknown"],
  ];
  for (const [path, directory, expected] of cases) {
    expect(detectFileType(path, directory)).toBe(expected);
  }
});

test("maps every file type to labels, icons and preview languages", () => {
  const types: FileType[] = [
    "folder",
    "rust",
    "ts",
    "tsx",
    "js",
    "jsx",
    "json",
    "toml",
    "yaml",
    "md",
    "css",
    "scss",
    "html",
    "xml",
    "shell",
    "python",
    "go",
    "java",
    "kotlin",
    "swift",
    "c",
    "cpp",
    "csharp",
    "ruby",
    "php",
    "lua",
    "nix",
    "r",
    "sql",
    "code",
    "text",
    "image",
    "audio",
    "video",
    "font",
    "binary",
    "pdf",
    "document",
    "csv",
    "archive",
    "lock",
    "config",
    "unknown",
  ];
  for (const type of types) {
    expect(FILE_TYPES[type].type).toBe(type);
    expect(FILE_TYPES[type].label.length).toBeGreaterThan(0);
    expect(FILE_TYPES[type].icon.length).toBeGreaterThan(0);
  }
  expect(fileLanguage("src/main.rs")).toBe("rust");
  expect(fileLanguage("src/App.tsx")).toBe("tsx");
  expect(fileLanguage("src/app.ts")).toBe("typescript");
  expect(fileLanguage("src/util.js")).toBe("javascript");
  expect(fileLanguage("package.json")).toBe("json");
  expect(fileLanguage("Cargo.toml")).toBe("toml");
  expect(fileLanguage("config.yml")).toBe("yaml");
  expect(fileLanguage("README.md")).toBe("markdown");
  expect(fileLanguage("theme.scss")).toBe("scss");
  expect(fileLanguage("index.html")).toBe("html");
  expect(fileLanguage("config.xml")).toBe("xml");
  expect(fileLanguage("scripts/run.sh")).toBe("shell");
  expect(fileLanguage("tool.py")).toBe("python");
  expect(fileLanguage("main.go")).toBe("go");
  expect(fileLanguage("Main.java")).toBe("java");
  expect(fileLanguage("Main.kt")).toBe("kotlin");
  expect(fileLanguage("App.vue")).toBe("vue");
  expect(fileLanguage("script.ps1")).toBe("powershell");
  expect(fileLanguage("run.bat")).toBe("batch");
  expect(fileLanguage("schema.graphql")).toBe("graphql");
  expect(fileLanguage("Dockerfile")).toBe("dockerfile");
  expect(fileLanguage("Makefile")).toBe("make");
  expect(fileLanguage("query.sql")).toBe("sql");
  expect(fileLanguage("notes.txt")).toBeNull();
  expect(fileLanguage("Cargo.lock")).toBeNull();
  expect(fileLanguage("src", true)).toBeNull();
  expect(languageLabel("rust")).toBe("Rust");
  expect(languageLabel("tsx")).toBe("TSX");
  expect(languageLabel("java")).toBe("Java");
  expect(languageLabel("vue")).toBe("Vue");
  expect(languageLabel("dockerfile")).toBe("Dockerfile");
  expect(languageLabel(null)).toBe("Plain text");
});
