import {
  cleanup,
  Clipboard,
  effect,
  Image,
  keymap,
  platform,
  Scroll,
  signal,
  Storage,
  Text,
  View,
} from "nsh";
import { writeFile } from "fs/promises";
import {
  Attachment,
  Badge,
  Button,
  Composer,
  Input,
  NativeSelect,
  PixelIcon,
  Popover,
  PopoverContent,
  PopoverTrigger,
  Spinner,
  ToggleGroup,
  ToggleGroupItem,
  type ComposerRef,
} from "nsh-glyph";
import type { AppModel, AttachmentDraft } from "./app-model";
import { ApprovalQueue } from "./components/ApprovalQueue";
import { QuestionCard, type QuestionCardResponse } from "./components/QuestionCard";
import {
  Divider,
  IconButton,
  MenuHeading,
  MenuPanel,
  MenuRow,
  NoticeBanner,
  WithTooltip,
} from "./ui-kit";
import type { ProfileInfo, Snapshot, UserCommandRow } from "./workspace-types";
import { compactUi, tr } from "./i18n";
import {
  BUILTIN_COMMANDS,
  BUILTIN_MESSAGE_COMMANDS,
  expandMessageCommand,
  type MessageCommand,
} from "./commands";
import {
  formatBytes,
  formatTokens,
  parseActionResult,
  parseJson,
} from "./workspace-state";

const FAVORITES_KEY = "dotcode.modelFavorites";
const EFFORTS = ["default", "low", "medium", "high", "max"] as const;

function attachmentGlyph(attachment: AttachmentDraft): string {
  if (attachment.kind === "image") {
    return "IMG";
  }
  if (attachment.kind === "text") {
    return "TXT";
  }
  return "FILE";
}

function attachmentMeta(attachment: AttachmentDraft): string {
  const size =
    attachment.resized && attachment.originalBytes
      ? `${formatBytes(attachment.originalBytes)} -> ${formatBytes(attachment.size)}`
      : formatBytes(attachment.size);
  return `${attachment.mime || attachment.kind} · ${size}${attachment.truncated ? " · truncated" : ""}`;
}

function modelLabel(id: string): string {
  const name = String(id || "").split("/").pop() ?? "";
  return name || id || "NO MODEL";
}

function currentConnection(snapshot: Snapshot): string {
  return (
    snapshot.connection ||
    snapshot.profiles.find((profile) => profile.default)?.name ||
    snapshot.profiles[0]?.name ||
    ""
  );
}

