import { effect, PanResponder, platform, Scroll, signal, Storage, Text, untracked, View } from "nsh";
import { CodeText, Input, Terminal, type TerminalRef } from "nsh-glyph";
import type { AppModel } from "./app-model";
import { tr } from "./i18n";
import { IconButton } from "./ui-kit";
import type { TerminalInfoRow, TerminalReadRow } from "./workspace-types";
import { parseJson } from "./workspace-state";

const TERM_HEIGHT_KEY = "dotcode.termHeight";
const MIN_TERM_HEIGHT = 120;
const MAX_TERM_HEIGHT = 720;
const DEFAULT_TERM_HEIGHT = 280;
const TUI_OUTPUT_LIMIT = 8000;

function cleanTerminalOutput(raw: string): string {
  return raw
    .replace(/\x1b\][^\x07\x1b]*(?:\x07|\x1b\\)?/g, "")
    .replace(/\x1b\[[0-?]*[ -/]*[@-~]/g, "")
    .replace(/\r\n/g, "\n")
    .replace(/\r/g, "\n")
    .replace(/[\u0000-\u0008\u000b\u000c\u000e-\u001f\u007f]/g, "");
}

function appendTerminalOutput(current: string, addition: string): string {
  const next = current + cleanTerminalOutput(addition);
  return next.length > TUI_OUTPUT_LIMIT
    ? next.slice(next.length - TUI_OUTPUT_LIMIT)
    : next;
}

interface TerminalListResult {
  ok: boolean;
  items?: TerminalInfoRow[];
  error?: string;
}

interface TerminalStartResult {
  ok: boolean;
  terminal?: TerminalReadRow;
  error?: string;
}

interface TerminalReadResult {
  ok: boolean;
  item?: TerminalReadRow;
  error?: string;
}

interface TerminalWriteResult {
  ok: boolean;
  error?: string;
}

function shortCwd(cwd: string): string {
  if (!cwd) {
    return "";
  }
  const parts = cwd.split("/").filter((part) => part.length > 0);
  if (parts.length <= 2) {
    return cwd;
  }
  return `…/${parts.slice(-2).join("/")}`;
}

