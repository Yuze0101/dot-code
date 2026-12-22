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
    ["theme.css", false, "css"],
    ["theme.scss", false, "scss"],
    ["index.html", false, "html"],
    ["icon.svg", false, "html"],
    ["scripts/run.sh", false, "shell"],
    ["tool.py", false, "python"],
    ["main.go", false, "go"],
    ["query.sql", false, "sql"],
    ["assets/shot.png", false, "image"],
    ["docs/guide.pdf", false, "pdf"],
    ["data/table.csv", false, "csv"],
    ["release/archive.tar.gz", false, "archive"],
    ["Cargo.lock", false, "lock"],
    ["package-lock.json", false, "lock"],
    ["pnpm-lock.yaml", false, "lock"],
    [".env", false, "config"],
    [".env.local", false, "config"],
    ["Dockerfile", false, "config"],
    [".gitignore", false, "config"],
    ["notes.txt", false, "unknown"],
    ["mystery.bin", false, "unknown"],
  ];
  for (const [path, directory, expected] of cases) {
    expect(detectFileType(path, directory)).toBe(expected);
  }
});

test("maps every file type to labels and preview languages", () => {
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
    "shell",
    "python",
    "go",
    "sql",
    "image",
    "pdf",
    "csv",
    "archive",
    "lock",
    "config",
    "unknown",
  ];
  for (const type of types) {
    expect(FILE_TYPES[type].type).toBe(type);
    expect(FILE_TYPES[type].label.length).toBeGreaterThan(0);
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
  expect(fileLanguage("scripts/run.sh")).toBe("shell");
  expect(fileLanguage("tool.py")).toBe("python");
  expect(fileLanguage("main.go")).toBe("go");
  expect(fileLanguage("query.sql")).toBe("sql");
  expect(fileLanguage("Cargo.lock")).toBeNull();
  expect(fileLanguage("src", true)).toBeNull();
  expect(languageLabel("rust")).toBe("Rust");
  expect(languageLabel("tsx")).toBe("TSX");
  expect(languageLabel(null)).toBe("Plain text");
});