function ModelChip(props: { model: AppModel }) {
  const model = props.model;
  const open = signal(false);
  const pickedConnection = signal("");
  const query = signal("");
  const favorites = signal<Record<string, string[]>>({});
  const handledPanel = signal(0);
  let favoritesLoaded = false;

  effect(() => {
    if (favoritesLoaded) {
      return;
    }
    favoritesLoaded = true;
    Promise.resolve(Storage.getItem(FAVORITES_KEY))
      .then((raw) => {
        if (!raw) {
          return;
        }
        const parsed = parseJson<Record<string, string[]>>(raw, {});
        favorites.set(parsed);
      })
      .catch(() => {});
  });

  const snapshot = () => model.state();
  const profiles = () => snapshot().profiles;
  const connection = () => pickedConnection() || currentConnection(snapshot());
  const profile = (): ProfileInfo | null =>
    profiles().find((item) => item.name === connection()) ?? null;
  const catalog = () => snapshot().models;
  const loading = () => catalog().loading;
  const error = () =>
    catalog().connection && catalog().connection !== connection()
      ? null
      : catalog().error;
  const favoriteIds = () => favorites()[connection()] ?? [];
  const toggleFavorite = (modelId: string) => {
    const current = favorites()[connection()] ?? [];
    const next = current.includes(modelId)
      ? current.filter((item) => item !== modelId)
      : [...current, modelId];
    const map = { ...favorites(), [connection()]: next };
    favorites.set(map);
    Promise.resolve(Storage.setItem(FAVORITES_KEY, JSON.stringify(map))).catch(() => {});
  };
  const availableModels = () => {
    const ids = catalog().models.map((item) => item.id);
    const fallback = profile()?.model;
    if (fallback && !ids.includes(fallback)) {
      ids.unshift(fallback);
    }
    const current = snapshot().model;
    if (current && current !== "NO MODEL" && !ids.includes(current)) {
      ids.unshift(current);
    }
    return ids;
  };
  const filteredModels = () => {
    const q = query().trim().toLowerCase();
    const ids = availableModels();
    if (!q) {
      return ids;
    }
    return ids.filter((id) => id.toLowerCase().includes(q));
  };
  const favoriteModels = () => {
    const filtered = new Set(filteredModels());
    return favoriteIds().filter((id) => filtered.has(id));
  };
  const otherModels = () => {
    const stars = new Set(favoriteIds());
    return filteredModels().filter((id) => !stars.has(id));
  };
  const exactMatch = () => {
    const q = query().trim().toLowerCase();
    return availableModels().some((id) => id.toLowerCase() === q);
  };

  const loadFor = (conn: string) => {
    pickedConnection.set(conn);
    if (conn) {
      model.client.loadModels(conn);
    }
  };

  const close = () => open.set(false);

  effect(() => {
    const request = model.composerPanel();
    if (!request || request.seq === handledPanel()) {
      return;
    }
    handledPanel.set(request.seq);
    if (snapshot().model === "NO MODEL") {
      model.toast("Choose a connection and model first.", undefined, "danger");
      model.openSettings("models");
      return;
    }
    const conn = currentConnection(snapshot());
    pickedConnection.set(conn);
    query.set("");
    if (conn && !snapshot().models.loading) {
      model.client.loadModels(conn);
    }
    open.set(true);
  });

  const chooseModel = (modelId: string) => {
    const conn = connection();
    if (!conn) {
      model.toast("Choose a connection first.", undefined, "danger");
      return;
    }
    if (snapshot().running) {
      model.toast("Wait for the current turn to end before switching models.", undefined, "danger");
      return;
    }
    if (snapshot().activeId) {
      const raw = model.client.selectModel(conn, modelId);
      const result = parseJson<{ ok: boolean; error?: string }>(raw, { ok: false });
      if (!result.ok) {
        model.toast(result.error ?? "Could not select this model.", undefined, "danger");
        return;
      }
    } else {
      const saved = parseJson<{ ok: boolean; error?: string }>(
        model.client.setDefaultModel(conn, modelId),
        { ok: false },
      );
      if (!saved.ok) {
        model.toast(saved.error ?? "Could not set the default model.", undefined, "danger");
        return;
      }
      const connectionResult = parseJson<{ ok: boolean; error?: string }>(
        model.client.setDefaultConnection(conn),
        { ok: false },
      );
      if (!connectionResult.ok) {
        model.toast(
          connectionResult.error ?? "Could not select this connection.",
          undefined,
          "danger",
        );
      }
    }
    model.refresh();
    close();
  };

  const setEffort = (value: string) => {
    if (snapshot().running) {
      return;
    }
    const effort = value === "default" ? null : value;
    const raw = model.client.setReasoningEffort?.(effort) ?? "";
    if (!model.client.setReasoningEffort) {
      model.toast("Reasoning effort is not available in this host build.", undefined, "danger");
      return;
    }
    const result = parseJson<{ ok: boolean; error?: string }>(raw, { ok: false });
    if (!result.ok) {
      model.toast(result.error ?? "Could not change reasoning effort.", undefined, "danger");
      return;
    }
    model.refresh();
  };

  const effortValue = () => snapshot().reasoningEffort ?? "default";
  const effortOptions = () => {
    const current = snapshot().reasoningEffort;
    if (current && !EFFORTS.includes(current as (typeof EFFORTS)[number])) {
      return ["default", "low", "medium", "high", "max", current];
    }
    return [...EFFORTS];
  };

  const modelText = () => {
    const current = snapshot().model;
    return current === "NO MODEL" ? tr("No model") : modelLabel(current);
  };

  const hasReadyProfile = () =>
    snapshot().profiles.some((profile) => profile.credentialReady);

  const effortHint = () => {
    const effort = snapshot().reasoningEffort;
    return effort ? effort.toUpperCase() : "";
  };

  return (
    <Popover
      placement="top"
      align="end"
      open={open()}
      onOpenChange={({ open: next }) => {
        open.set(next);
        if (next) {
          const conn = currentConnection(snapshot());
          pickedConnection.set(conn);
          query.set("");
          if (conn && !snapshot().models.loading) {
            model.client.loadModels(conn);
          }
        }
      }}
    >
      <PopoverTrigger
        label={null}
        accessibilityLabel={`Model ${snapshot().model}. Open model and reasoning effort picker.`}
        disabled={
          snapshot().running || (snapshot().model === "NO MODEL" && !hasReadyProfile())
        }
        class={`cursor-pointer border bg-background ${
          platform.idiom === "terminal" ? "px-1.5 py-0.5" : "px-2.5 py-1"
        } ${
          snapshot().model === "NO MODEL" ? "border-border" : "border-border hover:border-primary"
        }`}
      >
        <View class="flex min-w-0 flex-row items-center gap-1.5">
          <If when={platform.idiom !== "terminal"}>
            <PixelIcon name="sparkles" size="sm" tone="muted" />
          </If>
          <Text class="max-w-[180px] truncate font-mono text-xs font-bold text-foreground">
            {snapshot().model === "NO MODEL" ? tr("No model") : modelText()}
          </Text>
          <If when={effortHint().length > 0}>
            <Text class="shrink-0 font-mono text-[11px] text-muted-foreground">
              {effortHint()}
            </Text>
          </If>
          <If when={platform.idiom === "terminal"}>
            <Text class="shrink-0 font-mono text-[11px] text-muted-foreground">▾</Text>
          </If>
          <If when={platform.idiom !== "terminal"}>
            <PixelIcon name="chevron-down" size="xs" tone="muted" />
          </If>
        </View>
      </PopoverTrigger>
      <PopoverContent contentClass="w-[360px] p-0">
        <MenuPanel class="w-full max-w-[360px]">
          <View class="flex w-full min-w-0 flex-col gap-2 p-2">
            <If when={!snapshot().activeId && profiles().length > 0}>
              <NativeSelect
                options={profiles().map((item) => ({
                  value: item.name,
                  title: item.credentialReady
                    ? item.label
                    : `${item.label} · needs setup`,
                }))}
                value={connection()}
                accessibilityLabel="Connection"
                size="sm"
                onChange={(event) => loadFor(event.value)}
              />
            </If>
            <Input
              value={query()}
              placeholder="Search models, connections or sources"
              accessibilityLabel="Search models"
              autoFocus
              autoCorrect={false}
              class="h-8 w-full"
              onChange={(event) => query.set(event.value)}
              onKeyPress={(event) => {
                if (event.key === "Enter") {
                  const first = filteredModels()[0];
                  if (first) {
                    chooseModel(first);
                  } else if (query().trim().length > 0) {
                    chooseModel(query().trim());
                  }
                } else if (event.key === "Escape") {
                  close();
                }
              }}
            />
          </View>
          <Scroll class="max-h-[280px] w-full min-w-0">
            <View class="flex w-full min-w-0 flex-col">
            <If when={loading()}>
              <View class="flex flex-row items-center gap-2 px-2.5 py-2">
                <Spinner variant="matrix" size="sm" accessibilityLabel="Loading models" />
                <Text class="font-mono text-xs text-muted-foreground">Loading models…</Text>
              </View>
            </If>
            <If when={!loading() && (error() ?? "").length > 0}>
              <Text class="px-2.5 py-2 font-mono text-[11px] text-destructive">
                {error() ?? ""}
              </Text>
            </If>
            <If when={!loading() && favoriteModels().length > 0 && query().trim().length === 0}>
              <MenuHeading text="FAVORITES" />
            </If>
            {favoriteModels().map((id) => (
              <View class="flex w-full min-w-0 flex-row items-center gap-1">
                <View
                  role="button"
                  focusable
                  accessibilityLabel={`Use model ${id}`}
                  onPress={() => chooseModel(id)}
                  class="flex min-w-0 flex-1 cursor-pointer flex-row items-center gap-2 px-2.5 py-1.5 hover:bg-secondary"
                >
                  <Text class="min-w-0 flex-1 truncate font-mono text-xs text-foreground">
                    {modelLabel(id)}
                  </Text>
                  <If when={id === snapshot().model}>
                    <PixelIcon name="check" size="xs" tone="primary" />
                  </If>
                </View>
                <IconButton
                  icon="star"
                  terminalGlyph="★"
                  label={`Remove ${id} from favorites`}
                  onPress={() => toggleFavorite(id)}
                />
              </View>
            ))}
            <If when={!loading() && otherModels().length > 0 && query().trim().length === 0}>
              <MenuHeading text={favoriteModels().length > 0 ? "ALL MODELS" : connection() || "MODELS"} />
            </If>
            {otherModels().map((id) => (
              <View class="flex w-full min-w-0 flex-row items-center gap-1">
                <View
                  role="button"
                  focusable
                  accessibilityLabel={`Use model ${id}`}
                  onPress={() => chooseModel(id)}
                  class="flex min-w-0 flex-1 cursor-pointer flex-row items-center gap-2 px-2.5 py-1.5 hover:bg-secondary"
                >
                  <Text class="min-w-0 flex-1 truncate font-mono text-xs text-foreground">
                    {modelLabel(id)}
                  </Text>
                  <If when={id === snapshot().model}>
                    <PixelIcon name="check" size="xs" tone="primary" />
                  </If>
                </View>
                <IconButton
                  icon="star"
                  terminalGlyph="☆"
                  label={`Add ${id} to favorites`}
                  onPress={() => toggleFavorite(id)}
                />
              </View>
            ))}
            <If when={!loading() && query().trim().length > 0 && !exactMatch()}>
              <MenuRow
                label={`Use "${query().trim()}"`}
                icon="plus-box"
                onPress={() => chooseModel(query().trim())}
              />
            </If>
            <If when={!loading() && filteredModels().length === 0 && query().trim().length === 0}>
              <Text class="px-2.5 py-2 font-mono text-[11px] text-muted-foreground">
                This connection does not list its models. Type a model's name to use it.
              </Text>
            </If>
            </View>
          </Scroll>
          <Divider />
          <View class="flex w-full flex-col gap-1 p-2">
            <Text class="font-mono text-[11px] font-bold text-muted-foreground">
              REASONING EFFORT
            </Text>
            <ToggleGroup
              type="single"
              variant="segmented"
              size="xs"
              value={[effortValue()]}
              disabled={snapshot().running}
              onValueChange={(event) => {
                const next = event.value[0];
                if (next) {
                  setEffort(next);
                }
              }}
            >
              {effortOptions().map((effort) => (
                <ToggleGroupItem
                  value={effort}
                  label={effort === "default" ? "AUTO" : effort.toUpperCase()}
                  accessibilityLabel={`Reasoning effort ${effort}`}
                />
              ))}
            </ToggleGroup>
          </View>
          <Divider />
          <MenuRow
            label="Manage connections"
            icon="settings-2"
            onPress={() => {
              close();
              model.openSettings("models");
            }}
          />
        </MenuPanel>
      </PopoverContent>
    </Popover>
  );
}

