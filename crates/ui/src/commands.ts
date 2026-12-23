import { t } from "nsh/i18n";

export interface BuiltinCommand {
  name: string;
  description: string;
}

export const BUILTIN_COMMANDS: BuiltinCommand[] = [
  {
    name: "/new",
    get description() {
      return t("commands.builtin.new.description");
    },
  },
  {
    name: "/model",
    get description() {
      return t("commands.builtin.model.description");
    },
  },
  {
    name: "/effort",
    get description() {
      return t("commands.builtin.effort.description");
    },
  },
  {
    name: "/diff",
    get description() {
      return t("commands.builtin.diff.description");
    },
  },
  {
    name: "/undo",
    get description() {
      return t("commands.builtin.undo.description");
    },
  },
  {
    name: "/rewind",
    get description() {
      return t("commands.builtin.rewind.description");
    },
  },
  {
    name: "/context",
    get description() {
      return t("commands.builtin.context.description");
    },
  },
  {
    name: "/rename",
    get description() {
      return t("commands.builtin.rename.description");
    },
  },
  {
    name: "/export",
    get description() {
      return t("commands.builtin.export.description");
    },
  },
  {
    name: "/copy",
    get description() {
      return t("commands.builtin.copy.description");
    },
  },
  {
    name: "/pin",
    get description() {
      return t("commands.builtin.pin.description");
    },
  },
  {
    name: "/archive",
    get description() {
      return t("commands.builtin.archive.description");
    },
  },
  {
    name: "/mcp",
    get description() {
      return t("commands.builtin.mcp.description");
    },
  },
  {
    name: "/skills",
    get description() {
      return t("commands.builtin.skills.description");
    },
  },
  {
    name: "/login",
    get description() {
      return t("commands.builtin.login.description");
    },
  },
  {
    name: "/settings",
    get description() {
      return t("commands.builtin.settings.description");
    },
  },
  {
    name: "/help",
    get description() {
      return t("commands.builtin.help.description");
    },
  },
  {
    name: "/fork",
    get description() {
      return t("commands.builtin.fork.description");
    },
  },
  {
    name: "/resume",
    get description() {
      return t("commands.builtin.resume.description");
    },
  },
  {
    name: "/status",
    get description() {
      return t("commands.builtin.status.description");
    },
  },
  {
    name: "/usage",
    get description() {
      return t("commands.builtin.usage.description");
    },
  },
  {
    name: "/logout",
    get description() {
      return t("commands.builtin.logout.description");
    },
  },
  {
    name: "/thinking",
    get description() {
      return t("commands.builtin.thinking.description");
    },
  },
  {
    name: "/theme",
    get description() {
      return t("commands.builtin.theme.description");
    },
  },
  {
    name: "/vim",
    get description() {
      return t("commands.builtin.vim.description");
    },
  },
  {
    name: "/mouse",
    get description() {
      return t("commands.builtin.mouse.description");
    },
  },
  {
    name: "/quit",
    get description() {
      return t("commands.builtin.quit.description");
    },
  },
];

export const BUILTIN_ALIASES: Record<string, string> = {
  "/exit": "/quit",
  "/clear": "/new",
  "/branch": "/fork",
};

export function resolveBuiltinAlias(name: string): string {
  return BUILTIN_ALIASES[name] ?? name;
}

export function isBuiltinCommand(name: string): boolean {
  const resolved = resolveBuiltinAlias(name);
  return BUILTIN_COMMANDS.some((command) => command.name === resolved);
}

export const BUILTIN_MESSAGE_COMMANDS: { name: string; description: string; body: string }[] = [
  {
    name: "init",
    get description() {
      return t("commands.message.init.description");
    },
    body: "Inspect this repository and create or update an AGENTS.md file that explains its structure, build and test commands, coding conventions, and architecture invariants so future coding sessions can work without rediscovering them.",
  },
  {
    name: "review",
    get description() {
      return t("commands.message.review.description");
    },
    body: "Review the current uncommitted changes for correctness issues, security risks, missing tests, and maintainability problems. Report concrete findings with file and line references before making any edits.",
  },
];

export interface MessageCommand {
  name: string;
  description: string;
  body: string;
  kind: string;
}

export function expandMessageCommand(command: MessageCommand, args: string): string {
  const body = args.trim().length > 0 ? `${command.body}\n\n${args.trim()}` : command.body;
  if (command.kind === "skill") {
    return `Use the skill "${command.name}":\n\n${body}`;
  }
  return body;
}
