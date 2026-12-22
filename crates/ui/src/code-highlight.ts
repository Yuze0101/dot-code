export type CodeTokenKind =
  | "plain"
  | "keyword"
  | "string"
  | "comment"
  | "number"
  | "constant"
  | "tag"
  | "attribute"
  | "function"
  | "punctuation";

export interface CodeToken {
  text: string;
  kind: CodeTokenKind;
}

export type CodeLine = CodeToken[];

interface SyntaxSpec {
  keywords: Record<string, true>;
  constants: Record<string, true>;
  lineComments: string[];
  blockComments: [string, string][];
  markup: boolean;
  jsx: boolean;
  css: boolean;
  yamlLike: boolean;
  json: boolean;
  shell: boolean;
  rust: boolean;
  python: boolean;
  sql: boolean;
  caseInsensitive: boolean;
  tripleQuotes: boolean;
  markdown: boolean;
  sqlTypes: Record<string, true>;
}

interface HighlightState {
  blockEnd: string | null;
  quoteEnd: string | null;
  tagOpen: boolean;
}

function words(source: string): Record<string, true> {
  const table: Record<string, true> = {};
  for (const word of source.split(/\s+/)) {
    if (word.length > 0) {
      table[word] = true;
    }
  }
  return table;
}

const NO_WORDS: Record<string, true> = {};
const NO_BLOCKS: [string, string][] = [];

const JS_WORDS = words(
  "abstract as async await break case catch class const continue debugger default delete do else enum export extends false finally for from function get if implements import in instanceof interface keyof let namespace new null of private protected public readonly return satisfies set static super switch this throw true try type typeof undefined var void while with yield",
);
const JS_CONSTANTS = words("true false null undefined NaN Infinity");
const RUST_WORDS = words(
  "as async await break const continue crate dyn else enum extern false fn for if impl in let loop match mod move mut pub ref return self Self static struct super trait true type unsafe use where while yield",
);
const RUST_CONSTANTS = words("true false None Some Ok Err");
const PYTHON_WORDS = words(
  "and as assert async await break class continue def del elif else except finally for from global if import in is lambda nonlocal not or pass raise return try while with yield match case",
);
const PYTHON_CONSTANTS = words("True False None self cls");
const GO_WORDS = words(
  "break case chan const continue default defer else fallthrough for func go goto if import interface map package range return select struct switch type var",
);
const GO_CONSTANTS = words("true false nil iota");
const SHELL_WORDS = words(
  "if then elif else fi for in do done while until case esac function select time coproc export local readonly declare typeset return exit break continue source set unset shift trap eval exec alias",
);
const SQL_WORDS = words(
  "select from where insert into values update set delete create table alter drop index view join left right inner outer on group by order having limit offset as and or not null is distinct union all case when then else end primary key foreign references constraint default unique with returning begin commit rollback transaction if exists in like between asc desc",
);
const SQL_CONSTANTS = words("null true false");
const SQL_TYPES = words(
  "int integer bigint smallint tinyint varchar char text date time timestamp boolean bool decimal numeric float double real blob json jsonb uuid serial",
);
const CSS_WORDS = words("@media @import @use @forward @mixin @include @extend @if @else @for @each @while @function @return @keyframes @font-face @supports @charset @layer");
const YAML_CONSTANTS = words("true false null yes no on off");
const JSON_CONSTANTS = words("true false null");

function spec(values: Partial<SyntaxSpec>): SyntaxSpec {
  return {
    keywords: values.keywords ?? NO_WORDS,
    constants: values.constants ?? NO_WORDS,
    lineComments: values.lineComments ?? [],
    blockComments: values.blockComments ?? NO_BLOCKS,
    markup: values.markup ?? false,
    jsx: values.jsx ?? false,
    css: values.css ?? false,
    yamlLike: values.yamlLike ?? false,
    json: values.json ?? false,
    shell: values.shell ?? false,
    rust: values.rust ?? false,
    python: values.python ?? false,
    sql: values.sql ?? false,
    caseInsensitive: values.caseInsensitive ?? false,
    tripleQuotes: values.tripleQuotes ?? false,
    markdown: values.markdown ?? false,
    sqlTypes: values.sqlTypes ?? NO_WORDS,
  };
}