function AttachButton(props: { model: AppModel }) {
  const model = props.model;
  const open = signal(false);
  const snapshot = () => model.state();
  const close = () => open.set(false);
  const imageCount = () =>
    model.attachments().filter((item) => item.kind === "image").length;
  const pasteImage = async () => {
    try {
      const clipboard = await Clipboard.readImage();
      if (!clipboard) {
        model.toast("The clipboard does not hold an image.");
        return;
      }
      const response = await fetch(clipboard.url);
      const bytes = new Uint8Array(await response.arrayBuffer());
      const target = `/tmp/dotcode-paste-${Date.now()}.png`;
      await writeFile(target, bytes);
      await model.attachPaths([target]);
    } catch {
      model.toast("Could not paste an image from the clipboard here.", undefined, "danger");
    }
  };
  return (
    <Popover
      placement="top"
      align="start"
      open={open()}
      onOpenChange={({ open: next }) => open.set(next)}
    >
      <WithTooltip label="Attach images or files" placement="top" align="start">
        <PopoverTrigger
          label={null}
          accessibilityLabel="Attach images or files"
          disabled={snapshot().status === "waiting"}
          class="flex h-8 w-8 items-center justify-center border border-border bg-background hover:border-primary"
        >
          <If when={platform.idiom === "terminal"}>
            <Text class="font-mono text-xs text-muted-foreground">+</Text>
          </If>
          <If when={platform.idiom !== "terminal"}>
            <PixelIcon name="plus" size="sm" tone="muted" />
          </If>
        </PopoverTrigger>
      </WithTooltip>
      <PopoverContent contentClass="min-w-[220px] p-0">
        <MenuPanel>
          <If when={platform.idiom !== "terminal"}>
            <MenuRow
              label="Choose images…"
              icon="attachment"
              disabled={imageCount() >= 8}
              onPress={() => {
                close();
                void model.attachImages();
              }}
            />
            <MenuRow
              label="Paste image from clipboard"
              icon="copy"
              disabled={imageCount() >= 8}
              onPress={() => {
                close();
                void pasteImage();
              }}
            />
          </If>
          <MenuRow
            label="Attach file by path…"
            icon="file-text"
            onPress={() => {
              close();
              model.prompt({
                title: "Attach file",
                body: "Absolute or project-relative path. Images, text files, and other local files are accepted.",
                placeholder: "/path/to/file",
                confirmLabel: "Attach",
                onConfirm: (value) => {
                  void model.attachPaths([value]);
                },
              });
            }}
          />
        </MenuPanel>
      </PopoverContent>
    </Popover>
  );
}

function BranchChip(props: { model: AppModel }) {
  const model = props.model;
  const open = signal(false);
  const snapshot = () => model.state();
  const branch = () => snapshot().git.branch ?? "";
  const close = () => open.set(false);
  const changedCount = () =>
    snapshot().git.stagedCount +
    snapshot().git.unstagedCount +
    snapshot().git.untrackedCount;
  const createBranch = () => {
    close();
    model.prompt({
      title: "New branch",
      body: "Name for the new branch. Uncommitted changes carry over.",
      placeholder: "feat/my-change",
      confirmLabel: "Create & switch",
      onConfirm: (value) => {
        const name = value.trim();
        if (!name) {
          return;
        }
        if (!model.client.gitBranchAction) {
          model.toast("Branch creation is not available in this host build.", undefined, "danger");
          return;
        }
        const result = parseJson<{ ok: boolean; error?: string }>(
          model.client.gitBranchAction(snapshot().cwd, "create", name),
          { ok: false, error: "Could not create this branch." },
        );
        model.refresh();
        if (!result.ok) {
          model.toast(result.error ?? "Could not create this branch.", undefined, "danger");
        } else {
          model.toast(`Switched to ${name}`);
        }
      },
    });
  };
  const createWorktree = () => {
    close();
    model.prompt({
      title: "New isolated worktree",
      body: "New branch name. A worktree folder is created beside the repository.",
      placeholder: "feat/isolated-change",
      confirmLabel: "Create worktree",
      onConfirm: (value) => {
        const name = value.trim();
        if (!name) {
          return;
        }
        const raw = model.client.createWorktree(snapshot().cwd, name, null);
        const result = parseJson<{ ok: boolean; error?: string; message?: string }>(
          raw,
          { ok: false, error: "Could not create this worktree." },
        );
        model.refresh();
        if (result.ok) {
          model.toast(result.message ?? "Worktree created.");
        } else {
          model.toast(result.error ?? "Could not create this worktree.", undefined, "danger");
        }
      },
    });
  };
  return (
    <If when={snapshot().git.isRepo && branch().length > 0}>
      <Popover
        placement="top"
        align="start"
        open={open()}
        onOpenChange={({ open: next }) => open.set(next)}
      >
        <PopoverTrigger
          label={null}
          accessibilityLabel={`On branch ${branch()}. Open branch menu.`}
          class={`cursor-pointer border border-border bg-background hover:border-primary ${
            platform.idiom === "terminal" ? "px-1.5 py-0.5" : "px-2 py-1"
          }`}
        >
          <View class="flex flex-row items-center gap-1">
            <If when={platform.idiom !== "terminal"}>
              <PixelIcon name="git-branch" size="sm" tone="muted" />
            </If>
            <Text class="max-w-[130px] truncate font-mono text-xs text-foreground">
              {branch()}
            </Text>
            <If when={platform.idiom === "terminal"}>
              <Text class="shrink-0 font-mono text-[11px] text-muted-foreground">▾</Text>
            </If>
            <If when={platform.idiom !== "terminal"}>
              <PixelIcon name="chevron-down" size="xs" tone="muted" />
            </If>
          </View>
        </PopoverTrigger>
        <PopoverContent contentClass="min-w-[230px] p-0">
          <MenuPanel>
            <MenuHeading text="ON BRANCH" />
            <MenuRow
              label={`${branch()} · ${changedCount()} changed`}
              disabled
            />
            <Divider />
            <MenuRow
              label="New branch…"
              icon="git-branch"
              disabled={snapshot().busy}
              onPress={createBranch}
            />
            <If when={snapshot().worktrees.available}>
              <MenuRow
                label="New worktree…"
                icon="git-merge"
                disabled={snapshot().busy}
                onPress={createWorktree}
              />
            </If>
            <Divider />
            <MenuRow
              label="Open the Git panel"
              icon="git-commit"
              onPress={() => {
                close();
                model.openDrawer("git");
              }}
            />
          </MenuPanel>
        </PopoverContent>
      </Popover>
    </If>
  );
}

