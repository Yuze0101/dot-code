/**
 * Slash command metadata mirrors `SLASH_COMMANDS` in src/tui/state/mod.rs.
 * Keep names, aliases, usage, descriptions and `takesArg` in sync so the
 * desktop palette and the TUI expose the same commands.
 */
export interface SlashCommandSpec {
  name: string;
  aliases: readonly string[];
  usage: string;
  description: string;
  takesArg: boolean;
  /** Friendly menu title (desktop-only presentation). */
  label: string;
}

export const SLASH_COMMANDS: readonly SlashCommandSpec[] = [
  {
    name: "help",
    aliases: ["?"],
    usage: "/help",
    description: "show all commands and key bindings",
    takesArg: false,
    label: "Help",
  },
  {
    name: "sessions",
    aliases: ["resume", "ls"],
    usage: "/sessions [id|prefix]",
    description: "switch/open session tabs, resume or manage saved sessions",
    takesArg: false,
    label: "Sessions",
  },
  {
    name: "new",
    aliases: [],
    usage: "/new [title]",
    description: "open a new session tab in this workspace",
    takesArg: false,
    label: "New thread",
  },
  {
    name: "model",
    aliases: [],
    usage: "/model [id]",
    description: "pick or set a magpie model (also F2)",
    takesArg: false,
    label: "Model",
  },
  {
    name: "effort",
    aliases: [],
    usage: "/effort [level]",
    description: "pick or set reasoning effort (also F3)",
    takesArg: false,
    label: "Effort",
  },
  {
    name: "tool",
    aliases: [],
    usage: "/tool [mode]",
    description: "pick code mode auto/bash/javascript/sql (also F4)",
    takesArg: false,
    label: "Tool",
  },
  {
    name: "context",
    aliases: [],
    usage: "/context",
    description: "browse transcript items; Ctrl+D/Delete removes one",
    takesArg: false,
    label: "Context",
  },
  {
    name: "clear",
    aliases: [],
    usage: "/clear",
    description: "clear transcript and start a fresh context",
    takesArg: false,
    label: "Clear context",
  },
  {
    name: "stats",
    aliases: [],
    usage: "/stats [text]",
    description: "open the harness metrics overlay (/stats text prints)",
    takesArg: false,
    label: "Stats",
  },
  {
    name: "jobs",
    aliases: [],
    usage: "/jobs",
    description: "manage managed jobs (suspended jobs, output tail, cancel)",
    takesArg: false,
    label: "Jobs",
  },
  {
    name: "peers",
    aliases: [],
    usage: "/peers",
    description: "browse peers, messages and conflict alerts",
    takesArg: false,
    label: "Peers",
  },
  {
    name: "swarm",
    aliases: [],
    usage: "/swarm <task>",
    description: "start a swarm task (model decides how many workers to spawn)",
    takesArg: true,
    label: "Swarm",
  },
  {
    name: "find",
    aliases: ["search"],
    usage: "/find <text>",
    description: "search transcript; Ctrl+F also opens the search bar",
    takesArg: true,
    label: "Find",
  },
  {
    name: "window",
    aliases: [],
    usage: "/window <size|off>",
    description: "override context window for the model meter (e.g. 200k, 1m)",
    takesArg: true,
    label: "Context window",
  },
  {
    name: "run",
    aliases: [],
    usage: "/run <tool> <code>",
    description: "run a cell directly in the live notebook",
    takesArg: true,
    label: "Run",
  },
  {
    name: "rename",
    aliases: [],
    usage: "/rename <title>",
    description: "rename the current session",
    takesArg: true,
    label: "Rename",
  },
  {
    name: "rm",
    aliases: ["delete"],
    usage: "/rm [id|prefix]",
    description: "delete a saved session (no id opens the sessions picker)",
    takesArg: false,
    label: "Delete session",
  },
  {
    name: "drop",
    aliases: [],
    usage: "/drop [title]",
    description: "delete this session and start a new one",
    takesArg: false,
    label: "Drop session",
  },
  {
    name: "restore",
    aliases: [],
    usage: "/restore",
    description: "restore transcript.json from last_good.json",
    takesArg: false,
    label: "Restore context",
  },
  {
    name: "refresh",
    aliases: ["reload"],
    usage: "/refresh",
    description: "refresh models, sessions, peers, jobs and context",
    takesArg: false,
    label: "Refresh",
  },
  {
    name: "restart",
    aliases: ["restart-daemon"],
    usage: "/restart",
    description: "restart the session daemon and reattach (no manual kill)",
    takesArg: false,
    label: "Restart daemon",
  },
  {
    name: "quit",
    aliases: ["exit", "q"],
    usage: "/quit",
    description: "leave the TUI",
    takesArg: false,
    label: "Quit",
  },
];

/** All spellings (canonical name followed by aliases). */
export function commandNames(spec: SlashCommandSpec): readonly string[] {
  return [spec.name, ...spec.aliases];
}

