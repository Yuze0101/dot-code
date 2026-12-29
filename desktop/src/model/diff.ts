/** Pure unified-diff parsing for the changes pane (no nsh imports). */

export interface DiffLine {
  kind: "context" | "add" | "del";
  oldLine?: number;
  newLine?: number;
  content: string;
}

export interface DiffHunk {
  id: string;
  header: string;
  lines: DiffLine[];
}

const HUNK_HEADER = /^@@ -(\d+)(?:,\d+)? \+(\d+)(?:,\d+)? @@(.*)$/;

function sourceLines(text: string): string[] {
  const lines = text.replace(/\r\n/g, "\n").split("\n");
  if (lines.length > 0 && lines[lines.length - 1] === "") lines.pop();
  return lines;
}

function plainLines(text: string): DiffLine[] {
  const lines: DiffLine[] = [];
  for (const raw of sourceLines(text)) {
    if (raw.startsWith("+")) lines.push({ kind: "add", content: raw.slice(1) });
    else if (raw.startsWith("-")) lines.push({ kind: "del", content: raw.slice(1) });
    else lines.push({ kind: "context", content: raw });
  }
  return lines;
}

/** Parse a unified diff into reviewable hunks. Falls back to a single hunk
 * when the text has no @@ headers (e.g. a tiny synthetic diff). */
export function parseUnifiedDiff(text: string, fileId: string): DiffHunk[] {
  const source = (text ?? "").replace(/\r\n/g, "\n");
  if (!source.trim()) return [];
  const hunks: DiffHunk[] = [];
  let current: DiffHunk | null = null;
  let oldLine = 0;
  let newLine = 0;
  let index = 0;

  const pushLine = (line: DiffLine) => {
    if (!current) return;
    current.lines.push(line);
  };

  for (const raw of sourceLines(source)) {
    const header = HUNK_HEADER.exec(raw);
    if (header) {
      oldLine = Number(header[1]);
      newLine = Number(header[2]);
      current = {
        id: fileId + "-hunk-" + index,
        header: raw,
        lines: [],
      };
      index += 1;
      hunks.push(current);
      continue;
    }
    if (!current) {
      // Skip git diff preamble (diff --git, index, ---/+++).
      if (
        raw.startsWith("diff ") ||
        raw.startsWith("index ") ||
        raw.startsWith("--- ") ||
        raw.startsWith("+++ ")
      ) {
        continue;
      }
      if (raw.startsWith("@@")) {
        current = { id: fileId + "-hunk-0", header: raw, lines: [] };
        hunks.push(current);
      }
      continue;
    }
    if (raw.startsWith("\\")) continue; // "\ No newline at end of file"
    if (raw.startsWith("+")) {
      pushLine({ kind: "add", newLine, content: raw.slice(1) });
      newLine += 1;
    } else if (raw.startsWith("-")) {
      pushLine({ kind: "del", oldLine, content: raw.slice(1) });
      oldLine += 1;
    } else {
      const content = raw.startsWith(" ") ? raw.slice(1) : raw;
      pushLine({ kind: "context", oldLine, newLine, content });
      oldLine += 1;
      newLine += 1;
    }
  }

  const parsed = hunks.filter((hunk) => hunk.lines.length > 0);
  if (parsed.length > 0) return parsed;
  return [{ id: fileId + "-hunk-0", header: "Changes", lines: plainLines(source) }];
}