export function InteractionGate(props: { model: AppModel }) {
  const model = props.model;
  const submitting = signal(false);
  const pendingApprovals = () =>
    model.state().approvals.filter((approval) => approval.resolution === null);
  const pendingQuestions = () =>
    model.state().questions.filter((question) => question.response === null);
  const pendingCount = () => pendingApprovals().length + pendingQuestions().length;

  const finish = (raw: string, fallback: string) => {
    const result = parseActionResult(raw);
    if (!result.ok) {
      model.setNotice(result.error ?? fallback);
      return;
    }
    model.setNotice(null);
    model.refresh();
  };

  const decide = (requestId: string, optionId: string, note: string | null) => {
    const sessionId = model.state().activeId;
    if (!sessionId || submitting()) {
      return;
    }
    submitting.set(true);
    const raw = model.client.resolveApproval(sessionId, requestId, optionId, note);
    submitting.set(false);
    finish(raw, "Could not send the approval decision.");
  };

  const answer = (requestId: string, response: QuestionCardResponse) => {
    const sessionId = model.state().activeId;
    if (!sessionId || submitting()) {
      return;
    }
    submitting.set(true);
    const raw = model.client.resolveQuestion(
      sessionId,
      JSON.stringify({
        requestId,
        outcome: response.outcome,
        answers: response.answers,
      }),
    );
    submitting.set(false);
    finish(raw, "Could not send the answer.");
  };

  return (
    <If when={pendingCount() > 0}>
      <View
        testID="interaction-gate"
        class="flex w-full min-w-0 shrink-0 flex-col border-t border-border bg-background px-3 py-2"
      >
        <Scroll
          class={`w-full min-w-0 ${
            platform.idiom === "terminal" ? "max-h-[320px]" : "max-h-[480px]"
          }`}
        >
          <View class="flex w-full min-w-0 flex-col gap-2">
            <Text class="font-mono text-[11px] font-bold text-muted-foreground">
              {`WAITING FOR YOUR DECISION · ${pendingCount()}`}
            </Text>
            <ApprovalQueue
              approvals={() => model.state().approvals}
              submitting={submitting}
              onDecide={(decision) => decide(decision.requestId, decision.optionId, decision.note)}
            />
            {pendingQuestions().map((question) => (
              <QuestionCard
                question={() => question}
                submitting={submitting}
                onSubmit={(response) => answer(question.request.id, response)}
                onSkip={(response) => answer(question.request.id, response)}
                onCancel={(response) => answer(question.request.id, response)}
              />
            ))}
          </View>
        </Scroll>
      </View>
    </If>
  );
}

function NoticeStack(props: { model: AppModel }) {
  const model = props.model;
  const dismissedError = signal<string | null>(null);
  const snapshot = () => model.state();
  const waiting = () =>
    snapshot().approvals.some((approval) => approval.resolution === null) ||
    snapshot().questions.some((question) => question.response === null);
  const reconnect = () => snapshot().reconnect;
  const retryText = () => snapshot().retryText;
  const limitBanner = () => {
    const limit = snapshot().usageLimit;
    return limit.available && ["near", "exhausted", "waiting"].includes(limit.state)
      ? limit
      : null;
  };
  return (
    <View class="flex w-full shrink-0 flex-col gap-1.5">
      <If when={snapshot().error !== null && snapshot().error !== dismissedError()}>
        <NoticeBanner
          tone="danger"
          title="Host error"
          body={snapshot().error ?? ""}
          dismissible
          onDismiss={() => {
            dismissedError.set(snapshot().error);
          }}
        />
      </If>
      <If when={reconnect() !== null}>
        <NoticeBanner
          tone={
            reconnect()?.phase === "recovered"
              ? "success"
              : reconnect()?.phase === "failed" || reconnect()?.phase === "cancelled"
                ? "danger"
                : "warning"
          }
          title={
            reconnect()?.phase === "recovered"
              ? "Reconnected"
              : reconnect()?.phase === "failed"
                ? "Connection failed"
                : reconnect()?.phase === "cancelled"
                  ? "Reconnect stopped"
                  : "Reconnecting"
          }
          body={reconnect()?.message ?? ""}
        />
      </If>
      <If when={model.notice() !== null}>
        <NoticeBanner
          tone="warning"
          title="Notice"
          body={model.notice() ?? ""}
          dismissible
          onDismiss={() => model.setNotice(null)}
        />
      </If>
      <If when={!waiting() && retryText() !== null}>
        <NoticeBanner
          tone="warning"
          title="The turn was cancelled"
          body={`Your last message was not completed: ${retryText() ?? ""}`}
          actions={[
            { id: "retry", label: "Retry" },
          ]}
          onAction={(event) => {
            if (event.id === "retry") {
              model.retryRun();
            }
          }}
        />
      </If>
      <If when={limitBanner() !== null}>
        <NoticeBanner
          tone={limitBanner()?.state === "exhausted" ? "danger" : "warning"}
          title={limitBanner()?.state === "exhausted" ? "Usage limit reached" : "Usage limit near"}
          body={limitBanner()?.message ?? limitBanner()?.remainingLabel ?? ""}
          actions={[{ id: "model", label: "Switch model" }]}
          onAction={() => model.openSettings("models")}
        />
      </If>
    </View>
  );
}

interface CommandOption {
  name: string;
  description: string;
  builtin: boolean;
  command?: MessageCommand;
}

function parseMention(text: string): { start: number; query: string } | null {
  const index = text.lastIndexOf("@");
  if (index < 0) {
    return null;
  }
  if (index > 0 && !/\s/.test(text[index - 1])) {
    return null;
  }
  const query = text.slice(index + 1);
  if (/\s/.test(query) || query.includes("@")) {
    return null;
  }
  return { start: index, query };
}

function slashQuery(text: string): string | null {
  const trimmed = text.trimStart();
  if (trimmed !== text || !text.startsWith("/") || /\s/.test(text)) {
    return null;
  }
  return text.slice(1).toLowerCase();
}

