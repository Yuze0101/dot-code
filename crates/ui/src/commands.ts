export interface BuiltinCommand {
  name: string;
  description: string;
}

export const BUILTIN_COMMANDS: BuiltinCommand[] = [
  { name: "/new", description: "start a new session in this folder" },
  { name: "/model", description: "switch the model" },
  { name: "/effort", description: "reasoning effort" },
  { name: "/diff", description: "what the files changed since your last message" },
  { name: "/undo", description: "put the files back as they were before your last message" },
  { name: "/rewind", description: "go back to before one of your messages" },
  { name: "/context", description: "look inside the model's context" },
  { name: "/rename", description: "give this session a title" },
  { name: "/export", description: "save this session as a web page" },
  { name: "/copy", description: "copy the model's last reply" },
  { name: "/pin", description: "pin this session to the top of its project, or unpin it" },
  { name: "/archive", description: "archive this session (search still finds it)" },
  { name: "/mcp", description: "MCP servers" },
  { name: "/skills", description: "the skills a session here is told about" },
  { name: "/login", description: "sign in, or add an API key" },
  { name: "/settings", description: "theme, notifications and the rest" },
  { name: "/help", description: "keys and commands" },
];

export const BUILTIN_MESSAGE_COMMANDS: { name: string; description: string; body: string }[] = [
  {
    name: "init",
    description: "write an AGENTS.md for this project",
    body: "Inspect this repository and create or update an AGENTS.md file that explains its structure, build and test commands, coding conventions, and architecture invariants so future coding sessions can work without rediscovering them.",
  },
  {
    name: "review",
    description: "review the current changes for bugs and risks",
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