export function TerminalDock(props: { model: AppModel }) {
  const model = props.model;
  const terminals = signal<TerminalInfoRow[]>([]);
  const activeId = signal<string | null>(null);
  const status = signal("Terminal");
  const creating = signal(false);
  const height = signal(DEFAULT_TERM_HEIGHT);
  const commandTick = signal(0);
  const tuiOutput = signal("");
  const tuiCommand = signal("");
  let termRef: TerminalRef | undefined;
  let pollCursor = 0;
  let lastOutputAt = 0;
  let hasAttached = false;
  let lastCommandSeq = 0;
  let pendingCommand: { sid: string; command: string; name: string | null } | null = null;
  let dragFrom = DEFAULT_TERM_HEIGHT;

  const clampHeight = (value: number) =>
    Math.max(MIN_TERM_HEIGHT, Math.min(MAX_TERM_HEIGHT, value));

  Promise.resolve(Storage.getItem(TERM_HEIGHT_KEY))
    .then((raw) => {
      if (!raw) {
        return;
      }
      const parsed = Number(raw);
      if (Number.isFinite(parsed)) {
        height.set(clampHeight(parsed));
      }
    })
    .catch(() => {});

  const saveHeight = (value: number) => {
    Promise.resolve(Storage.setItem(TERM_HEIGHT_KEY, String(value))).catch(() => {});
  };

  const stepHeight = (delta: number) => {
    const next = clampHeight(height() + delta);
    height.set(next);
    saveHeight(next);
  };

  const panResponder = PanResponder.create({
    onStartShouldSetPanResponder: () => true,
    onMoveShouldSetPanResponder: () => true,
    onPanResponderGrant: () => {
      dragFrom = height();
    },
    onPanResponderMove: (_event, gesture) => {
      height.set(clampHeight(dragFrom - gesture.dy));
    },
    onPanResponderRelease: (_event, gesture) => {
      const next = clampHeight(dragFrom - gesture.dy);
      height.set(next);
      saveHeight(next);
    },
    onPanResponderTerminate: (_event, gesture) => {
      const next = clampHeight(dragFrom - gesture.dy);
      height.set(next);
      saveHeight(next);
    },
    onPanResponderTerminationRequest: () => false,
  });

  const snapshot = () => model.state();
  const sessionId = () => model.activeId();

  const applyItem = (item: TerminalReadRow) => {
    if (item.reset) {
      termRef?.reset();
      tuiOutput.set("");
    }
    if (item.output) {
      termRef?.write(item.output);
      tuiOutput.update((current) => appendTerminalOutput(current, item.output));
      lastOutputAt = Date.now();
    }
    pollCursor = item.cursor;
    terminals.update((items) =>
      items.map((existing) => {
        if (existing.id !== item.id) {
          return existing;
        }
        return {
          ...existing,
          name: item.name,
          cwd: item.cwd,
          cols: item.cols,
          rows: item.rows,
          running: item.running,
          exit: item.exit,
        };
      }),
    );
    if (item.running) {
      status.set(shortCwd(item.cwd));
    } else {
      const code = item.exit?.code;
      const sig = item.exit?.signal;
      status.set(`Exited (${code ?? (sig !== null && sig !== undefined ? `signal ${sig}` : "?")}) · ${shortCwd(item.cwd)}`);
    }
  };

  const startTerminal = (sid: string, command: string | null = null, name: string | null = null) => {
    if (creating()) {
      return;
    }
    if (!model.client.terminalStart) {
      status.set("Integrated terminals are not available in this host build.");
      return;
    }
    creating.set(true);
    const raw = model.client.terminalStart(sid, 100, 30, command, name);
    creating.set(false);
    const parsed = parseJson<TerminalStartResult | null>(raw, null);
    if (!parsed || !parsed.ok || !parsed.terminal) {
      status.set(parsed?.error ?? "Could not start a terminal.");
      return;
    }
    const terminal = parsed.terminal;
    terminals.update((items) =>
      items.some((item) => item.id === terminal.id) ? items : [...items, terminal],
    );
    activeId.set(terminal.id);
    status.set(shortCwd(terminal.cwd));
    pollCursor = 0;
    tuiOutput.set("");
    tuiCommand.set("");
    termRef?.reset();
    lastOutputAt = Date.now();
    setTimeout(() => {
      termRef?.focus();
    }, 40);
  };

  effect(() => {
    const request = model.terminalCommand();
    if (!request || request.seq === lastCommandSeq) {
      return;
    }
    lastCommandSeq = request.seq;
    let sid = model.activeId();
    if (!sid) {
      if (!model.client.createSession) {
        status.set("Could not start a conversation for this command.");
        return;
      }
      const current = snapshot();
      const cwd = current.cwd || current.currentProject.cwd || "";
      const created = parseJson<{ ok?: boolean; id?: string; error?: string } | null>(
        model.client.createSession(cwd),
        null,
      );
      if (!created || !created.ok || !created.id) {
        status.set(created?.error ?? "Could not start a conversation for this command.");
        return;
      }
      sid = created.id;
      pendingCommand = { sid, command: request.command, name: request.name ?? null };
      model.refresh();
      model.client.select(sid);
      model.refresh();
    } else {
      pendingCommand = { sid, command: request.command, name: request.name ?? null };
    }
    model.terminalOpen.set(true);
    commandTick.update((value) => value + 1);
  });

  effect(() => {
    const open = model.terminalOpen();
    const sid = model.activeId();
    commandTick();
    if (!open) {
      return;
    }
    if (!sid) {
      terminals.set([]);
      activeId.set(null);
      status.set("A terminal belongs to a conversation. Send a first message, or create one.");
      return;
    }
    if (!model.client.terminalList) {
      terminals.set([]);
      activeId.set(null);
      status.set("Integrated terminals are not available in this host build.");
      return;
    }
    const parsed = parseJson<TerminalListResult | null>(
      model.client.terminalList(sid),
      null,
    );
    if (!parsed || !parsed.ok) {
      terminals.set([]);
      activeId.set(null);
      status.set(parsed?.error ?? "Could not list terminals.");
      return;
    }
    const items = parsed.items ?? [];
    terminals.set(items);
    if (pendingCommand && pendingCommand.sid === sid) {
      const request = pendingCommand;
      pendingCommand = null;
      startTerminal(sid, request.command, request.name);
      return;
    }
    if (items.length === 0) {
      activeId.set(null);
      startTerminal(sid);
      return;
    }
    const current = untracked(() => activeId());
    const keep = current && items.some((item) => item.id === current) ? current : items[0].id;
    if (keep !== untracked(() => activeId())) {
      activeId.set(keep);
      pollCursor = 0;
      tuiOutput.set("");
      tuiCommand.set("");
      termRef?.reset();
    }
    const active = items.find((item) => item.id === keep);
    if (active) {
      status.set(
        active.running
          ? shortCwd(active.cwd)
          : `Exited (${active.exit?.code ?? "?"}) · ${shortCwd(active.cwd)}`,
      );
    }
  });

  effect(() => {
    const open = model.terminalOpen();
    const sid = model.activeId();
    const id = activeId();
    if (!open || !sid || !id) {
      return;
    }
    if (!model.client.terminalRead) {
      status.set("Integrated terminals are not available in this host build.");
      return;
    }
    let cancelled = false;
    let timer = 0;
    const poll = () => {
      if (cancelled) {
        return;
      }
      const raw = model.client.terminalRead?.(sid, id, pollCursor) ?? "";
      const parsed = parseJson<TerminalReadResult | null>(raw, null);
      if (!parsed || !parsed.ok || !parsed.item) {
        status.set(parsed?.error ?? "Terminal read failed.");
        timer = setTimeout(poll, 600);
        return;
      }
      applyItem(parsed.item);
      const delay = Date.now() - lastOutputAt < 2000 ? 60 : 250;
      timer = setTimeout(poll, delay);
    };
    if (!hasAttached) {
      hasAttached = true;
      termRef?.reset();
    }
    poll();
    return () => {
      cancelled = true;
      clearTimeout(timer);
    };
  });

  const selectTerminal = (id: string) => {
    if (activeId() === id) {
      termRef?.focus();
      return;
    }
    activeId.set(id);
    pollCursor = 0;
    tuiOutput.set("");
    tuiCommand.set("");
    termRef?.reset();
    const item = terminals().find((existing) => existing.id === id);
    if (item) {
      status.set(
        item.running
          ? shortCwd(item.cwd)
          : `Exited (${item.exit?.code ?? "?"}) · ${shortCwd(item.cwd)}`,
      );
    }
    setTimeout(() => termRef?.focus(), 40);
  };

  const closeTerminal = (id: string) => {
    const sid = sessionId();
    if (!sid) {
      return;
    }
    if (model.client.terminalClose) {
      model.client.terminalClose(sid, id);
    }
    const remaining = terminals().filter((item) => item.id !== id);
    terminals.set(remaining);
    if (activeId() === id) {
      const next = remaining[0] ?? null;
      activeId.set(next ? next.id : null);
      pollCursor = 0;
      tuiOutput.set("");
      tuiCommand.set("");
      termRef?.reset();
      if (!next) {
        model.terminalOpen.set(false);
      }
    }
  };

  const sendData = (data: string) => {
    const sid = sessionId();
    const id = activeId();
    if (!sid || !id || !model.client.terminalWrite) {
      return;
    }
    const raw = model.client.terminalWrite(sid, id, data);
    const parsed = parseJson<TerminalWriteResult | null>(raw, null);
    if (parsed && !parsed.ok) {
      status.set(parsed.error ?? "Terminal input failed.");
    }
  };

  const sendInterrupt = () => {
    sendData("\u0003");
    termRef?.focus();
  };

  const clearScreen = () => {
    tuiOutput.set("");
    termRef?.write("\u001b[H\u001b[2J\u001b[3J");
    sendData("\u000c");
    termRef?.focus();
  };

  const resize = (cols: number, rows: number) => {
    const sid = sessionId();
    const id = activeId();
    if (!sid || !id || !model.client.terminalResize) {
      return;
    }
    const item = terminals().find((existing) => existing.id === id);
    if (item && item.cols === cols && item.rows === rows) {
      return;
    }
    if (model.client.terminalResize(sid, id, cols, rows)) {
      terminals.update((items) =>
        items.map((existing) =>
          existing.id === id ? { ...existing, cols, rows } : existing,
        ),
      );
    }
  };

  const active = () =>
    terminals().find((item) => item.id === activeId()) ?? null;

  const activeTerminal = () => active();

  return (
    <If when={model.terminalOpen()}>
      <View
        testID="terminal-dock"
        style={{ height: height() }}
        class="flex w-full min-w-0 shrink-0 flex-col border-t border-border bg-background"
      >
        <View
          testID="terminal-grip"
          {...panResponder.panHandlers}
          accessibilityLabel={
            platform.idiom === "terminal" ? undefined : `Resize terminal, ${height()} px`
          }
          style={platform.idiom === "terminal" ? undefined : { cursor: "row-resize" }}
          class={`flex w-full shrink-0 items-center justify-center border-b border-border bg-card ${
            platform.idiom === "terminal" ? "h-8" : "h-3"
          }`}
        >
          <If when={platform.idiom === "terminal"}>
            <View class="flex h-full w-full flex-row items-center justify-center gap-3">
              <View
                role="button"
                focusable
                accessibilityLabel="Shrink terminal"
                onPress={() => stepHeight(-40)}
                class="flex h-7 cursor-pointer items-center px-2 hover:bg-secondary"
              >
                <Text class="font-mono text-[11px] text-muted-foreground">−</Text>
              </View>
              <Text class="font-mono text-[9px] leading-none text-muted-foreground">
                {`${height()}px`}
              </Text>
              <View
                role="button"
                focusable
                accessibilityLabel="Grow terminal"
                onPress={() => stepHeight(40)}
                class="flex h-7 cursor-pointer items-center px-2 hover:bg-secondary"
              >
                <Text class="font-mono text-[11px] text-muted-foreground">+</Text>
              </View>
            </View>
          </If>
          <If when={platform.idiom !== "terminal"}>
            <Text class="font-mono text-[9px] leading-none text-muted-foreground">
              {`${height()}px`}
            </Text>
          </If>
        </View>
        <View class="flex w-full min-w-0 shrink-0 flex-row items-center gap-1 border-b border-border bg-card px-2 py-1">
          <View class="flex min-w-0 flex-1 flex-row items-center gap-0.5 flex-wrap">
            {terminals().map((item, index) => (
              <View
                class={`flex shrink-0 flex-row items-center gap-0.5 ${
                  item.id === activeId() ? "bg-secondary" : ""
                }`}
              >
                <View
                  role="button"
                  focusable
                  accessibilityLabel={item.name || `Terminal ${index + 1}`}
                  onPress={() => selectTerminal(item.id)}
                  class="flex h-7 cursor-pointer flex-row items-center gap-1.5 px-2 hover:bg-secondary"
                >
                  <Text
                    class={`font-mono text-[11px] ${
                      item.id === activeId() ? "font-bold text-foreground" : "text-muted-foreground"
                    }`}
                  >
                    {item.name || `Terminal ${index + 1}`}
                  </Text>
                  <If when={item.running}>
                    <Text class="font-mono text-[10px] text-primary">●</Text>
                  </If>
                </View>
                <IconButton
                  icon="close"
                  terminalGlyph="×"
                  label={`Close ${
                    item.name || `Terminal ${index + 1}`
                  }`}
                  onPress={() => closeTerminal(item.id)}
                />
              </View>
            ))}
            <IconButton
              icon="plus"
              terminalGlyph="+"
              label="New terminal"
              disabled={sessionId() === null || creating()}
              onPress={() => {
                const current = sessionId();
                if (current) {
                  startTerminal(current);
                }
              }}
            />
          </View>
          <View
            role="button"
            focusable
            accessibilityLabel="Send Ctrl-C"
            onPress={sendInterrupt}
            class="flex h-7 cursor-pointer items-center px-2 hover:bg-secondary"
          >
            <Text class="font-mono text-[11px] text-muted-foreground">^C</Text>
          </View>
          <View
            role="button"
            focusable
            accessibilityLabel={tr("Clear the screen")}
            onPress={clearScreen}
            class="flex h-7 cursor-pointer items-center px-2 hover:bg-secondary"
          >
            <Text class="font-mono text-[11px] text-muted-foreground">{tr("Clear")}</Text>
          </View>
          <IconButton
            icon="chevron-down"
            terminalGlyph={`[${tr("Hide")}]`}
            label={tr("Hide the terminal", "隐藏终端")}
            onPress={() => model.terminalOpen.set(false)}
          />
        </View>

        <If when={sessionId() !== null && activeTerminal() !== null}>
          <If when={platform.idiom === "terminal"}>
            <View testID="terminal-tui" class="flex min-h-0 flex-1 flex-col gap-1 p-2">
              <Scroll class="min-h-0 flex-1" contentClass="w-full min-w-0">
                <CodeText
                  text={tuiOutput().length > 0 ? tuiOutput() : status()}
                  selectable
                  wrap
                  accessibilityLabel="Terminal output"
                />
              </Scroll>
              <Input
                value={tuiCommand()}
                placeholder="Type a command and press Enter"
                accessibilityLabel="Terminal command"
                autoCorrect={false}
                submitBehavior="submit"
                class="h-8 w-full min-w-0"
                onChange={(event) => tuiCommand.set(event.value)}
                onSubmit={() => {
                  const command = tuiCommand().trim();
                  if (!command) {
                    return;
                  }
                  tuiCommand.set("");
                  sendData(`${command}\r`);
                }}
              />
            </View>
          </If>
          <If when={platform.idiom !== "terminal"}>
            <View class="flex min-h-0 flex-1 flex-col">
              <Terminal
                ref={(node) => {
                  termRef = node;
                }}
                class="min-h-0 flex-1"
                scrollback={3000}
                fontSize={12.5}
                lineHeight={17}
                cursorBlink
                accessibilityLabel="Terminal"
                onData={(event) => sendData(event.data)}
                onResize={(event) => resize(event.cols, event.rows)}
              />
            </View>
          </If>
        </If>
        <If when={sessionId() !== null && activeTerminal() === null}>
          <View class="flex min-h-0 flex-1 items-center justify-center p-4">
            <Text class="font-mono text-xs text-muted-foreground">{status()}</Text>
          </View>
        </If>
        <If when={sessionId() === null}>
          <View class="flex min-h-0 flex-1 items-center justify-center p-4">
            <Text class="font-mono text-xs text-muted-foreground">{status()}</Text>
          </View>
        </If>

        <View class="flex w-full shrink-0 flex-row items-center gap-2 border-t border-border bg-card px-2 py-1">
          <Text class="min-w-0 flex-1 truncate font-mono text-[10px] text-muted-foreground">
            {status()}
          </Text>
          <Text class="shrink-0 font-mono text-[10px] text-muted-foreground">
            {platform.idiom === "terminal"
              ? "Output stays local."
              : "Output stays local and is never sent to the model automatically."}
          </Text>
        </View>
      </View>
    </If>
  );
}