export function ComposerDock(props: { model: AppModel }) {
  const model = props.model;
  const snapshot = () => model.state();
  const composerRef = signal<ComposerRef | undefined>(undefined);
  const lastFocusTick = signal(0);
  const popupIndex = signal(0);
  const popupSuppressed = signal<string | null>(null);
  const mention = signal<{ start: number; query: string } | null>(null);
  const fileMatches = signal<string[]>([]);
  const dynamicCommands = signal<MessageCommand[]>([]);
  const dismissedKey = signal<string | null>(null);
  const expandedQueue = signal<Record<number, true>>({});
  const dragActive = signal(false);
  const requestedSuggestion = signal<Record<string, true>>({});
  let lastCommandsKey = "";
  let lastSearchKey = "";

  const mod = platform.os === "macos" ? "⌘" : "Ctrl+";
  const waiting = () =>
    snapshot().approvals.some((approval) => approval.resolution === null) ||
    snapshot().questions.some((question) => question.response === null);
  const activeQueued = () =>
    model.queued().filter((entry) => entry.sessionId === snapshot().activeId);
  const canStop = () => snapshot().running || snapshot().shellRunning !== null;
  const shellMode = () => model.draft().trimStart().startsWith("!");
  const busyModal = () =>
    model.settingsOpen() ||
    model.paletteOpen() ||
    model.confirmRequest() !== null ||
    model.promptRequest() !== null ||
    model.rewindState() !== null ||
    model.helpOpen() ||
    model.lightbox() !== null;

  const commands = () => dynamicCommands();
  const commandQuery = () => slashQuery(model.draft());
  const fileQuery = () => {
    if (commandQuery() !== null || shellMode()) {
      return null;
    }
    return mention();
  };
  const commandItems = (): CommandOption[] => {
    const query = commandQuery();
    if (query === null) {
      return [];
    }
    const items: CommandOption[] = [];
    for (const command of BUILTIN_COMMANDS) {
      const name = command.name.slice(1).toLowerCase();
      if (
        name.includes(query) ||
        command.description.toLowerCase().includes(query)
      ) {
        items.push({ name: command.name, description: command.description, builtin: true });
      }
    }
    for (const command of commands()) {
      const label = `/${command.name}`;
      if (
        command.name.toLowerCase().includes(query) ||
        command.description.toLowerCase().includes(query)
      ) {
        items.push({
          name: label,
          description: command.description,
          builtin: false,
          command,
        });
      }
    }
    return items;
  };
  const popupKind = (): "command" | "file" | null => {
    if (popupSuppressed() === model.draft()) {
      return null;
    }
    if (commandQuery() !== null && commandItems().length > 0) {
      return "command";
    }
    if (fileQuery() !== null && model.client.searchFiles) {
      return "file";
    }
    return null;
  };
  const popupOpen = () => popupKind() !== null;
  const popupCount = () =>
    popupKind() === "command" ? commandItems().length : fileQuery() !== null ? fileMatches().length : 0;

  const lastTurn = () => {
    let value = 0;
    for (const event of snapshot().events) {
      if (event.kind === "user" && typeof event.turn === "number" && event.turn > value) {
        value = event.turn;
      }
    }
    return value;
  };
  const suggestionKeyFor = (sessionId: string | null, turn: number) =>
    sessionId && turn > 0 ? `${sessionId}:${turn}` : "";

  effect(() => {
    const tick = model.composerFocus();
    if (tick !== lastFocusTick()) {
      lastFocusTick.set(tick);
      setTimeout(() => composerRef()?.focus(), 0);
    }
  });

  effect(() => {
    const current = snapshot();
    const cwd = current.cwd;
    const key = `${cwd}|${current.skills
      .map((skill) => `${skill.path}:${skill.description}:${skill.content?.length ?? 0}`)
      .join("|")}`;
    if (key === lastCommandsKey) {
      return;
    }
    lastCommandsKey = key;
    let parsed: UserCommandRow[] = [];
    const raw = model.client.getCommands?.(cwd);
    if (raw) {
      const result = parseJson<{ ok: boolean; commands?: UserCommandRow[] }>(raw, {
        ok: false,
      });
      parsed = result.ok && Array.isArray(result.commands) ? result.commands : [];
    }
    const seen: Record<string, true> = {};
    const list: MessageCommand[] = [];
    const add = (name: string, description: string, body: string, kind: string) => {
      const normalized = name.replace(/^\//, "").trim().toLowerCase();
      if (!normalized || seen[normalized] || BUILTIN_COMMANDS.some((builtin) => builtin.name === `/${normalized}`)) {
        return;
      }
      seen[normalized] = true;
      list.push({ name: normalized, description, body, kind });
    };
    for (const command of parsed) {
      add(command.name, command.description, command.body, command.kind || "command");
    }
    for (const command of BUILTIN_MESSAGE_COMMANDS) {
      add(command.name, command.description, command.body, "message");
    }
    for (const skill of current.skills) {
      add(skill.name, skill.description || "Use this skill", skill.content ?? "", "skill");
    }
    dynamicCommands.set(list);
  });

  effect(() => {
    const current = snapshot();
    const text = model.draft();
    const query = commandQuery();
    if (query !== null || shellMode()) {
      lastSearchKey = "";
      mention.set(null);
      fileMatches.set([]);
      return;
    }
    const found = parseMention(text);
    if (!found) {
      lastSearchKey = "";
      mention.set(null);
      fileMatches.set([]);
      return;
    }
    const key = `${current.cwd}|${found.query}`;
    mention.set(found);
    if (key === lastSearchKey) {
      return;
    }
    lastSearchKey = key;
    if (!model.client.searchFiles || !current.cwd) {
      fileMatches.set([]);
      return;
    }
    const raw = model.client.searchFiles(current.cwd, found.query);
    const result = parseJson<{ ok?: boolean; files?: string[] }>(raw, { ok: false });
    fileMatches.set(result.ok && Array.isArray(result.files) ? result.files.slice(0, 20) : []);
  });

  effect(() => {
    const current = snapshot();
    const key = suggestionKeyFor(current.activeId, lastTurn());
    if (
      !current.activeId ||
      !key ||
      current.running ||
      waiting() ||
      !model.nextQuestion() ||
      dismissedKey() === key ||
      current.retryText !== null ||
      ["error", "failed", "cancelled", "refused", "stopped_max_cost"].includes(current.status)
    ) {
      return;
    }
    const requested = requestedSuggestion();
    if (requested[key]) {
      return;
    }
    requestedSuggestion.set({ ...requested, [key]: true });
    model.requestSuggestion(lastTurn());
  });

  effect(() => {
    const text = model.draft();
    fileMatches();
    text;
    popupIndex.set(0);
  });

  effect(() => {
    const unbind = keymap.bind(
      "mod+enter",
      () => {
        if (busyModal()) {
          return;
        }
        model.sendMode("queue");
      },
      { when: "always", overFocused: true },
    );
    cleanup(unbind);
  });

  const focus = () => {
    setTimeout(() => composerRef()?.focus(), 0);
  };

  const closePopup = () => {
    popupSuppressed.set(model.draft());
  };

  const executeBuiltin = (name: string, args: string): boolean => {
    const current = snapshot();
    const id = current.activeId;
    model.draft.set("");
    switch (name) {
      case "/new":
        model.newChat();
        return true;
      case "/model":
        model.openComposerPanel("model");
        return true;
      case "/effort":
        model.openComposerPanel("effort");
        return true;
      case "/diff":
        model.openDrawer("changes");
        return true;
      case "/undo":
        model.undoAllChanges();
        return true;
      case "/rewind":
        model.requestLatestRewind();
        return true;
      case "/context":
        model.openDrawer("context");
        return true;
      case "/rename": {
        if (!id) {
          model.toast("Open a conversation first.", undefined, "danger");
          return true;
        }
        const title = args.trim();
        if (title.length > 0) {
          model.renameSession(id, title);
        } else {
          model.prompt({
            title: "Rename conversation",
            body: "A short title for this conversation.",
            value: current.title,
            placeholder: "Conversation title",
            confirmLabel: "Rename",
            onConfirm: (value) => {
              model.renameSession(id, value.trim());
            },
          });
        }
        return true;
      }
      case "/export":
        model.exportActive("html");
        return true;
      case "/copy":
        model.copyLastReply();
        return true;
      case "/pin": {
        if (!id) {
          model.toast("Open a conversation first.", undefined, "danger");
          return true;
        }
        const row = current.sessions.find((item) => item.id === id);
        model.pinSession(id, !row?.pinned);
        return true;
      }
      case "/archive": {
        if (!id) {
          model.toast("Open a conversation first.", undefined, "danger");
          return true;
        }
        model.archiveSession(id, true);
        return true;
      }
      case "/mcp":
        model.openSettings("mcp");
        return true;
      case "/skills":
        model.openSettings("skills");
        return true;
      case "/login":
        model.openSettings("models");
        return true;
      case "/settings":
        model.openSettings("general");
        return true;
      case "/help":
        model.openHelp();
        return true;
      default:
        return false;
    }
  };

  const replaceMentionWith = (path: string) => {
    const text = model.draft();
    const found = mention();
    if (!found) {
      return;
    }
    model.draft.set(`${text.slice(0, found.start)}@${path} `);
    focus();
  };

  const choosePopup = (index: number, viaTab: boolean) => {
    const kind = popupKind();
    if (kind === "command") {
      const item = commandItems()[Math.max(0, Math.min(index, commandItems().length - 1))];
      if (!item) {
        return;
      }
      if (item.builtin) {
        popupSuppressed.set(null);
        executeBuiltin(item.name, "");
        focus();
        return;
      }
      if (item.command) {
        model.draft.set(`/${item.command.name} `);
        popupSuppressed.set(null);
        focus();
      }
      return;
    }
    if (kind === "file") {
      const files = fileMatches();
      if (files.length === 0) {
        popupSuppressed.set(model.draft());
        if (!viaTab) {
          submitText(model.draft());
        }
        return;
      }
      const path = files[Math.max(0, Math.min(index, files.length - 1))];
      if (path) {
        replaceMentionWith(path);
      }
    }
  };

  effect(() => {
    if (!popupOpen() || busyModal()) {
      return;
    }
    const bindings = [
      keymap.bind(
        "down",
        () => {
          const count = popupCount();
          if (count > 0) {
            popupIndex.update((value) => Math.min(count - 1, value + 1));
          }
        },
        { when: "always", overFocused: true },
      ),
      keymap.bind(
        "up",
        () => {
          const count = popupCount();
          if (count > 0) {
            popupIndex.update((value) => Math.max(0, value - 1));
          }
        },
        { when: "always", overFocused: true },
      ),
      keymap.bind(
        "tab",
        () => choosePopup(popupIndex(), true),
        { when: "always", overFocused: true },
      ),
      keymap.bind(
        "enter",
        () => choosePopup(popupIndex(), false),
        { when: "always", overFocused: true },
      ),
      keymap.bind(
        "escape",
        () => closePopup(),
        { when: "always", overFocused: true },
      ),
    ];
    cleanup(() => {
      for (const unbind of bindings) {
        unbind();
      }
    });
  });

  const submitText = (value: string) => {
    const trimmed = value.trim();
    if (trimmed.startsWith("!")) {
      const share = !trimmed.startsWith("!!");
      const command = share ? trimmed.slice(1).trim() : trimmed.slice(2).trim();
      if (command.length === 0) {
        model.runShell("", share);
        return;
      }
      if (model.runShell(command, share)) {
        model.draft.set("");
        popupSuppressed.set(null);
        focus();
      }
      return;
    }
    if (trimmed.startsWith("/")) {
      const match = /^\/([^\s]+)(?:\s+([\s\S]*))?$/.exec(trimmed);
      if (match) {
        const token = `/${match[1].toLowerCase()}`;
        const args = (match[2] ?? "").trim();
        if (BUILTIN_COMMANDS.some((command) => command.name === token)) {
          executeBuiltin(token, args);
          focus();
          return;
        }
        const dynamic = commands().find((command) => `/${command.name}` === token);
        if (dynamic) {
          const original = model.draft();
          model.draft.set(expandMessageCommand(dynamic, args));
          if (!model.send()) {
            model.draft.set(original);
            focus();
          }
          return;
        }
      }
    }
    if (!trimmed && model.attachments().length === 0) {
      return;
    }
    if (snapshot().running) {
      model.sendMode("steer");
    } else {
      model.send();
    }
  };

  const pasteImage = async () => {
    try {
      const clipboard = await Clipboard.readImage();
      if (!clipboard) {
        model.toast("The clipboard does not hold an image.");
        return;
      }
      const response = await fetch(clipboard.url);
      const bytes = new Uint8Array(await response.arrayBuffer());
      const target = `/tmp/dotcode-paste-${Date.now()}-${Math.random().toString(36).slice(2, 8)}.png`;
      await writeFile(target, bytes);
      await model.attachPaths([target]);
    } catch {
      model.toast("Could not paste an image from the clipboard here.", undefined, "danger");
    }
  };

  const handleDrop = async (event: {
    uris: string[];
    files: { file: File | null; name: string; type: string; size: number; status: string }[];
  }) => {
    const paths: string[] = [];
    if (event.uris.length > 0) {
      for (const uri of event.uris) {
        if (uri.startsWith("file://")) {
          try {
            paths.push(decodeURIComponent(uri.replace(/^file:\/\/(localhost)?/, "")));
          } catch {
            // Ignore malformed file URI.
          }
        }
      }
    } else {
      for (const item of event.files) {
        const file = item.file;
        if (!file) {
          model.toast(`"${item.name}" is too large to attach.`, undefined, "danger");
          continue;
        }
        try {
          const bytes = new Uint8Array(await file.arrayBuffer());
          const safe = item.name.replace(/[^A-Za-z0-9._-]/g, "_") || "file";
          const target = `/tmp/dotcode-drop-${Date.now()}-${Math.random().toString(36).slice(2, 8)}-${safe}`;
          await writeFile(target, bytes);
          paths.push(target);
        } catch {
          model.toast(`Could not read "${item.name}".`, undefined, "danger");
        }
      }
    }
    if (paths.length > 0) {
      await model.attachPaths(paths);
    }
  };

  const hint = () => {
    if (snapshot().cancelling) {
      return tr("Stopping…");
    }
    if (shellMode()) {
      return tr(
        "Enter runs it in this folder · Esc leaves shell mode",
        "Enter 在此文件夹运行 · Esc 退出 Shell 模式",
      );
    }
    if (snapshot().running) {
      if (model.draft().trim().length > 0 || model.attachments().length > 0) {
        return tr(
          `Enter steers · ${mod}Enter queues · Esc stops`,
          `Enter 引导 · ${mod}Enter 排队 · Esc 停止`,
        );
      }
      return tr(
        `${mod}Enter queues a follow-up · Esc stops`,
        `${mod}Enter 排队后续消息 · Esc 停止`,
      );
    }
    if (snapshot().shellRunning) {
      return tr("Shell command running · Esc stops", "Shell 命令运行中 · Esc 停止");
    }
    return mod === "⌘"
      ? tr("Enter sends · ⌘Enter queues · Shift+Enter newline")
      : tr("Enter sends · Ctrl+Enter queues · Shift+Enter newline");
  };
  const placeholder = () => {
    if (waiting()) {
      return tr(
        "Answer the request above to continue this turn...",
        "请回答上方的请求以继续本轮…",
      );
    }
    if (shellMode()) {
      return tr("Run a shell command in this folder", "在此文件夹中运行 Shell 命令");
    }
    return tr("Ask anything, or describe a task");
  };

  const attachmentsHeader = () => {
    const list = model.attachments();
    if (list.length === 0) {
      return undefined;
    }
    const previewItems = () =>
      list
        .filter((item) => item.kind === "image" && item.image?.dataUrl)
        .map((item) => ({
          src: item.image?.dataUrl ?? "",
          title: item.name,
          path: item.path,
        }));
    return (
      <View
        testID="composer-attachments"
        class="flex w-full min-w-0 flex-row flex-wrap items-center gap-2 pb-1"
      >
        {list.map((attachment) => {
          if (platform.idiom === "terminal") {
            return (
              <View class="flex min-w-0 max-w-full flex-row items-center gap-2 border border-border bg-background px-2 py-1">
                <View
                  role="group"
                  accessibilityLabel={`Attached ${attachment.kind} ${attachment.name}`}
                  class="flex min-w-0 flex-1 flex-row items-center gap-1.5"
                >
                  <Text class="shrink-0 font-mono text-[11px] font-bold text-muted-foreground">
                    {attachmentGlyph(attachment)}
                  </Text>
                  <Text class="min-w-0 truncate font-mono text-[11px] text-foreground">
                    {attachment.name}
                  </Text>
                  <Text class="min-w-0 truncate font-mono text-[11px] text-muted-foreground">
                    {attachmentMeta(attachment)}
                  </Text>
                </View>
                <Button
                  label="Remove"
                  variant="ghost"
                  size="xs"
                  accessibilityLabel={`Remove ${attachment.name}`}
                  onPress={() => model.removeAttachment(attachment.key)}
                />
              </View>
            );
          }
          const dataUrl =
            attachment.kind === "image" ? attachment.image?.dataUrl ?? null : null;
          if (dataUrl) {
            return (
              <View class="flex min-w-0 flex-row items-center gap-2 border border-border bg-background p-1.5">
                <View
                  role="button"
                  focusable
                  accessibilityLabel={`Attached image ${attachment.name}`}
                  onPress={() => {
                    const items = previewItems();
                    const index = items.findIndex((item) => item.src === dataUrl);
                    model.openLightbox(items, index < 0 ? 0 : index);
                  }}
                  class="cursor-pointer"
                >
                  <Image src={dataUrl} class="h-10 w-10 object-cover" />
                </View>
                <View class="flex min-w-0 flex-col gap-0.5">
                  <Text class="max-w-[180px] truncate font-mono text-xs font-bold text-foreground">
                    {attachment.name}
                  </Text>
                  <Text class="max-w-[180px] truncate font-mono text-[11px] text-muted-foreground">
                    {attachmentMeta(attachment)}
                  </Text>
                </View>
                <Button
                  label="Remove"
                  variant="ghost"
                  size="xs"
                  accessibilityLabel={`Remove ${attachment.name}`}
                  onPress={() => model.removeAttachment(attachment.key)}
                />
              </View>
            );
          }
          return (
            <Attachment
              name={attachment.name}
              meta={attachmentMeta(attachment)}
              glyph={attachmentGlyph(attachment)}
              status="ready"
              size="xs"
              accessibilityLabel={`Attached ${attachment.kind} ${attachment.name}`}
            >
              <Button
                label="Remove"
                variant="ghost"
                size="xs"
                accessibilityLabel={`Remove ${attachment.name}`}
                onPress={() => model.removeAttachment(attachment.key)}
              />
            </Attachment>
          );
        })}
      </View>
    );
  };

  const queueSlot = () => {
    const queued = activeQueued();
    if (queued.length === 0) {
      return undefined;
    }
    const toggle = (id: number) => {
      expandedQueue.update((current) => {
        const next = { ...current };
        if (next[id]) {
          delete next[id];
        } else {
          next[id] = true;
        }
        return next;
      });
    };
    return (
      <View class="flex w-full min-w-0 flex-col gap-1 pb-1">
        {queued.map((entry) => {
          const expanded = expandedQueue()[entry.id] === true;
          const long =
            entry.text.length > 160 ||
            entry.text.includes("\n") ||
            entry.attachments.length > 0;
          const heading =
            entry.kind === "shell"
              ? entry.share === false
                ? "Waiting to be sent · shell output not shared"
                : "Waiting to be sent · shell output shared"
              : entry.attachments.length > 0
                ? `Waiting to be sent · ${entry.attachments.length} attachment${
                    entry.attachments.length === 1 ? "" : "s"
                  }`
                : "Waiting to be sent";
          return (
            <View class="flex w-full min-w-0 flex-row items-start gap-2 border border-border bg-background px-2 py-1.5">
              <View class="flex min-w-0 flex-1 flex-col gap-0.5">
                <Text class="font-mono text-[11px] font-bold text-muted-foreground">
                  {heading}
                </Text>
                <Text class="min-w-0 font-mono text-xs text-foreground">
                  {expanded || !long
                    ? entry.text || "(attachments only)"
                    : `${entry.text.slice(0, 160)}…`}
                </Text>
                <If when={expanded && entry.attachments.length > 0}>
                  <View class="flex w-full min-w-0 flex-row flex-wrap items-center gap-1 pt-1">
                    {entry.attachments.map((attachment) => (
                      <Badge
                        label={`${attachmentGlyph(attachment)} ${attachment.name}`}
                        variant="secondary"
                      />
                    ))}
                  </View>
                </If>
              </View>
              <If when={long}>
                <Button
                  label={tr(expanded ? "Hide full message" : "Show full message")}
                  variant="ghost"
                  size="xs"
                  onPress={() => toggle(entry.id)}
                />
              </If>
              <Button
                label={tr("Take back")}
                variant="ghost"
                size="xs"
                onPress={() => model.takeBackQueued(entry.id)}
              />
            </View>
          );
        })}
      </View>
    );
  };

  const suggestionHeader = () => {
    const kind = popupKind();
    if (!kind) {
      return attachmentsHeader();
    }
    const commandMode = kind === "command";
    const items = commandMode ? commandItems() : fileMatches();
    const selected = Math.max(0, Math.min(popupIndex(), Math.max(0, items.length - 1)));
    return (
      <View class="flex w-full min-w-0 flex-col gap-1 pb-1">
        {attachmentsHeader()}
        <View
          testID="composer-popup"
          class="flex w-full min-w-0 flex-col border border-border bg-popover"
        >
          <Text class="px-2 py-1 font-mono text-[11px] font-bold text-muted-foreground">
            {commandMode ? tr("COMMANDS") : tr("FILES")}
          </Text>
          <Scroll class="max-h-[220px] w-full min-w-0">
            <View class="flex w-full min-w-0 flex-col">
              {items.length === 0
                ? (
                    <Text class="px-2 py-1.5 font-mono text-xs text-muted-foreground">
                      {tr("No files match", "没有匹配的文件")}
                    </Text>
                  )
                : commandMode
                  ? commandItems().map((item, index) => (
                      <View
                        role="button"
                        focusable
                        accessibilityLabel={`${item.name} command`}
                        onMouseEnter={() => popupIndex.set(index)}
                        onPress={() => choosePopup(index, false)}
                        class={`flex w-full min-w-0 flex-row items-center gap-2 px-2 py-1.5 ${
                          index === selected ? "bg-secondary" : "hover:bg-secondary"
                        }`}
                      >
                        <Text class="w-28 shrink-0 truncate font-mono text-xs font-bold text-foreground">
                          {item.name}
                        </Text>
                        <Text class="min-w-0 flex-1 truncate font-mono text-[11px] text-muted-foreground">
                          {item.description}
                        </Text>
                      </View>
                    ))
                  : fileMatches().map((path, index) => (
                      <View
                        role="button"
                        focusable
                        accessibilityLabel={`Use file ${path}`}
                        onMouseEnter={() => popupIndex.set(index)}
                        onPress={() => choosePopup(index, false)}
                        class={`flex w-full min-w-0 flex-row items-center gap-2 px-2 py-1.5 ${
                          index === selected ? "bg-secondary" : "hover:bg-secondary"
                        }`}
                      >
                        <Text class="min-w-0 flex-1 truncate font-mono text-xs text-foreground">
                          {`@${path}`}
                        </Text>
                      </View>
                    ))}
            </View>
          </Scroll>
        </View>
      </View>
    );
  };

  const historyList = () => {
    const list: string[] = [];
    for (const event of snapshot().events) {
      if (event.kind === "user" && event.text.trim().length > 0 && !event.text.trimStart().startsWith("!")) {
        list.push(event.text);
      }
    }
    return list;
  };

  const ghostSuggestion = () => {
    if (!model.nextQuestion() || snapshot().running || waiting()) {
      return null;
    }
    if (model.draft().trim().length > 0 || model.attachments().length > 0) {
      return null;
    }
    if (popupOpen()) {
      return null;
    }
    const sid = snapshot().activeId;
    const turn = lastTurn();
    if (!sid || turn === 0) {
      return null;
    }
    if (dismissedKey() === suggestionKeyFor(sid, turn)) {
      return null;
    }
    const suggestion = model.suggestion();
    if (
      suggestion &&
      suggestion.sessionId === sid &&
      suggestion.turn === turn &&
      suggestion.status === "ready" &&
      suggestion.text.trim().length > 0
    ) {
      return suggestion.text.trim();
    }
    return null;
  };

  const stopRunning = () => canStop() && model.draft().trim().length === 0 && model.attachments().length === 0;

  const trailing = () => (
    <View class="flex flex-row items-center gap-1.5">
      <AttachButton model={model} />
      <BranchChip model={model} />
      <ModelChip model={model} />
    </View>
  );

  return (
    <View
      testID="composer-dock"
      class={`flex w-full min-w-0 shrink-0 flex-col border-t ${
        platform.idiom === "terminal" ? "px-2" : "px-0"
      } ${
        compactUi() ? "py-2" : "py-3"
      } ${dragActive() ? "border-primary bg-secondary" : "border-border bg-card"}`}
      onFileDragEnter={() => dragActive.set(true)}
      onFileDragLeave={() => dragActive.set(false)}
      onFileDrop={(event) => {
        dragActive.set(false);
        void handleDrop(event);
      }}
    >
      <View
        class={`flex w-full min-w-0 flex-col gap-2 ${
          platform.idiom === "terminal" ? "" : "mx-auto max-w-[880px] px-5"
        }`}
      >
        <NoticeStack model={model} />
        <InteractionGate model={model} />
        <Composer
          ref={(node) => composerRef.set(node)}
          fieldTestID="composer-input"
          value={model.draft()}
          placeholder={placeholder()}
          prompt=""
          submitLabel={tr(snapshot().running ? "Steer" : "Send")}
          stopLabel={tr(snapshot().cancelling ? "Stopping…" : "Stop")}
          hint=""
          running={stopRunning()}
          cancelling={snapshot().cancelling}
          disabled={waiting()}
          accessibilityLabel="Message Dot Code"
          ghostSuggestion={ghostSuggestion()}
          history={historyList()}
          historySearch
          header={suggestionHeader()}
          queue={queueSlot()}
          trailing={trailing()}
          footer={
            <View
              class={`flex w-full flex-row items-center justify-between ${
                platform.idiom === "terminal" ? "gap-1" : "gap-2"
              }`}
            >
              <Text testID="shortcut-hints" class="min-w-0 flex-1 font-mono text-[11px] leading-tight text-muted-foreground">
                {waiting() ? "Answer the request above to continue." : hint()}
              </Text>
              <If when={snapshot().contextWindow !== null && snapshot().contextWindow !== undefined}>
                <Text class="shrink-0 font-mono text-[11px] text-muted-foreground">
                  {platform.idiom === "terminal" && model.drawer() !== null
                    ? `${formatTokens(snapshot().contextTokens).replace(/\.0([KM])$/, "$1")}/${formatTokens(snapshot().contextWindow ?? 0).replace(/\.0([KM])$/, "$1")}`
                    : `${formatTokens(snapshot().contextTokens)} / ${formatTokens(snapshot().contextWindow ?? 0)} ctx`}
                </Text>
              </If>
            </View>
          }
          onChange={(event) => {
            const before = model.draft();
            const next = event.value;
            model.draft.set(next);
            const sid = snapshot().activeId;
            const turn = lastTurn();
            const key = suggestionKeyFor(sid, turn);
            if (key && before.trim().length === 0 && next.trim().length > 0) {
              const suggestion = model.suggestion();
              if (
                suggestion &&
                suggestion.sessionId === sid &&
                suggestion.turn === turn &&
                (suggestion.status === "pending" || suggestion.status === "ready")
              ) {
                model.cancelSuggestion(turn);
              }
              dismissedKey.set(key);
            }
          }}
          onSubmit={(event) => {
            submitText(event.value ?? model.draft());
          }}
          onStop={() => model.cancelRun()}
        />
      </View>
    </View>
  );
}