const PLAIN_SPEC = spec({});

const SYNTAX_SPECS: Record<string, SyntaxSpec> = {
  typescript: spec({
    keywords: JS_WORDS,
    constants: JS_CONSTANTS,
    lineComments: ["//"],
    blockComments: [["/*", "*/"]],
  }),
  javascript: spec({
    keywords: JS_WORDS,
    constants: JS_CONSTANTS,
    lineComments: ["//"],
    blockComments: [["/*", "*/"]],
  }),
  tsx: spec({
    keywords: JS_WORDS,
    constants: JS_CONSTANTS,
    lineComments: ["//"],
    blockComments: [["/*", "*/"]],
    markup: true,
    jsx: true,
  }),
  jsx: spec({
    keywords: JS_WORDS,
    constants: JS_CONSTANTS,
    lineComments: ["//"],
    blockComments: [["/*", "*/"]],
    markup: true,
    jsx: true,
  }),
  rust: spec({
    keywords: RUST_WORDS,
    constants: RUST_CONSTANTS,
    lineComments: ["//"],
    blockComments: [["/*", "*/"]],
    rust: true,
  }),
  python: spec({
    keywords: PYTHON_WORDS,
    constants: PYTHON_CONSTANTS,
    lineComments: ["#"],
    python: true,
    tripleQuotes: true,
  }),
  go: spec({
    keywords: GO_WORDS,
    constants: GO_CONSTANTS,
    lineComments: ["//"],
    blockComments: [["/*", "*/"]],
  }),
  shell: spec({
    keywords: SHELL_WORDS,
    lineComments: ["#"],
    shell: true,
  }),
  sql: spec({
    keywords: SQL_WORDS,
    constants: SQL_CONSTANTS,
    lineComments: ["--"],
    blockComments: [["/*", "*/"]],
    sql: true,
    caseInsensitive: true,
    sqlTypes: SQL_TYPES,
  }),
  json: spec({
    constants: JSON_CONSTANTS,
    json: true,
  }),
  toml: spec({
    constants: YAML_CONSTANTS,
    lineComments: ["#"],
    yamlLike: true,
  }),
  yaml: spec({
    constants: YAML_CONSTANTS,
    lineComments: ["#"],
    yamlLike: true,
  }),
  css: spec({
    keywords: CSS_WORDS,
    blockComments: [["/*", "*/"]],
    css: true,
  }),
  scss: spec({
    keywords: CSS_WORDS,
    lineComments: ["//"],
    blockComments: [["/*", "*/"]],
    css: true,
  }),
  html: spec({
    blockComments: [["<!--", "-->"]],
    markup: true,
  }),
  markdown: spec({
    markdown: true,
  }),
};

const LANGUAGE_ALIASES: Record<string, string> = {
  rs: "rust",
  rust: "rust",
  ts: "typescript",
  typescript: "typescript",
  tsx: "tsx",
  js: "javascript",
  javascript: "javascript",
  jsx: "jsx",
  json: "json",
  toml: "toml",
  yaml: "yaml",
  yml: "yaml",
  md: "markdown",
  markdown: "markdown",
  css: "css",
  scss: "scss",
  sass: "scss",
  html: "html",
  xml: "html",
  svg: "html",
  shell: "shell",
  sh: "shell",
  bash: "shell",
  zsh: "shell",
  python: "python",
  py: "python",
  go: "go",
  sql: "sql",
};