/** Resolve a canonical name or alias, case-insensitively. */
export function findSlashCommand(name: string): SlashCommandSpec | undefined {
  const needle = name.toLowerCase();
  return SLASH_COMMANDS.find((spec) =>
    commandNames(spec).some((candidate) => candidate.toLowerCase() === needle),
  );
}

export function parseSlashCommand(line: string): {
  command: string;
  rest: string;
  spec?: SlashCommandSpec;
} {
  const body = line.trimStart().replace(/^\/+/, "").trim();
  const match = body.match(/^(\S+)(?:\s+([\s\S]*))?$/);
  const command = match?.[1] ?? "";
  const rest = (match?.[2] ?? "").trim();
  return { command, rest, spec: command ? findSlashCommand(command) : undefined };
}

function editDistance(a: string, b: string): number {
  const left = Array.from(a);
  const right = Array.from(b);
  let previous = Array.from({ length: right.length + 1 }, (_, index) => index);
  let current = new Array<number>(right.length + 1).fill(0);
  for (let i = 0; i < left.length; i += 1) {
    current[0] = i + 1;
    for (let j = 0; j < right.length; j += 1) {
      const cost = left[i] === right[j] ? 0 : 1;
      current[j + 1] = Math.min(
        previous[j + 1] + 1,
        current[j] + 1,
        previous[j] + cost,
      );
    }
    [previous, current] = [current, previous];
  }
  return previous[right.length] ?? 0;
}

export function suggestCommand(name: string): string | undefined {
  const needle = name.toLowerCase();
  let best: { distance: number; candidate: string } | undefined;
  for (const spec of SLASH_COMMANDS) {
    for (const candidate of commandNames(spec)) {
      const lower = candidate.toLowerCase();
      let distance = editDistance(needle, lower);
      if (lower.startsWith(needle) || needle.startsWith(lower)) {
        distance = Math.min(distance, 1);
      }
      if (!best || distance < best.distance) best = { distance, candidate };
    }
  }
  return best && best.distance <= 3 ? best.candidate : undefined;
}

export function unknownSlashNotice(command: string): string {
  const suggestion = suggestCommand(command);
  return suggestion
    ? `Unknown command /${command}; did you mean /${suggestion}? Try /help`
    : `Unknown command /${command}; try /help`;
}

export function commandHelpLine(spec: SlashCommandSpec): string {
  const aliases = spec.aliases.length
    ? ` (alias ${spec.aliases.map((alias) => "/" + alias).join(", ")})`
    : "";
  return `  ${spec.usage}${aliases} · ${spec.description}`;
}

export function commandHelpText(): string {
  return ["Commands", ...SLASH_COMMANDS.map(commandHelpLine)].join("\n");
}

export function parseWindowSize(text: string): number | null {
  const normalized = text.trim().toLowerCase();
  let number = normalized;
  let multiplier = 1;
  if (normalized.endsWith("k")) {
    number = normalized.slice(0, -1);
    multiplier = 1_000;
  } else if (normalized.endsWith("m")) {
    number = normalized.slice(0, -1);
    multiplier = 1_000_000;
  }
  if (
    !number ||
    [...number].some((character) => !/[0-9.]/.test(character)) ||
    number.split(".").length > 2
  ) {
    return null;
  }
  const value = Number(number);
  if (!Number.isFinite(value) || value <= 0) return null;
  const tokens = Math.round(value * multiplier);
  if (!Number.isFinite(tokens) || tokens < 1 || tokens > Number.MAX_SAFE_INTEGER) {
    return null;
  }
  return tokens;
}

export function swarmTaskPrompt(task: string): string {
  return `[/swarm] ${task}\n\n这是用户交给你的 swarm 任务。先理解任务与仓库现状，评估复杂度：简单任务直接完成；复杂任务按可独立并行的子问题用 "$DOT_CODE_EXE" field spawn --name <name> --role <role> "<明确子任务>" 拆分子 Worker（遵守 workers 预算），所有 Worker 在同一 worktree 共享同一共享场。用 field append/read/wait 同步目标、claim、约定、发现和结果；不要为了拆而拆，最后汇总并验证。`;
}

/** Filter for the desktop menu; matches names/aliases first, then description. */
export function filterSlashCommands(query: string): SlashCommandSpec[] {
  const needle = query.toLowerCase();
  const scored: { spec: SlashCommandSpec; score: number }[] = [];
  for (const spec of SLASH_COMMANDS) {
    const names = commandNames(spec).map((name) => name.toLowerCase());
    let score = -1;
    if (names.some((name) => name.startsWith(needle))) score = 0;
    else if (names.some((name) => name.includes(needle))) score = 1;
    else if (spec.label.toLowerCase().includes(needle)) score = 2;
    else if (spec.description.toLowerCase().includes(needle)) score = 3;
    if (score >= 0) scored.push({ spec, score });
  }
  return scored
    .sort((a, b) => a.score - b.score)
    .map((entry) => entry.spec);
}
