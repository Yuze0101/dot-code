import { expect, test } from "nsh/test";
import { highlightCode, highlightLanguage, type CodeLine } from "./src/code-highlight";
import {
  detectFileType,
  FILE_TYPES,
  fileIconName,
  fileLanguage,
  fileTerminalGlyph,
  type FileType,
} from "./src/file-types";

function tokenKind(lines: CodeLine[], text: string): string | null {
  for (const line of lines) {
    for (const token of line) {
      if (token.text === text) {
        return token.kind;
      }
    }
  }
  return null;
}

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

test("maps distinct icons, terminal glyphs and languages", () => {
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
  const icons = types.map((type) => FILE_TYPES[type].icon);
  for (let index = 0; index < icons.length; index += 1) {
    expect(icons.indexOf(icons[index])).toBe(index);
  }
  for (const type of types) {
    const glyph = FILE_TYPES[type].glyph;
    expect(glyph.length).toBeGreaterThan(0);
    expect(glyph.length).toBeLessThanOrEqual(2);
    expect(/[\u2800-\u28ff]/u.test(glyph)).toBe(false);
  }
  expect(fileIconName("src/main.rs")).toBe("code");
  expect(fileIconName("src", true)).toBe("folder");
  expect(fileTerminalGlyph("src/main.rs")).toBe("RS");
  expect(fileTerminalGlyph("README.md")).toBe("MD");
  expect(fileLanguage("src/App.tsx")).toBe("tsx");
  expect(fileLanguage("package.json")).toBe("json");
  expect(fileLanguage("Cargo.lock")).toBeNull();
  expect(highlightLanguage("rs")).toBe("rust");
  expect(highlightLanguage("TSX")).toBe("tsx");
  expect(highlightLanguage("unknown-lang")).toBeNull();
});

test("highlights keywords, strings, comments and markup per language", () => {
  const rust = highlightCode(
    'fn main() {\n    let value: u32 = 42; // note\n    println!("hi");\n}',
    "rust",
  );
  expect(tokenKind(rust, "fn")).toBe("keyword");
  expect(tokenKind(rust, "42")).toBe("number");
  expect(tokenKind(rust, "// note")).toBe("comment");
  expect(tokenKind(rust, '"hi"')).toBe("string");

  const ts = highlightCode("export const next = 2; /* comment */", "typescript");
  expect(tokenKind(ts, "export")).toBe("keyword");
  expect(tokenKind(ts, "const")).toBe("keyword");
  expect(tokenKind(ts, "/* comment */")).toBe("comment");

  const json = highlightCode('{"key": true, "count": 3}', "json");
  expect(tokenKind(json, '"key"')).toBe("attribute");
  expect(tokenKind(json, "true")).toBe("constant");
  expect(tokenKind(json, "3")).toBe("number");

  const html = highlightCode('<div class="box">Hello</div>', "html");
  expect(tokenKind(html, "div")).toBe("tag");
  expect(tokenKind(html, "class")).toBe("attribute");
  expect(tokenKind(html, '"box"')).toBe("string");

  const python = highlightCode('def run():\n    return "ok"  # done', "python");
  expect(tokenKind(python, "def")).toBe("keyword");
  expect(tokenKind(python, '"ok"')).toBe("string");
  expect(tokenKind(python, "# done")).toBe("comment");

  const sql = highlightCode("SELECT name FROM users WHERE id = 1 -- find", "sql");
  expect(tokenKind(sql, "SELECT")).toBe("keyword");
  const users = sql.flat().find((token) => token.text.includes("users"));
  expect(users?.kind).toBe("plain");
  expect(tokenKind(sql, "-- find")).toBe("comment");
});

test("highlights multiline comments, markdown and css", () => {
  const rust = highlightCode("/* start\nstill\n*/ fn run() {}", "rust");
  expect(tokenKind(rust, "/* start")).toBe("comment");
  expect(tokenKind(rust, "still")).toBe("comment");
  expect(tokenKind(rust, "fn")).toBe("keyword");

  const markdown = highlightCode("# Title\n`inline` text\n- item", "markdown");
  expect(tokenKind(markdown, "#")).toBe("keyword");
  expect(tokenKind(markdown, "`inline`")).toBe("string");
  expect(tokenKind(markdown, "-")).toBe("keyword");

  const css = highlightCode(".box { color: #ff00aa; }", "css");
  expect(tokenKind(css, "box")).toBe("tag");
  expect(tokenKind(css, "color")).toBe("attribute");
  expect(tokenKind(css, "#ff00aa")).toBe("constant");
});