export function highlightLanguage(language: string | null): string | null {
  if (!language) {
    return null;
  }
  const key = language.trim().toLowerCase();
  const alias = LANGUAGE_ALIASES[key];
  return alias && SYNTAX_SPECS[alias] ? alias : null;
}

export function expandTabs(line: string, tabSize = 4): string {
  let output = "";
  let column = 0;
  for (const character of line) {
    if (character === "\t") {
      const spaces = tabSize - (column % tabSize);
      output += " ".repeat(spaces);
      column += spaces;
    } else {
      output += character;
      column += 1;
    }
  }
  return output;
}

export function displayCodeToken(text: string): string {
  return text.replace(/ /g, "\u00a0");
}

function pushToken(tokens: CodeToken[], text: string, kind: CodeTokenKind): void {
  if (text.length === 0) {
    return;
  }
  const previous = tokens[tokens.length - 1];
  if (previous && previous.kind === kind) {
    previous.text += text;
  } else {
    tokens.push({ text, kind });
  }
}

function isIdentifierStart(character: string): boolean {
  return (
    (character >= "a" && character <= "z") ||
    (character >= "A" && character <= "Z") ||
    character === "_" ||
    character === "$"
  );
}

function isIdentifierPart(character: string): boolean {
  return (
    isIdentifierStart(character) ||
    (character >= "0" && character <= "9")
  );
}

function scanIdentifier(line: string, start: number, allowHyphen = false): number {
  let end = start + 1;
  while (end < line.length) {
    const character = line[end];
    if (isIdentifierPart(character) || (allowHyphen && character === "-")) {
      end += 1;
    } else {
      break;
    }
  }
  return end;
}

function scanNumber(line: string, start: number): number {
  const match = line
    .slice(start)
    .match(/^(?:0[xX][0-9a-fA-F_]+|0[bB][01_]+|0[oO][0-7_]+|\d[\d_]*(?:\.\d[\d_]*)?(?:[eE][+-]?\d+)?)/);
  return start + (match ? match[0].length : 1);
}

function scanString(line: string, start: number, quote: string): [string, number, boolean] {
  let index = start + 1;
  while (index < line.length) {
    const character = line[index];
    if (character === "\\") {
      index += 2;
      continue;
    }
    if (character === quote) {
      index += 1;
      return [line.slice(start, index), index, true];
    }
    index += 1;
  }
  return [line.slice(start), line.length, false];
}

function hasClosingChar(line: string, start: number, quote: string): boolean {
  let index = start + 1;
  if (index >= line.length) {
    return false;
  }
  if (line[index] === "\\") {
    index += 2;
  } else {
    index += 1;
  }
  return line[index] === quote;
}

function nextNonSpace(line: string, start: number): string {
  let index = start;
  while (index < line.length && /\s/.test(line[index])) {
    index += 1;
  }
  return line[index] ?? "";
}

