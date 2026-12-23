export type PatchSide = "old" | "new";

export interface PatchLineEntry {
  side: PatchSide;
  line: number;
  number: number;
  file: number;
  path: string;
  text: string;
}

export interface PatchSelectionQuote {
  file: number;
  path: string;
  start: number;
  end: number;
  count: number;
  quote: string;
}

interface PatchFileBlock {
  path: string;
  lines: string[];
}

function parseFileBlocks(patch: string): PatchFileBlock[] {
  const blocks: PatchFileBlock[] = [];
  let current: PatchFileBlock | null = null;
  let inHunk = false;
  for (const line of patch.split("\n")) {
    if (line.startsWith("diff --git ")) {
      const parts = line.split(" ");
      const raw = parts[parts.length - 1] ?? "";
      current = { path: raw.replace(/^b\//, ""), lines: [] };
      blocks.push(current);
      inHunk = false;
      continue;
    }
    if (!inHunk && line.startsWith("--- ")) {
      const raw = line.slice(4).trim();
      if (!current) {
        const path = raw === "/dev/null" ? "" : raw.replace(/^a\//, "");
        current = { path, lines: [] };
        blocks.push(current);
      } else if (!current.path && raw !== "/dev/null") {
        current.path = raw.replace(/^a\//, "");
      }
      continue;
    }
    if (!inHunk && line.startsWith("+++ ")) {
      const raw = line.slice(4).trim();
      if (raw !== "/dev/null") {
        const path = raw.replace(/^b\//, "");
        if (current) {
          current.path = path;
        } else {
          current = { path, lines: [] };
          blocks.push(current);
        }
      }
      continue;
    }
    if (line.startsWith("@@ ")) {
      inHunk = true;
      if (current) {
        current.lines.push(line);
      }
      continue;
    }
    if (!inHunk) {
      continue;
    }
    if (current) {
      current.lines.push(line);
    }
  }
  return blocks;
}

function collectEntries(patch: string): {
  blocks: PatchFileBlock[];
  oldEntries: PatchLineEntry[];
  newEntries: PatchLineEntry[];
} {
  const blocks = parseFileBlocks(patch);
  const oldEntries: PatchLineEntry[] = [];
  const newEntries: PatchLineEntry[] = [];
  let oldIndex = 0;
  let newIndex = 0;
  blocks.forEach((block, file) => {
    let oldNumber = 0;
    let newNumber = 0;
    for (const line of block.lines) {
      const header = /^@@ -(\d+)(?:,\d+)? \+(\d+)(?:,\d+)? @@/.exec(line);
      if (header) {
        oldNumber = Number(header[1]);
        newNumber = Number(header[2]);
        continue;
      }
      if (line.startsWith("\\")) {
        continue;
      }
      if (line.startsWith("+")) {
        newEntries.push({
          side: "new",
          line: newIndex,
          number: newNumber,
          file,
          path: block.path,
          text: line.slice(1),
        });
        newIndex += 1;
        newNumber += 1;
      } else if (line.startsWith("-")) {
        oldEntries.push({
          side: "old",
          line: oldIndex,
          number: oldNumber,
          file,
          path: block.path,
          text: line.slice(1),
        });
        oldIndex += 1;
        oldNumber += 1;
      } else if (line.startsWith(" ")) {
        const text = line.slice(1);
        oldEntries.push({
          side: "old",
          line: oldIndex,
          number: oldNumber,
          file,
          path: block.path,
          text,
        });
        newEntries.push({
          side: "new",
          line: newIndex,
          number: newNumber,
          file,
          path: block.path,
          text,
        });
        oldIndex += 1;
        newIndex += 1;
        oldNumber += 1;
        newNumber += 1;
      }
    }
  });
  return { blocks, oldEntries, newEntries };
}

function matchesPath(candidate: string, path: string): boolean {
  return candidate === path || candidate.endsWith(path) || candidate.endsWith(`/${path}`);
}

export function patchQuote(
  patch: string,
  path: string,
  side: PatchSide,
  number: number,
): string {
  const { oldEntries, newEntries } = collectEntries(patch);
  const entries = side === "old" ? oldEntries : newEntries;
  const entry =
    entries.find((item) => item.number === number && matchesPath(item.path, path)) ??
    entries.find((item) => item.number === number);
  return entry?.text ?? "";
}

export function patchEntryForLine(
  patch: string,
  side: PatchSide,
  line: number,
): PatchLineEntry | null {
  const { oldEntries, newEntries } = collectEntries(patch);
  const entries = side === "old" ? oldEntries : newEntries;
  return entries.find((item) => item.line === line) ?? null;
}

export function patchQuoteSelection(
  patch: string,
  side: PatchSide,
  start: number,
  end: number,
): PatchSelectionQuote | null {
  const { oldEntries, newEntries } = collectEntries(patch);
  const entries = side === "old" ? oldEntries : newEntries;
  const low = Math.min(start, end);
  const high = Math.max(start, end);
  const selected = entries.filter((item) => item.line >= low && item.line <= high);
  if (selected.length === 0) {
    return null;
  }
  const first = selected[0];
  const numbers = selected.map((item) => item.number);
  return {
    file: first.file,
    path: first.path,
    start: Math.min(...numbers),
    end: Math.max(...numbers),
    count: selected.length,
    quote: selected.map((item) => item.text).join("\n"),
  };
}