function lineCommentAllowed(
  language: SyntaxSpec,
  line: string,
  index: number,
  marker: string,
): boolean {
  if (marker !== "#") {
    return true;
  }
  const previous = index > 0 ? line[index - 1] : "";
  if (language.shell) {
    return index === 0 || /[\s;|&(]/.test(previous);
  }
  if (language.yamlLike) {
    return index === 0 || /\s/.test(previous);
  }
  return true;
}

function classifyWord(
  word: string,
  line: string,
  end: number,
  language: SyntaxSpec,
  commandStart: boolean,
): CodeTokenKind {
  const lookup = language.caseInsensitive ? word.toLowerCase() : word;
  if (language.constants[lookup] === true) {
    return "constant";
  }
  if (language.keywords[lookup] === true) {
    return "keyword";
  }
  if (language.sql && language.sqlTypes[lookup] === true) {
    return "tag";
  }
  const next = nextNonSpace(line, end);
  if (language.css && (next === ":" || next === "{" || next === ",")) {
    return next === ":" ? "attribute" : "tag";
  }
  if (language.yamlLike && (next === ":" || next === "=")) {
    return "attribute";
  }
  if (language.shell && commandStart) {
    return "tag";
  }
  if (/^[A-Z]/.test(word)) {
    return "tag";
  }
  if (next === "(") {
    return "function";
  }
  return "plain";
}

function markdownTokens(line: string): CodeToken[] {
  const tokens: CodeToken[] = [];
  const leadingMatch = line.match(/^\s*/);
  const leading = leadingMatch ? leadingMatch[0] : "";
  pushToken(tokens, leading, "plain");
  let rest = line.slice(leading.length);
  if (rest.startsWith("```") || rest.startsWith("~~~")) {
    pushToken(tokens, rest, "keyword");
    return tokens;
  }
  if (rest.startsWith("#")) {
    const heading = rest.match(/^#+/)!;
    pushToken(tokens, heading[0], "keyword");
    rest = rest.slice(heading[0].length);
    if (rest.startsWith(" ")) {
      pushToken(tokens, " ", "plain");
      rest = rest.slice(1);
    }
    pushToken(tokens, rest, "tag");
    return tokens;
  }
  if (rest.startsWith(">")) {
    pushToken(tokens, ">", "keyword");
    rest = rest.slice(1);
  } else {
    const list = rest.match(/^(?:[-*+]|\d+\.)(?=\s)/);
    if (list) {
      pushToken(tokens, list[0], "keyword");
      rest = rest.slice(list[0].length);
    }
  }
  let index = 0;
  let plain = "";
  while (index < rest.length) {
    if (rest[index] === "`") {
      pushToken(tokens, plain, "plain");
      plain = "";
      const close = rest.indexOf("`", index + 1);
      if (close < 0) {
        pushToken(tokens, rest.slice(index), "string");
        index = rest.length;
      } else {
        pushToken(tokens, rest.slice(index, close + 1), "string");
        index = close + 1;
      }
      continue;
    }
    plain += rest[index];
    index += 1;
  }
  pushToken(tokens, plain, "plain");
  return tokens;
}

function opensMarkupTag(line: string, index: number, jsx: boolean): boolean {
  const next = line[index + 1] ?? "";
  const previous = index > 0 ? line[index - 1] : "";
  if (!(next === ">" || next === "/" || next === "!" || /[A-Za-z]/.test(next))) {
    return false;
  }
  if (!jsx) {
    return true;
  }
  if (next === "/" || next === "!" || next === ">") {
    return true;
  }
  return !(previous && (isIdentifierPart(previous) || previous === ")" || previous === "]"));
}

function markupLine(
  line: string,
  language: SyntaxSpec,
  state: HighlightState,
): CodeToken[] | null {
  const tokens: CodeToken[] = [];
  let index = 0;
  while (index < line.length) {
    const character = line[index];
    if (state.tagOpen) {
      if (character === ">") {
        pushToken(tokens, ">", "punctuation");
        state.tagOpen = false;
        index += 1;
        continue;
      }
      if (line.startsWith("/>", index)) {
        pushToken(tokens, "/>", "punctuation");
        state.tagOpen = false;
        index += 2;
        continue;
      }
      if (character === "\"" || character === "'") {
        const [text, end] = scanString(line, index, character);
        pushToken(tokens, text, "string");
        index = end;
        continue;
      }
      if (/\s/.test(character)) {
        const start = index;
        while (index < line.length && /\s/.test(line[index])) {
          index += 1;
        }
        pushToken(tokens, line.slice(start, index), "plain");
        continue;
      }
      if (isIdentifierStart(character) || character === "-" || character === ":") {
        const end = scanIdentifier(line, index, true);
        pushToken(tokens, line.slice(index, end), "attribute");
        index = end;
        continue;
      }
      if (line.startsWith("=>", index)) {
        pushToken(tokens, "=>", "punctuation");
        index += 2;
        continue;
      }
      pushToken(tokens, character, "punctuation");
      index += 1;
      continue;
    }
    if (character === "<" && opensMarkupTag(line, index, language.jsx)) {
      pushToken(tokens, "<", "punctuation");
      index += 1;
      if (line[index] === "/") {
        pushToken(tokens, "/", "punctuation");
        index += 1;
      }
      if (line[index] === "!") {
        pushToken(tokens, "!", "punctuation");
        index += 1;
      }
      if (line[index] === ">") {
        pushToken(tokens, ">", "punctuation");
        index += 1;
        continue;
      }
      const nameStart = index;
      while (index < line.length && /[A-Za-z0-9:._-]/.test(line[index])) {
        index += 1;
      }
      pushToken(tokens, line.slice(nameStart, index), "tag");
      state.tagOpen = true;
      continue;
    }
    break;
  }
  if (tokens.length === 0) {
    return null;
  }
  if (index >= line.length) {
    return tokens;
  }
  return tokens.concat(tokenizeLine(line.slice(index), language, state, false));
}

function tokenizeLine(
  line: string,
  language: SyntaxSpec,
  state: HighlightState,
  commandStart: boolean,
): CodeToken[] {
  const tokens: CodeToken[] = [];
  let index = 0;

  if (state.quoteEnd) {
    const end = line.indexOf(state.quoteEnd);
    if (end < 0) {
      pushToken(tokens, line, "string");
      return tokens;
    }
    const closedAt = end + state.quoteEnd.length;
    pushToken(tokens, line.slice(0, closedAt), "string");
    state.quoteEnd = null;
    index = closedAt;
  }

  if (state.blockEnd) {
    const end = line.indexOf(state.blockEnd, index);
    if (end < 0) {
      pushToken(tokens, line.slice(index), "comment");
      return tokens;
    }
    const closedAt = end + state.blockEnd.length;
    pushToken(tokens, line.slice(index, closedAt), "comment");
    state.blockEnd = null;
    index = closedAt;
  }

  while (index < line.length) {
    const character = line[index];

    if (
      language.markup &&
      (state.tagOpen ||
        (character === "<" && opensMarkupTag(line, index, language.jsx)))
    ) {
      const markup = markupLine(line.slice(index), language, state);
      if (markup) {
        for (const token of markup) {
          pushToken(tokens, token.text, token.kind);
        }
        return tokens;
      }
    }

    if (language.tripleQuotes) {
      if (line.startsWith("\"\"\"", index) || line.startsWith("'''", index)) {
        const quote = line.slice(index, index + 3);
        const end = line.indexOf(quote, index + 3);
        if (end < 0) {
          pushToken(tokens, line.slice(index), "string");
          state.quoteEnd = quote;
          return tokens;
        }
        const closedAt = end + 3;
        pushToken(tokens, line.slice(index, closedAt), "string");
        index = closedAt;
        continue;
      }
    }

    let matchedBlock = false;
    for (const [open, close] of language.blockComments) {
      if (line.startsWith(open, index)) {
        const end = line.indexOf(close, index + open.length);
        if (end < 0) {
          pushToken(tokens, line.slice(index), "comment");
          state.blockEnd = close;
          return tokens;
        }
        const closedAt = end + close.length;
        pushToken(tokens, line.slice(index, closedAt), "comment");
        index = closedAt;
        matchedBlock = true;
        break;
      }
    }
    if (matchedBlock) {
      continue;
    }

    for (const marker of language.lineComments) {
      if (line.startsWith(marker, index) && lineCommentAllowed(language, line, index, marker)) {
        pushToken(tokens, line.slice(index), "comment");
        return tokens;
      }
    }

    if (character === "\"" || character === "'" || character === "`") {
      if (character === "'" && language.rust && !hasClosingChar(line, index, "'")) {
        pushToken(tokens, "'", "punctuation");
        index += 1;
        continue;
      }
      const [text, end] = scanString(line, index, character);
      const kind =
        language.json &&
        character === "\"" &&
        nextNonSpace(line, end) === ":"
          ? "attribute"
          : "string";
      pushToken(tokens, text, kind);
      index = end;
      continue;
    }

    if (language.shell && character === "$") {
      const match = line.slice(index).match(/^\$(?:\{[^}]*\}|[A-Za-z_][A-Za-z0-9_]*|[0-9@#?*!$])/);
      if (match) {
        pushToken(tokens, match[0], "constant");
        index += match[0].length;
        continue;
      }
    }

    if (language.css && character === "#") {
      const match = line.slice(index).match(/^#[0-9a-fA-F]{3,8}(?![0-9a-fA-F])/);
      if (match) {
        pushToken(tokens, match[0], "constant");
        index += match[0].length;
        continue;
      }
    }

    if (language.css && character === "@") {
      const end = scanIdentifier(line, index + 1, true);
      pushToken(tokens, line.slice(index, end), "keyword");
      index = end;
      continue;
    }

    if (language.css && character === "!" && line.startsWith("!important", index)) {
      pushToken(tokens, "!important", "keyword");
      index += 10;
      continue;
    }

    if (language.css && line.startsWith("--", index)) {
      const match = line.slice(index).match(/^--[A-Za-z0-9_-]+/);
      if (match) {
        pushToken(tokens, match[0], "attribute");
        index += match[0].length;
        continue;
      }
    }

    if (language.python && character === "@") {
      const end = scanIdentifier(line, index + 1);
      pushToken(tokens, line.slice(index, end), "tag");
      index = end;
      continue;
    }

    if (language.markup && character === "&") {
      const match = line.slice(index).match(/^&(?:[A-Za-z][A-Za-z0-9]+|#\d+|#x[0-9a-fA-F]+);/);
      if (match) {
        pushToken(tokens, match[0], "constant");
        index += match[0].length;
        continue;
      }
    }

    if (character >= "0" && character <= "9") {
      const end = scanNumber(line, index);
      pushToken(tokens, line.slice(index, end), "number");
      index = end;
      continue;
    }

    if (isIdentifierStart(character)) {
      const end = scanIdentifier(line, index, language.css);
      const word = line.slice(index, end);
      const kind = classifyWord(word, line, end, language, commandStart);
      pushToken(tokens, word, kind);
      if (language.shell) {
        commandStart = false;
      }
      index = end;
      continue;
    }

    if ("{}()[]<>,.;:=+-*/%&|!?^~@#".includes(character)) {
      pushToken(tokens, character, "punctuation");
      if (language.shell && (";|&(".includes(character))) {
        commandStart = true;
      }
      index += 1;
      continue;
    }

    pushToken(tokens, character, "plain");
    index += 1;
  }
  return tokens;
}

export function countCodeLines(code: string): number {
  const lines = code.replace(/\r\n?/g, "\n").split("\n");
  if (lines.length > 1 && lines[lines.length - 1] === "") {
    lines.pop();
  }
  return lines.length;
}

export function highlightCode(
  code: string,
  language: string | null,
  maxLines?: number,
): CodeLine[] {
  const normalizedLanguage = highlightLanguage(language);
  const spec = normalizedLanguage
    ? SYNTAX_SPECS[normalizedLanguage]
    : PLAIN_SPEC;
  const lines = code.replace(/\r\n?/g, "\n").split("\n");
  if (lines.length > 1 && lines[lines.length - 1] === "") {
    lines.pop();
  }
  const selected =
    maxLines !== undefined && maxLines > 0 ? lines.slice(0, maxLines) : lines;
  if (spec.markdown) {
    return selected.map((line) => markdownTokens(expandTabs(line)));
  }
  const state: HighlightState = {
    blockEnd: null,
    quoteEnd: null,
    tagOpen: false,
  };
  return selected.map((line) => tokenizeLine(expandTabs(line), spec, state, true));
}
