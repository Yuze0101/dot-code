import {
  cleanup,
  Clipboard,
  computed,
  effect,
  Image,
  keymap,
  linkedSignal,
  platform,
  Scroll,
  signal,
  Text,
  View,
} from "nsh";
import { t } from "nsh/i18n";
import {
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
  TooltipContent,
  type ComposerRef,
} from "nsh-glyph";
import type { AppModel, AttachmentDraft, ImageLightboxItem } from "./app-model";
import {
  MAX_STAGE_BYTES,
  stageAttachmentBytes,
} from "./attachment-staging";
import { FileTypeIcon } from "./file-type-icon";
import { localizeHostMessage } from "./host-messages";
import { ApprovalQueue } from "./components/ApprovalQueue";
import { EffortSlider } from "./components/EffortSlider";
import { QuestionCard, type QuestionCardResponse } from "./components/QuestionCard";
import { effortLabel } from "./reasoning";
import { THEME_IDS, normalizeThemeId, themeName } from "./theme";
import {
  modelFavorites,
  toggleModelFavorite,
} from "./model-favorites";
import {
  Divider,
  IconButton,
  MenuHeading,
  MenuPanel,
  MenuRow,
  NoticeBanner,
  WithTooltip,
} from "./ui-kit";
import type { GitBranchRow, ProfileInfo, Snapshot, UserCommandRow } from "./workspace-types";
import { compactUi } from "./i18n";
import {
  BUILTIN_COMMANDS,
  BUILTIN_MESSAGE_COMMANDS,
  expandMessageCommand,
  isBuiltinCommand,
  resolveBuiltinAlias,
  type MessageCommand,
} from "./commands";
import {
  formatBytes,
  formatTokens,
  parseActionResult,
  parseJson,
} from "./workspace-state";
import { runWorktreeSetup } from "./worktree-setup";

const NO_FILE_MATCHES: string[] = [];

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
  const type = attachment.mime || attachment.kind;
  return attachment.truncated
    ? t("composer.attachment_meta_truncated", { type, size })
    : t("composer.attachment_meta", { type, size });
}

function fileUrisToPaths(uris: string[]): string[] {
  const paths: string[] = [];
  for (const uri of uris) {
    if (!uri.startsWith("file://")) {
      continue;
    }
    try {
      const raw = decodeURIComponent(uri.replace(/^file:\/\/(localhost)?/, ""));
      if (!raw) {
        continue;
      }
      paths.push(/^\/[A-Za-z]:\//.test(raw) ? raw.slice(1) : raw);
    } catch {
      void 0;
    }
  }
  return paths;
}

function clipboardImageFormat(bytes: Uint8Array): { name: string; mime: string } {
  if (bytes.length >= 3 && bytes[0] === 0xff && bytes[1] === 0xd8 && bytes[2] === 0xff) {
    return { name: "image.jpg", mime: "image/jpeg" };
  }
  if (
    bytes.length >= 4 &&
    bytes[0] === 0x89 &&
    bytes[1] === 0x50 &&
    bytes[2] === 0x4e &&
    bytes[3] === 0x47
  ) {
    return { name: "image.png", mime: "image/png" };
  }
  if (
    bytes.length >= 4 &&
    bytes[0] === 0x47 &&
    bytes[1] === 0x49 &&
    bytes[2] === 0x46
  ) {
    return { name: "image.gif", mime: "image/gif" };
  }
  if (
    bytes.length >= 12 &&
    bytes[0] === 0x52 &&
    bytes[1] === 0x49 &&
    bytes[2] === 0x46 &&
    bytes[3] === 0x46 &&
    bytes[8] === 0x57 &&
    bytes[9] === 0x45 &&
    bytes[10] === 0x42 &&
    bytes[11] === 0x50
  ) {
    return { name: "image.webp", mime: "image/webp" };
  }
  return { name: "image.png", mime: "image/png" };
}

async function attachClipboardImage(model: AppModel, quiet = false): Promise<boolean> {
  if (platform.idiom === "terminal") {
    if (!quiet) {
      model.toast(t("composer.paste_unavailable_terminal"));
    }
    return false;
  }
  try {
    const clipboard = await Clipboard.readImage();
    if (!clipboard) {
      if (!quiet) {
        model.toast(t("composer.clipboard_no_image"));
      }
      return false;
    }
    const response = await fetch(clipboard.url);
    const bytes = new Uint8Array(await response.arrayBuffer());
    const format = clipboardImageFormat(bytes);
    const staged = stageAttachmentBytes(
      model.client,
      format.name,
      bytes,
      format.mime,
      format.name,
    );
    if (!staged.ok || !staged.path) {
      model.toast(
        staged.error === "attachment_too_large"
          ? t("composer.attachment_too_large", { name: format.name })
          : localizeHostMessage(staged.error ?? "", t("composer.paste_image_failed")),
        undefined,
        "danger",
      );
      return false;
    }
    await model.attachPaths([staged.path]);
    return true;
  } catch {
    if (!quiet) {
      model.toast(t("composer.paste_image_failed"), undefined, "danger");
    }
    return false;
  }
}

async function stageClipboardFile(model: AppModel, file: File): Promise<string | null> {
  const name = file.name || "file";
  if (file.size > MAX_STAGE_BYTES) {
    model.toast(
      t("composer.attachment_too_large", { name }),
      undefined,
      "danger",
    );
    return null;
  }
  try {
    const bytes = new Uint8Array(await file.arrayBuffer());
    const staged = stageAttachmentBytes(
      model.client,
      name,
      bytes,
      file.type || "",
      "file",
    );
    if (!staged.ok || !staged.path) {
      model.toast(
        staged.error === "attachment_too_large"
          ? t("composer.attachment_too_large", { name })
          : localizeHostMessage(
              staged.error ?? "",
              t("composer.attachment_read_failed", { name }),
            ),
        undefined,
        "danger",
      );
      return null;
    }
    return staged.path;
  } catch {
    model.toast(
      t("composer.attachment_read_failed", { name }),
      undefined,
      "danger",
    );
    return null;
  }
}

function modelLabel(id: string): string {
  const value = String(id || "").trim();
  return value || t("composer.model_unknown");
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
  const handledPanel = signal(0);
  const highlight = signal(0);
  const highlightTouched = signal(false);
  const sliderFocused = signal(false);

  const snapshot = () => model.state();
  const profiles = () => snapshot().profiles;
  const connection = () => pickedConnection() || currentConnection(snapshot());
  const profileFor = (name: string): ProfileInfo | null =>
    profiles().find((item) => item.name === name) ?? null;
  const profileLabel = (name: string) => profileFor(name)?.label ?? name;
  const catalogFor = (name: string) => {
    const current = snapshot();
    if (!current.activeId) {
      if (current.modelCatalogs[name]) {
        return current.modelCatalogs[name];
      }
      return current.models.connection === name ? current.models : null;
    }
    if (current.models.connection === name) {
      return current.models;
    }
    return current.modelCatalogs[name] ?? null;
  };
  const loadingFor = (name: string) => catalogFor(name)?.loading === true;
  const errorFor = (name: string) => {
    const catalog = catalogFor(name);
    return catalog?.error ?? null;
  };
  const favoriteIds = (name: string) => modelFavorites(name);
  const isFavorite = (name: string, modelId: string) =>
    modelFavorites(name).includes(modelId);
  const toggleFavoriteFor = (name: string, modelId: string) => {
    toggleModelFavorite(name, modelId);
    const rows = orderedRows();
    const index = rows.findIndex(
      (row) => !row.custom && row.connection === name && row.model === modelId,
    );
    if (index >= 0) {
      highlight.set(index);
    }
  };
  const modelIdsFor = (name: string) => {
    const ids: string[] = [];
    const add = (id: string | null | undefined) => {
      const value = String(id || "").trim();
      if (value && !ids.includes(value)) {
        ids.push(value);
      }
    };
    const catalog = catalogFor(name);
    for (const item of catalog?.models ?? []) {
      add(item.id);
    }
    const profile = profileFor(name);
    for (const id of profile?.models ?? []) {
      add(id);
    }
    add(profile?.model);
    const current = snapshot();
    if (name === currentConnection(current) && current.model !== "NO MODEL") {
      add(current.model);
    }
    return ids;
  };
  const sourceFor = (name: string, modelId: string) => {
    const profile = profileFor(name);
    const prefix = modelId.includes("/") ? modelId.split("/")[0] : "";
    if (query().trim().length > 0 && !snapshot().activeId) {
      return profileLabel(name);
    }
    if (snapshot().activeId && profiles().length > 1) {
      return profileLabel(name);
    }
    return prefix;
  };
  const profileOrderForSearch = () => {
    const list = profiles();
    if (!snapshot().activeId) {
      const selected = connection();
      const first = list.find((item) => item.name === selected);
      return first ? [first, ...list.filter((item) => item !== first)] : list;
    }
    const selected = list.find((item) => item.name === currentConnection(snapshot()));
    return selected ? [selected] : [];
  };
  const matchesQuery = (name: string, modelId: string, q: string) => {
    const profile = profileFor(name);
    const item = catalogFor(name)?.models.find((entry) => entry.id === modelId);
    const haystack = [
      modelId,
      item?.display_name ?? "",
      name,
      profile?.label ?? "",
      profile?.provider ?? "",
    ]
      .join(" ")
      .toLowerCase();
    return haystack.includes(q);
  };
  const candidateModels = () => {
    const current = snapshot();
    const q = query().trim().toLowerCase();
    const names = current.activeId
      ? [currentConnection(current)]
      : profiles().map((profile) => profile.name);
    const result: string[] = [];
    for (const name of names) {
      for (const id of modelIdsFor(name)) {
        if (!q || matchesQuery(name, id, q)) {
          if (!result.includes(id)) {
            result.push(id);
          }
        }
      }
    }
    return result;
  };
  const exactMatch = () => {
    const q = query().trim().toLowerCase();
    if (!q) {
      return false;
    }
    return candidateModels().some((id) => id.toLowerCase() === q);
  };
  const rows = (): {
    connection: string;
    model: string;
    custom?: boolean;
    source: string;
  }[] => {
    const current = snapshot();
    const q = query().trim().toLowerCase();
    if (q) {
      const list: {
        connection: string;
        model: string;
        custom?: boolean;
        source: string;
      }[] = [];
      for (const profile of profileOrderForSearch()) {
        const ids = modelIdsFor(profile.name).filter((id) =>
          matchesQuery(profile.name, id, q),
        );
        const favorites = favoriteIds(profile.name);
        const ordered = [
          ...ids.filter((id) => favorites.includes(id)),
          ...ids.filter((id) => !favorites.includes(id)),
        ];
        for (const id of ordered) {
          if (
            list.some(
              (row) => !row.custom && row.connection === profile.name && row.model === id,
            )
          ) {
            continue;
          }
          list.push({
            connection: profile.name,
            model: id,
            source: sourceFor(profile.name, id),
          });
        }
      }
      if (!exactMatch()) {
        const target =
          current.activeId !== null
            ? currentConnection(current)
            : connection() || currentConnection(current);
        list.push({
          connection: target,
          model: query().trim(),
          custom: true,
          source: target ? profileLabel(target) : "",
        });
      }
      return list;
    }
    const name = connection();
    const ids = modelIdsFor(name);
    const favorites = favoriteIds(name);
    return [
      ...ids.filter((id) => favorites.includes(id)).map((id) => ({
        connection: name,
        model: id,
        source: sourceFor(name, id),
      })),
      ...ids.filter((id) => !favorites.includes(id)).map((id) => ({
        connection: name,
        model: id,
        source: sourceFor(name, id),
      })),
    ];
  };
  const sections = () => {
    const list = rows();
    const q = query().trim();
    if (q) {
      return [{ heading: null as string | null, rows: list }];
    }
    const name = connection();
    const favorites = favoriteIds(name);
    const favoriteRows = list.filter((row) => favorites.includes(row.model));
    const otherRows = list.filter((row) => !favorites.includes(row.model));
    const result: {
      heading: string | null;
      rows: ReturnType<typeof rows>;
    }[] = [];
    if (favoriteRows.length > 0) {
      result.push({ heading: t("composer.favorites_heading"), rows: favoriteRows });
    }
    if (otherRows.length > 0) {
      result.push({
        heading:
          favoriteRows.length > 0
            ? t("composer.all_models_heading")
            : profileLabel(name) || t("composer.models_heading"),
        rows: otherRows,
      });
    }
    return result;
  };
  const orderedRows = () => sections().flatMap((section) => section.rows);
  const selectedIndex = () => {
    const list = orderedRows();
    if (list.length === 0) {
      return -1;
    }
    return Math.max(0, Math.min(highlight(), list.length - 1));
  };
  const selectedRow = () => orderedRows()[selectedIndex()] ?? null;

  const loadFor = (conn: string) => {
    pickedConnection.set(conn);
    if (conn) {
      model.client.loadConnectionModels?.(conn) ?? model.client.loadModels(conn);
    }
  };

  const close = () => open.set(false);

  const loadOpenCatalogs = () => {
    const current = snapshot();
    if (current.activeId) {
      const conn = currentConnection(current);
      if (conn && catalogFor(conn) === null && !current.models.loading) {
        model.client.loadModels(conn);
      }
      return;
    }
    for (const profile of current.profiles) {
      if (model.client.loadConnectionModels) {
        model.client.loadConnectionModels(profile.name);
      }
    }
    const conn = currentConnection(current);
    if (
      conn &&
      !model.client.loadConnectionModels &&
      catalogFor(conn) === null &&
      !current.models.loading
    ) {
      model.client.loadModels(conn);
    }
  };

  effect(() => {
    const request = model.composerPanel();
    if (!request || request.seq === handledPanel()) {
      return;
    }
    handledPanel.set(request.seq);
    if (snapshot().model === "NO MODEL") {
      model.toast(t("composer.choose_connection_and_model_first"), undefined, "danger");
      model.openSettings("models");
      return;
    }
    const conn = currentConnection(snapshot());
    pickedConnection.set(conn);
    query.set("");
    highlight.set(0);
    loadOpenCatalogs();
    if (request.target === "model") {
      open.set(true);
    }
  });

  let lastHighlightKey = "";
  effect(() => {
    const current = snapshot();
    const key = `${open()}|${query()}|${connection()}|${current.activeId ?? ""}|${current.model}`;
    if (key === lastHighlightKey) {
      return;
    }
    lastHighlightKey = key;
    if (!open()) {
      if (highlight() !== 0) {
        highlight.set(0);
      }
      if (highlightTouched()) {
        highlightTouched.set(false);
      }
      return;
    }
    if (highlightTouched()) {
      return;
    }
    const list = orderedRows();
    const q = query().trim().toLowerCase();
    if (q) {
      const exact = list.findIndex((row) => !row.custom && row.model.toLowerCase() === q);
      const next = exact >= 0 ? exact : 0;
      if (highlight() !== next) {
        highlight.set(next);
      }
      return;
    }
    const currentIndex = list.findIndex((row) => currentRow(row));
    const next = currentIndex >= 0 ? currentIndex : 0;
    if (highlight() !== next) {
      highlight.set(next);
    }
  });

  effect(() => {
    if (!open()) {
      return;
    }
    const unbindings = [
      keymap.bind(
        "escape",
        () => close(),
        { when: "always", overFocused: true },
      ),
      keymap.bind(
        "mod+d",
        () => {
          const row = selectedRow();
          if (row && !row.custom) {
            toggleFavoriteFor(row.connection, row.model);
          }
        },
        { when: "always", overFocused: true },
      ),
      keymap.bind(
        "down",
        () => moveHighlight(selectedIndex() + 1),
        { when: "always", overFocused: true },
      ),
      keymap.bind(
        "up",
        () => moveHighlight(selectedIndex() - 1),
        { when: "always", overFocused: true },
      ),
      keymap.bind(
        "home",
        () => {
          if (sliderFocused()) {
            setEffort(null);
            return;
          }
          highlightTouched.set(true);
          highlight.set(0);
        },
        { when: "always", overFocused: true },
      ),
      keymap.bind(
        "end",
        () => {
          if (sliderFocused()) {
            const efforts = supportedEfforts();
            setEffort(efforts.length > 0 ? efforts[efforts.length - 1] : null);
            return;
          }
          highlightTouched.set(true);
          highlight.set(Math.max(0, orderedRows().length - 1));
        },
        { when: "always", overFocused: true },
      ),
    ];
    cleanup(() => {
      for (const unbind of unbindings) {
        unbind();
      }
    });
  });

  const chooseModel = (conn: string, modelIdRaw: string) => {
    const modelId = modelIdRaw.trim();
    if (!conn) {
      model.toast(t("composer.choose_connection_first"), undefined, "danger");
      return;
    }
    if (!modelId) {
      return;
    }
    const before = snapshot();
    const wasRunning = before.running;
    const previousEffort = before.reasoningEffort;
    if (before.activeId) {
      const raw = model.client.selectModel(conn, modelId);
      const result = parseJson<{
        ok: boolean;
        error?: string;
        pending?: boolean;
        reasoningEffort?: string | null;
        previousEffort?: string | null;
      }>(raw, { ok: false });
      if (!result.ok) {
        model.toast(
          result.error ?? t("composer.select_model_failed"),
          undefined,
          "danger",
        );
        return;
      }
      model.refresh();
      const afterEffort =
        "reasoningEffort" in result
          ? result.reasoningEffort ?? null
          : snapshot().reasoningEffort;
      const fromEffort =
        "previousEffort" in result
          ? result.previousEffort ?? null
          : previousEffort;
      const notices: string[] = [];
      if (wasRunning || result.pending) {
        notices.push(
          t("composer.model_for_next_message", { model: modelLabel(modelId) }),
        );
      }
      if (fromEffort && afterEffort !== fromEffort) {
        if (afterEffort) {
          notices.push(
            t("composer.effort_clamped", {
              before: effortLabel(fromEffort),
              after: effortLabel(afterEffort),
              model: modelLabel(modelId),
            }),
          );
        } else {
          notices.push(
            t("composer.effort_cleared_for_model", {
              before: effortLabel(fromEffort),
              model: modelLabel(modelId),
            }),
          );
        }
      }
      if (notices.length > 0) {
        model.setNotice(notices.join(" · "));
      }
    } else {
      const saved = parseJson<{ ok: boolean; error?: string }>(
        model.client.setDefaultModel(conn, modelId),
        { ok: false },
      );
      if (!saved.ok) {
        model.toast(
          saved.error ?? t("composer.set_default_model_failed"),
          undefined,
          "danger",
        );
        return;
      }
      const connectionResult = parseJson<{ ok: boolean; error?: string }>(
        model.client.setDefaultConnection(conn),
        { ok: false },
      );
      if (!connectionResult.ok) {
        model.toast(
          connectionResult.error ?? t("composer.select_connection_failed"),
          undefined,
          "danger",
          );
      }
      model.refresh();
      if (connectionResult.ok) {
        model.setNotice(
          t("composer.model_default_set", {
            model: modelLabel(modelId),
            connection: profileLabel(conn),
          }),
        );
      }
      pickedConnection.set(conn);
    }
    close();
  };

  const setEffort = (effort: string | null) => {
    if (!model.client.setReasoningEffort) {
      model.toast(
        t("composer.reasoning_effort_unavailable"),
        undefined,
        "danger",
      );
      return;
    }
    const raw = model.client.setReasoningEffort(effort);
    const result = parseJson<{ ok: boolean; error?: string }>(raw, { ok: false });
    if (!result.ok) {
      model.toast(
        result.error ?? t("composer.change_effort_failed"),
        undefined,
        "danger",
      );
      return;
    }
    model.refresh();
  };

  const supportedEfforts = () => {
    const current = snapshot();
    if (current.reasoningEfforts.length > 0) {
      return current.reasoningEfforts;
    }
    const entry = catalogFor(current.connection)?.models.find(
      (item) => item.id === current.model,
    );
    if (entry?.reasoning_efforts) {
      return entry.reasoning_efforts;
    }
    return current.reasoningEfforts;
  };

  const modelText = () => {
    const current = snapshot().model;
    return current === "NO MODEL" ? t("composer.no_model") : modelLabel(current);
  };

  const hasReadyProfile = () =>
    snapshot().profiles.some((profile) => profile.credentialReady);

  const effortHint = () => {
    const effort = snapshot().reasoningEffort;
    return effort ? effortLabel(effort) : "";
  };

  const chooseHighlighted = () => {
    const row = selectedRow();
    if (row) {
      if (row.custom) {
        chooseModel(row.connection, query().trim());
      } else {
        chooseModel(row.connection, row.model);
      }
    } else if (query().trim().length > 0) {
      chooseModel(
        snapshot().activeId ? currentConnection(snapshot()) : connection(),
        query().trim(),
      );
    }
  };

  const moveHighlight = (next: number) => {
    highlightTouched.set(true);
    const count = orderedRows().length;
    if (count === 0) {
      highlight.set(0);
      return;
    }
    highlight.set(((next % count) + count) % count);
  };

  const currentRow = (row: { connection: string; model: string; custom?: boolean }) =>
    !row.custom &&
    row.connection === (snapshot().activeId ? currentConnection(snapshot()) : currentConnection(snapshot())) &&
    row.model === snapshot().model;

  const renderBody = () => {
    const current = snapshot();
    const name = connection();
    const loading = loadingFor(name);
    const error = errorFor(name);
    const sectionsList = sections();
    const total = orderedRows().length;
    const active = selectedIndex();
    let index = 0;
    return (
      <Scroll class="max-h-[280px] w-full min-w-0">
        <View
          role="listbox"
          accessibilityLabel={t("composer.model_list_accessibility")}
          class="flex w-full min-w-0 flex-col"
        >
          <If when={loading}>
            <View class="flex flex-row items-center gap-2 px-2.5 py-2">
              <Spinner
                variant="matrix"
                size="sm"
                accessibilityLabel={t("composer.loading_models_accessibility")}
              />
              <Text class="font-mono text-xs text-muted-foreground">
                {t("composer.loading_models")}
              </Text>
            </View>
          </If>
          <If when={!loading && (error ?? "").length > 0}>
            <Text class="px-2.5 py-2 font-mono text-[11px] text-destructive">
              {error ?? ""}
            </Text>
          </If>
          {sectionsList.map((section) => (
            <View
          role="listbox"
          accessibilityLabel={t("composer.model_list_accessibility")}
          class="flex w-full min-w-0 flex-col"
        >
              <If when={section.heading !== null}>
                <MenuHeading text={section.heading ?? ""} />
              </If>
              {section.rows.map((row) => {
                const rowIndex = index++;
                const selected = currentRow(row);
                const highlighted = rowIndex === active;
                const source = row.source;
                return (
                  <View class="flex w-full min-w-0 flex-row items-center gap-1">
                    <View
                      role="option"
                      focusable
                      accessibilityLabel={
                        row.custom
                          ? t("composer.use_query_label", { query: row.model })
                          : t("composer.use_model_accessibility", { model: row.model })
                      }
                      accessibilityState={{ selected: selected || highlighted }}
                      onPress={() => chooseModel(row.connection, row.model)}
                      class={`flex min-w-0 flex-1 cursor-pointer flex-row items-center gap-2 px-2.5 py-1.5 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring ${
                        highlighted ? "bg-secondary" : "hover:bg-secondary"
                      }`}
                    >
                      <Text class="min-w-0 flex-1 truncate font-mono text-xs text-foreground">
                        {row.custom
                          ? t("composer.use_query_label", { query: row.model })
                          : modelLabel(row.model)}
                      </Text>
                      <If when={source.length > 0}>
                        <Text class="max-w-[100px] shrink-0 truncate font-mono text-[10px] text-muted-foreground">
                          {source}
                        </Text>
                      </If>
                      <If when={selected}>
                        <PixelIcon name="check" size="xs" tone="primary" />
                      </If>
                    </View>
                    <If when={!row.custom}>
                      <IconButton
                        icon="star"
                        glyph={isFavorite(row.connection, row.model) ? "★" : "☆"}
                        terminalGlyph={isFavorite(row.connection, row.model) ? "★" : "☆"}
                        active={isFavorite(row.connection, row.model)}
                        label={
                          isFavorite(row.connection, row.model)
                            ? t("composer.remove_favorite_label", { model: row.model })
                            : t("composer.add_favorite_label", { model: row.model })
                        }
                        onPress={() => toggleFavoriteFor(row.connection, row.model)}
                      />
                    </If>
                  </View>
                );
              })}
            </View>
          ))}
          <If
            when={
              !loading &&
              total === 0 &&
              query().trim().length === 0
            }
          >
            <Text class="px-2.5 py-2 font-mono text-[11px] text-muted-foreground">
              {t("composer.connection_no_models")}
            </Text>
          </If>
        </View>
      </Scroll>
    );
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
          highlight.set(0);
          highlightTouched.set(false);
          sliderFocused.set(false);
          loadOpenCatalogs();
        }
      }}
    >
      <PopoverTrigger
        label={null}
        accessibilityLabel={t("composer.model_picker_accessibility", {
          model: snapshot().model,
        })}
        disabled={snapshot().model === "NO MODEL" && !hasReadyProfile()}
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
            {snapshot().model === "NO MODEL" ? t("composer.no_model") : modelText()}
          </Text>
          <If when={effortHint().length > 0}>
            <Text class="shrink-0 font-mono text-[11px] text-muted-foreground">
              {effortHint()}
            </Text>
          </If>
          <If when={snapshot().pending !== null}>
            <Text class="shrink-0 font-mono text-[10px] text-muted-foreground">
              {t("composer.next_message_tag")}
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
      <PopoverContent contentClass="w-[380px] p-0">
        <MenuPanel class="w-full max-w-[380px]">
          <View class="flex w-full min-w-0 flex-col gap-2 p-2">
            <If when={!snapshot().activeId && profiles().length > 0}>
              <NativeSelect
                options={profiles().map((item) => ({
                  value: item.name,
                  title: item.credentialReady
                    ? item.label
                    : t("composer.connection_needs_setup", { label: item.label }),
                }))}
                value={connection()}
                accessibilityLabel={t("composer.connection_accessibility")}
                size="sm"
                onChange={(event) => loadFor(event.value)}
              />
            </If>
            <Input
              value={query()}
              placeholder={t("composer.search_placeholder")}
              accessibilityLabel={t("composer.search_models_accessibility")}
              autoFocus
              autoCorrect={false}
              class="h-8 w-full"
              onKeyPress={(event) => {
                const key = event.key.length > 1 ? event.key.toLowerCase() : event.key;
                if (key === "down" || key === "arrowdown") {
                  moveHighlight(selectedIndex() + 1);
                } else if (key === "up" || key === "arrowup") {
                  moveHighlight(selectedIndex() - 1);
                } else if (key === "home") {
                  highlightTouched.set(true);
                  highlight.set(0);
                } else if (key === "end") {
                  highlightTouched.set(true);
                  highlight.set(Math.max(0, orderedRows().length - 1));
                } else if (key === "enter") {
                  chooseHighlighted();
                } else if (key === "escape") {
                  close();
                }
              }}
              onChange={(event) => {
                query.set(event.value);
                highlightTouched.set(false);
                highlight.set(0);
              }}
            />
          </View>
          {renderBody()}
          <Divider />
          <View class="flex w-full flex-col gap-1.5 p-2">
            <View
              class="w-full min-w-0"
              onFocusIn={() => sliderFocused.set(true)}
              onFocusOut={() => sliderFocused.set(false)}
            >
              <EffortSlider
                value={() => snapshot().reasoningEffort}
                efforts={() => supportedEfforts()}
                onChange={(next) => setEffort(next)}
                testID="composer-effort-slider"
              />
            </View>
            <If
              when={
                snapshot().reasoningEffort !== null &&
                supportedEfforts().length > 0 &&
                !supportedEfforts().includes(snapshot().reasoningEffort ?? "")
              }
            >
              <Text class="font-mono text-[10px] text-destructive">
                {t("composer.effort_unsupported_saved", {
                  effort: effortLabel(snapshot().reasoningEffort),
                  model: modelLabel(snapshot().model),
                })}
              </Text>
            </If>
          </View>
          <Divider />
          <MenuRow
            label={t("composer.manage_connections")}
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

function ComposerImageTile(props: {
  model: AppModel;
  attachment: AttachmentDraft;
  dataUrl: string;
  index: number;
  previewItems: () => ImageLightboxItem[];
}) {
  const model = props.model;
  const attachment = props.attachment;
  const removeLabel = () =>
    t("composer.remove_attachment_accessibility", { name: attachment.name });
  const open = () => {
    const items = props.previewItems();
    const index = items.findIndex((item) => item.path === attachment.path);
    model.openLightbox(items, index < 0 ? 0 : index);
  };
  return (
    <View
      testID={`composer-attachment-${props.index}`}
      class="relative flex h-14 w-14 shrink-0 items-center justify-center overflow-hidden border border-border bg-muted hover:border-primary focus-within:border-primary"
    >
      <View
        role="button"
        focusable
        accessibilityLabel={t("composer.attached_image_accessibility", {
          name: attachment.name,
        })}
        tooltip={
          <TooltipContent
            text={t("composer.preview_attachment", { name: attachment.name })}
          />
        }
        onPress={open}
        class="flex h-full w-full cursor-pointer items-center justify-center focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
      >
        <Image
          testID={`composer-attachment-image-${props.index}`}
          src={props.dataUrl}
          class="h-full w-full object-cover"
        />
      </View>
      <Button
        label="×"
        variant="ghost"
        size="icon-xs"
        class="absolute right-0 top-0 border-0 bg-background hover:border-0 hover:bg-secondary"
        accessibilityLabel={removeLabel()}
        tooltip={<TooltipContent text={removeLabel()} />}
        onPress={() => model.removeAttachment(attachment.key)}
      />
    </View>
  );
}

function ComposerFileChip(props: {
  model: AppModel;
  attachment: AttachmentDraft;
  index: number;
}) {
  const model = props.model;
  const attachment = props.attachment;
  const removeLabel = () =>
    t("composer.remove_attachment_accessibility", { name: attachment.name });
  return (
    <View
      testID={`composer-attachment-${props.index}`}
      role="group"
      accessibilityLabel={t("composer.attached_accessibility", {
        kind: attachment.kind,
        name: attachment.name,
      })}
      class="flex h-14 min-w-0 max-w-[240px] shrink-0 flex-row items-center gap-2 bg-secondary px-2 hover:bg-accent focus-within:bg-accent"
    >
      <View class="flex h-9 w-9 shrink-0 items-center justify-center bg-background">
        <FileTypeIcon path={attachment.path} size="sm" tone="muted" />
      </View>
      <View class="flex min-w-0 flex-1 flex-col gap-0.5">
        <Text class="min-w-0 truncate font-mono text-xs font-bold text-foreground">
          {attachment.name}
        </Text>
        <Text class="min-w-0 truncate font-mono text-[11px] text-muted-foreground">
          {attachmentMeta(attachment)}
        </Text>
      </View>
      <Button
        label="×"
        variant="ghost"
        size="icon-xs"
        class="border-0 bg-transparent hover:border-0 hover:bg-background"
        accessibilityLabel={removeLabel()}
        tooltip={<TooltipContent text={removeLabel()} />}
        onPress={() => model.removeAttachment(attachment.key)}
      />
    </View>
  );
}

function ComposerTerminalChip(props: {
  model: AppModel;
  attachment: AttachmentDraft;
  dataUrl: string | null;
  index: number;
  previewItems: () => ImageLightboxItem[];
}) {
  const model = props.model;
  const attachment = props.attachment;
  const interactive = () =>
    attachment.kind === "image" && (props.dataUrl ?? "").length > 0;
  const removeLabel = () =>
    t("composer.remove_attachment_accessibility", { name: attachment.name });
  const open = () => {
    if (!interactive()) {
      return;
    }
    const items = props.previewItems();
    const index = items.findIndex((item) => item.path === attachment.path);
    model.openLightbox(items, index < 0 ? 0 : index);
  };
  return (
    <View
      testID={`composer-attachment-${props.index}`}
      class="flex min-w-0 max-w-full shrink-0 flex-row items-center gap-1 bg-secondary px-1.5 py-0.5"
    >
      <View
        role={interactive() ? "button" : "group"}
        focusable={interactive()}
        accessibilityLabel={
          interactive()
            ? t("composer.attached_image_accessibility", { name: attachment.name })
            : t("composer.attached_accessibility", {
                kind: attachment.kind,
                name: attachment.name,
              })
        }
        onPress={interactive() ? open : undefined}
        class="flex min-w-0 flex-row items-center gap-1 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
      >
        <Text class="shrink-0 font-mono text-[11px] font-bold text-muted-foreground">
          {attachmentGlyph(attachment)}
        </Text>
        <Text class="min-w-0 max-w-[160px] truncate font-mono text-[11px] font-bold text-foreground">
          {attachment.name}
        </Text>
        <Text class="min-w-0 max-w-[120px] truncate font-mono text-[11px] text-muted-foreground">
          {attachmentMeta(attachment)}
        </Text>
      </View>
      <Button
        label="×"
        variant="ghost"
        size="xs"
        accessibilityLabel={removeLabel()}
        onPress={() => model.removeAttachment(attachment.key)}
      />
    </View>
  );
}

function AttachButton(props: { model: AppModel }) {
  const model = props.model;
  const open = signal(false);
  const snapshot = () => model.state();
  const close = () => open.set(false);
  const imageCount = () =>
    model.attachments().filter((item) => item.kind === "image").length;
  const pasteImage = () => attachClipboardImage(model);
  return (
    <Popover
      placement="top"
      align="start"
      open={open()}
      onOpenChange={({ open: next }) => open.set(next)}
    >
      <WithTooltip
        label={t("composer.attach_images_files")}
        placement="top"
        align="start"
      >
        <PopoverTrigger
          label={null}
          accessibilityLabel={t("composer.attach_images_files")}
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
              label={t("composer.choose_images")}
              icon="attachment"
              disabled={imageCount() >= 8}
              onPress={() => {
                close();
                void model.attachImages();
              }}
            />
            <MenuRow
              label={t("composer.paste_image")}
              icon="copy"
              disabled={imageCount() >= 8}
              onPress={() => {
                close();
                void pasteImage();
              }}
            />
          </If>
          <MenuRow
            label={t("composer.attach_file_by_path")}
            icon="file-text"
            onPress={() => {
              close();
              model.prompt({
                title: t("composer.attach_file_title"),
                body: t("composer.attach_file_body"),
                placeholder: t("composer.attach_file_placeholder"),
                confirmLabel: t("composer.attach_file_confirm"),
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
  const branches = signal<GitBranchRow[]>([]);
  const snapshot = () => model.state();
  const branch = () => snapshot().git.branch ?? "";
  const close = () => open.set(false);
  const changedCount = () =>
    snapshot().git.stagedCount +
    snapshot().git.unstagedCount +
    snapshot().git.untrackedCount;
  const otherBranches = () => branches().filter((item) => !item.current).slice(0, 12);
  const loadBranches = () => {
    if (!model.client.gitBranches) {
      branches.set([]);
      return;
    }
    const parsed = parseJson<{ ok?: boolean; branches?: GitBranchRow[]; error?: string }>(
      model.client.gitBranches(snapshot().cwd),
      { ok: false },
    );
    branches.set(parsed.ok ? parsed.branches ?? [] : []);
  };
  const switchBranch = (name: string) => {
    close();
    if (!model.client.gitBranchAction) {
      model.toast(t("composer.branch_switch_unavailable"), undefined, "danger");
      return;
    }
    const result = parseJson<{ ok: boolean; error?: string }>(
      model.client.gitBranchAction(snapshot().cwd, "switch", name),
      { ok: false, error: t("composer.branch_switch_failed", { name }) },
    );
    model.refresh();
    if (!result.ok) {
      model.toast(
        result.error ?? t("composer.branch_switch_failed", { name }),
        undefined,
        "danger",
      );
      return;
    }
    model.toast(t("composer.switched_to_branch", { name }));
    loadBranches();
  };
  const createBranch = () => {
    close();
    model.prompt({
      title: t("composer.new_branch_title"),
      body: t("composer.new_branch_body"),
      placeholder: t("composer.new_branch_placeholder"),
      confirmLabel: t("composer.new_branch_confirm"),
      onConfirm: (value) => {
        const name = value.trim();
        if (!name) {
          return;
        }
        if (!model.client.gitBranchAction) {
          model.toast(
            t("composer.branch_create_unavailable"),
            undefined,
            "danger",
          );
          return;
        }
        const result = parseJson<{ ok: boolean; error?: string }>(
          model.client.gitBranchAction(snapshot().cwd, "create", name),
          { ok: false, error: t("composer.create_branch_failed") },
        );
        model.refresh();
        if (!result.ok) {
          model.toast(
            result.error ?? t("composer.create_branch_failed"),
            undefined,
            "danger",
          );
        } else {
          model.toast(t("composer.switched_to_branch", { name }));
        }
      },
    });
  };
  const createWorktree = () => {
    close();
    const source = snapshot().currentProject.cwd || snapshot().cwd;
    model.prompt({
      title: t("composer.new_worktree_title"),
      body: t("composer.new_worktree_body"),
      placeholder: t("composer.new_worktree_placeholder"),
      confirmLabel: t("composer.create_worktree_confirm"),
      onConfirm: (value) => {
        const name = value.trim();
        if (!name) {
          return;
        }
        const raw = model.client.createWorktree(snapshot().cwd, name, null);
        const result = parseJson<{
          ok: boolean;
          error?: string;
          message?: string;
          worktree?: { path?: string };
        }>(raw, { ok: false, error: t("composer.create_worktree_failed") });
        model.refresh();
        if (result.ok) {
          model.toast(result.message ?? t("composer.worktree_created"));
          const path = result.worktree?.path;
          if (path) {
            runWorktreeSetup(model, source, path);
          }
        } else {
          model.toast(
            result.error ?? t("composer.create_worktree_failed"),
            undefined,
            "danger",
          );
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
        onOpenChange={({ open: next }) => {
          open.set(next);
          if (next) {
            loadBranches();
          }
        }}
      >
        <PopoverTrigger
          label={null}
          accessibilityLabel={t("composer.branch_menu_accessibility", {
            branch: branch(),
          })}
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
            <MenuHeading text={t("composer.on_branch_heading")} />
            <MenuRow
              label={t("composer.branch_changed_summary", {
                branch: branch(),
                count: changedCount(),
              })}
              disabled
            />
            <If when={otherBranches().length > 0}>
              <Divider />
              <MenuHeading text={t("composer.switch_branch_heading")} />
              {otherBranches().map((item) => (
                <MenuRow
                  label={item.name}
                  icon="git-branch"
                  onPress={() => switchBranch(item.name)}
                />
              ))}
            </If>
            <Divider />
            <MenuRow
              label={t("composer.new_branch_menu")}
              icon="git-branch"
              disabled={snapshot().busy}
              onPress={createBranch}
            />
            <If when={snapshot().worktrees.available}>
              <MenuRow
                label={t("composer.new_worktree_menu")}
                icon="git-merge"
                disabled={snapshot().busy}
                onPress={createWorktree}
              />
            </If>
            <Divider />
            <MenuRow
              label={t("composer.open_git_panel")}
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
    finish(raw, t("composer.approval_decision_failed"));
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
    finish(raw, t("composer.answer_failed"));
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
              {t("composer.waiting_for_decision", { count: pendingCount() })}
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
          title={t("composer.host_error_title")}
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
              ? t("composer.reconnected_title")
              : reconnect()?.phase === "failed"
                ? t("composer.connection_failed_title")
                : reconnect()?.phase === "cancelled"
                  ? t("composer.reconnect_stopped_title")
                  : t("composer.reconnecting_title")
          }
          body={reconnect()?.message ?? ""}
        />
      </If>
      <If when={model.notice() !== null}>
        <NoticeBanner
          tone="warning"
          title={t("composer.notice_title")}
          body={model.notice() ?? ""}
          dismissible
          onDismiss={() => model.setNotice(null)}
        />
      </If>
      <If when={!waiting() && retryText() !== null}>
        <NoticeBanner
          tone="warning"
          title={
            ["error", "failed"].includes(snapshot().status)
              ? t("composer.turn_failed_title")
              : t("composer.turn_cancelled_title")
          }
          body={
            ["error", "failed"].includes(snapshot().status)
              ? t("composer.turn_failed_body", {
                  message: retryText() ?? "",
                })
              : t("composer.turn_cancelled_body", {
                  message: retryText() ?? "",
                })
          }
          actions={[
            { id: "retry", label: t("composer.retry") },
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
          title={
            limitBanner()?.state === "exhausted"
              ? t("composer.usage_limit_reached_title")
              : t("composer.usage_limit_near_title")
          }
          body={limitBanner()?.message ?? limitBanner()?.remainingLabel ?? ""}
          actions={[{ id: "model", label: t("composer.switch_model") }]}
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

interface SlashCompletion {
  start: number;
  query: string;
  atStart: boolean;
}

function slashCompletion(text: string): SlashCompletion | null {
  if (!text || /^\s/.test(text)) {
    return null;
  }
  let start = text.length;
  while (start > 0 && !/\s/.test(text[start - 1] ?? "")) {
    start -= 1;
  }
  const token = text.slice(start);
  if (!token.startsWith("/")) {
    return null;
  }
  if (token.indexOf("/", 1) >= 0) {
    return null;
  }
  return { start, query: token.slice(1).toLowerCase(), atStart: start === 0 };
}

export function ComposerDock(props: { model: AppModel }) {
  const model = props.model;
  const snapshot = () => model.state();
  const composerRef = signal<ComposerRef | undefined>(undefined);
  const lastFocusTick = signal(0);
  const popupSuppressed = signal<string | null>(null);
  const mention = signal<{ start: number; query: string } | null>(null);
  const fileMatches = signal<string[]>(NO_FILE_MATCHES);
  const popupIndex = linkedSignal(() => {
    model.draft();
    fileMatches();
    return 0;
  });
  const dynamicCommands = signal<MessageCommand[]>([]);
  const dismissedKey = signal<string | null>(null);
  const expandedQueue = signal<Record<number, true>>({});
  const dragActive = signal(false);
  const shiftHeld = signal(false);
  const requestedSuggestion = signal<Record<string, true>>({});
  let lastCommandsKey = "";
  let lastSearchKey = "";
  let suggestionTimer: ReturnType<typeof setTimeout> | undefined;
  let suggestionGeneration = 0;
  let lastSuggestionTarget = { sessionId: null as string | null, turn: 0 };
  let lastSendAt = 0;

  const mod = platform.os === "macos" ? "⌘" : "Ctrl+";
  const waiting = () =>
    snapshot().approvals.some((approval) => approval.resolution === null) ||
    snapshot().questions.some((question) => question.response === null);
  const activeQueued = () =>
    model.queued().filter((entry) => entry.sessionId === snapshot().activeId);
  const canStop = () => snapshot().running || snapshot().shellRunning !== null;
  const shellMode = () => {
    const text = model.draft();
    return !/^\s/.test(text) && text.startsWith("!");
  };
  const busyModal = () =>
    model.settingsOpen() ||
    model.paletteOpen() ||
    model.confirmRequest() !== null ||
    model.promptRequest() !== null ||
    model.rewindState() !== null ||
    model.helpOpen() ||
    model.lightbox() !== null;

  const commands = () => dynamicCommands();
  const commandCompletion = () => slashCompletion(model.draft());
  const commandQuery = () => commandCompletion()?.query ?? null;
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
      const description =
        command.description ||
        (command.kind === "skill" ? t("composer.skill_default_description") : "");
      if (
        command.name.toLowerCase().includes(query) ||
        description.toLowerCase().includes(query)
      ) {
        items.push({
          name: label,
          description,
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
      add(skill.name, skill.description || "", skill.content ?? "", "skill");
    }
    dynamicCommands.set(list);
  });

  const currentCwd = computed(() => snapshot().cwd);

  effect(() => {
    const text = model.draft();
    const query = commandQuery();
    if (query !== null || shellMode()) {
      lastSearchKey = "";
      if (mention() !== null) {
        mention.set(null);
      }
      if (fileMatches().length > 0) {
        fileMatches.set(NO_FILE_MATCHES);
      }
      return;
    }
    const found = parseMention(text);
    if (!found) {
      lastSearchKey = "";
      if (mention() !== null) {
        mention.set(null);
      }
      if (fileMatches().length > 0) {
        fileMatches.set(NO_FILE_MATCHES);
      }
      return;
    }
    const cwd = currentCwd();
    const key = `${cwd}|${found.query}`;
    const previousMention = mention();
    if (
      !previousMention ||
      previousMention.start !== found.start ||
      previousMention.query !== found.query
    ) {
      mention.set(found);
    }
    if (key === lastSearchKey) {
      return;
    }
    lastSearchKey = key;
    if (!model.client.searchFiles || !cwd) {
      if (fileMatches().length > 0) {
        fileMatches.set(NO_FILE_MATCHES);
      }
      return;
    }
    const raw = model.client.searchFiles(cwd, found.query);
    const result = parseJson<{ ok?: boolean; files?: string[] }>(raw, { ok: false });
    const next = result.ok && Array.isArray(result.files) ? result.files.slice(0, 20) : NO_FILE_MATCHES;
    const previous = fileMatches();
    if (next.length !== previous.length || next.some((item, index) => item !== previous[index])) {
      fileMatches.set(next);
    }
  });

  effect(() => {
    const current = snapshot();
    const sid = current.activeId;
    const turn = lastTurn();
    const previous = lastSuggestionTarget;
    if (sid !== previous.sessionId || turn !== previous.turn) {
      if (previous.sessionId) {
        const old = model.suggestion();
        if (
          old &&
          old.sessionId === previous.sessionId &&
          old.turn === previous.turn &&
          old.status === "pending"
        ) {
          model.cancelSuggestion(previous.turn, previous.sessionId);
        }
      }
      lastSuggestionTarget = { sessionId: sid, turn };
    }
  });

  effect(() => {
    const current = snapshot();
    const key = suggestionKeyFor(current.activeId, lastTurn());
    const generation = ++suggestionGeneration;
    if (suggestionTimer !== undefined) {
      clearTimeout(suggestionTimer);
      suggestionTimer = undefined;
    }
    cleanup(() => {
      if (suggestionTimer !== undefined) {
        clearTimeout(suggestionTimer);
        suggestionTimer = undefined;
      }
    });
    const empty = model.draft().trim().length === 0 && model.attachments().length === 0;
    if (
      !current.activeId ||
      !key ||
      !empty ||
      current.running ||
      waiting() ||
      !model.nextQuestion() ||
      dismissedKey() === key ||
      popupOpen() ||
      current.retryText !== null ||
      ["error", "failed", "cancelled", "refused", "stopped_max_cost"].includes(current.status)
    ) {
      return;
    }
    const requested = requestedSuggestion();
    if (requested[key]) {
      return;
    }
    const turn = lastTurn();
    suggestionTimer = setTimeout(() => {
      if (generation !== suggestionGeneration) {
        return;
      }
      const latest = requestedSuggestion();
      if (latest[key]) {
        return;
      }
      requestedSuggestion.set({ ...latest, [key]: true });
      model.requestSuggestion(turn);
    }, 150);
  });

  effect(() => {
    const current = snapshot();
    const sid = current.activeId;
    const turn = lastTurn();
    const key = suggestionKeyFor(sid, turn);
    const suggestion = model.suggestion();
    if (!key || !suggestion || suggestion.sessionId !== sid || suggestion.turn !== turn) {
      return;
    }
    if (model.attachments().length > 0) {
      if (dismissedKey() === key) {
        return;
      }
      dismissedKey.set(key);
      if (suggestion.status === "pending" || suggestion.status === "ready") {
        model.cancelSuggestion(turn, sid);
      }
      return;
    }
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

  effect(() => {
    if (platform.idiom !== "terminal") {
      return;
    }
    const unbind = keymap.bind(
      "ctrl+j",
      () => {
        if (busyModal()) {
          return;
        }
        model.draft.set(`${model.draft()}\n`);
        focus();
      },
      { when: "always", overFocused: true },
    );
    cleanup(unbind);
  });

  effect(() => {
    const running = snapshot().running;
    const empty =
      model.draft().trim().length === 0 && model.attachments().length === 0;
    const queued = activeQueued();
    if (!running || !empty || queued.length === 0 || busyModal()) {
      return;
    }
    const last = queued[queued.length - 1];
    const unbind = keymap.bind(
      "up",
      () => {
        model.takeBackQueued(last.id);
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

  const applyModelArg = (name: string) => {
    const current = snapshot();
    const modelId = name.trim();
    if (!modelId) {
      model.openComposerPanel("model");
      return;
    }
    const conn = currentConnection(current);
    if (!conn) {
      model.toast(t("composer.choose_connection_first"), undefined, "danger");
      return;
    }
    if (current.activeId) {
      const raw = model.client.selectModel(conn, modelId);
      const result = parseJson<{
        ok: boolean;
        error?: string;
        pending?: boolean;
        reasoningEffort?: string | null;
        previousEffort?: string | null;
      }>(raw, { ok: false });
      if (!result.ok) {
        model.toast(
          result.error ?? t("composer.select_model_failed"),
          undefined,
          "danger",
        );
        return;
      }
      model.refresh();
      const after =
        "reasoningEffort" in result
          ? result.reasoningEffort ?? null
          : snapshot().reasoningEffort;
      const before =
        "previousEffort" in result
          ? result.previousEffort ?? null
          : current.reasoningEffort;
      const notices: string[] = [
        current.running || result.pending
          ? t("composer.model_for_next_message", { model: modelLabel(modelId) })
          : t("composer.model_set", { model: modelLabel(modelId) }),
      ];
      if (before && after !== before) {
        notices.push(
          after
            ? t("composer.effort_clamped", {
                before: effortLabel(before),
                after: effortLabel(after),
                model: modelLabel(modelId),
              })
            : t("composer.effort_cleared_for_model", {
                before: effortLabel(before),
                model: modelLabel(modelId),
              }),
        );
      }
      model.setNotice(notices.join(" · "));
      return;
    }
    const saved = parseJson<{ ok: boolean; error?: string }>(
      model.client.setDefaultModel(conn, modelId),
      { ok: false },
    );
    if (!saved.ok) {
      model.toast(
        saved.error ?? t("composer.set_default_model_failed"),
        undefined,
        "danger",
      );
      return;
    }
    const connectionResult = parseJson<{ ok: boolean; error?: string }>(
      model.client.setDefaultConnection(conn),
      { ok: false },
    );
    model.refresh();
    if (!connectionResult.ok) {
      model.toast(
        connectionResult.error ?? t("composer.select_connection_failed"),
        undefined,
        "danger",
      );
      return;
    }
    model.setNotice(
      t("composer.model_default_set", {
        model: modelLabel(modelId),
        connection: currentConnection(snapshot()),
      }),
    );
  };

  const applyEffortArg = (raw: string) => {
    let value = raw.trim().toLowerCase();
    if (!value) {
      model.openComposerPanel("effort");
      return;
    }
    if (value === "off") {
      value = "none";
    } else if (value === "on") {
      value = "high";
    }
    if (!model.client.setReasoningEffort) {
      model.toast(
        t("composer.reasoning_effort_unavailable"),
        undefined,
        "danger",
      );
      return;
    }
    const result = parseJson<{
      ok: boolean;
      error?: string;
      reasoningEffort?: string | null;
      pending?: boolean;
    }>(model.client.setReasoningEffort(value), { ok: false });
    if (!result.ok) {
      model.toast(
        result.error ?? t("composer.change_effort_failed"),
        undefined,
        "danger",
      );
      return;
    }
    model.refresh();
    const effort = result.reasoningEffort ?? snapshot().reasoningEffort;
    model.setNotice(
      t(snapshot().running || result.pending ? "composer.effort_set_next" : "composer.effort_set", {
        effort: effortLabel(effort),
      }),
    );
  };

  const executeBuiltin = (name: string, args: string): boolean => {
    const current = snapshot();
    const id = current.activeId;
    const resolved = resolveBuiltinAlias(name);
    model.draft.set("");
    switch (resolved) {
      case "/new":
        model.newChat();
        return true;
      case "/model":
        applyModelArg(args);
        return true;
      case "/effort":
        applyEffortArg(args);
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
          model.toast(t("composer.open_conversation_first"), undefined, "danger");
          return true;
        }
        const title = args.trim();
        if (title.length > 0) {
          model.renameSession(id, title);
        } else {
          model.prompt({
            title: t("composer.rename_conversation_title"),
            body: t("composer.rename_conversation_body"),
            value: current.title,
            placeholder: t("composer.rename_conversation_placeholder"),
            confirmLabel: t("composer.rename_conversation_confirm"),
            onConfirm: (value) => {
              model.renameSession(id, value.trim());
            },
          });
        }
        return true;
      }
      case "/export": {
        const target = args.trim();
        const lower = target.toLowerCase();
        const format = lower.endsWith(".md") || lower.endsWith(".markdown") ? "md" : "html";
        if (target) {
          model.exportActive(format, target);
        } else {
          model.exportActive("html");
        }
        return true;
      }
      case "/copy": {
        const parts = args.trim().split(/\s+/).filter(Boolean);
        const code = parts[0]?.toLowerCase() === "code";
        const countRaw = code ? parts[1] : parts[0];
        if (countRaw && !/^\d+$/.test(countRaw)) {
          model.toast(t("composer.copy_usage"));
          return true;
        }
        const count = countRaw ? Number(countRaw) : 1;
        if (count < 1) {
          model.toast(t("composer.copy_usage"));
          return true;
        }
        model.copyLastReply(count, code);
        return true;
      }
      case "/pin": {
        if (!id) {
          model.toast(t("composer.open_conversation_first"), undefined, "danger");
          return true;
        }
        const row = current.sessions.find((item) => item.id === id);
        model.pinSession(id, !row?.pinned);
        return true;
      }
      case "/archive": {
        if (!id) {
          model.toast(t("composer.open_conversation_first"), undefined, "danger");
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
      case "/fork": {
        if (!id) {
          model.toast(t("composer.open_conversation_first"), undefined, "danger");
          return true;
        }
        const turn = lastTurn();
        if (turn === 0) {
          model.toast(t("composer.nothing_to_fork"));
          return true;
        }
        model.branchAtTurn(turn);
        return true;
      }
      case "/resume":
        model.paletteOpen.set(true);
        return true;
      case "/status":
        model.openSettings("about");
        return true;
      case "/usage":
        model.openSettings("usage");
        return true;
      case "/logout": {
        const service =
          current.connection ||
          current.profiles.find((profile) => profile.default)?.name ||
          current.profiles[0]?.name ||
          "";
        if (!service) {
          model.toast(t("composer.no_connection_to_logout"), undefined, "danger");
          return true;
        }
        model.confirm({
          title: t("composer.logout_title"),
          body: t("composer.logout_body", { connection: service }),
          confirmLabel: t("composer.logout_confirm"),
          danger: true,
          onConfirm: () => {
            const result = parseJson<{ ok: boolean; message?: string; error?: string }>(
              model.client.signOut(service),
              { ok: true },
            );
            model.refresh();
            if (result.ok) {
              model.toast(result.message ?? t("composer.logged_out", { connection: service }));
            } else {
              model.toast(
                result.error ?? t("composer.logout_failed"),
                undefined,
                "danger",
              );
            }
          },
        });
        return true;
      }
      case "/theme": {
        const arg = args.trim().toLowerCase();
        const appearance = model.appearance();
        if (!arg) {
          const index = THEME_IDS.indexOf(appearance.themeId);
          const next = THEME_IDS[(index + 1) % THEME_IDS.length];
          model.setAppearance({ ...appearance, themeId: next });
          model.setNotice(t("composer.theme_set", { theme: themeName(next) }));
          return true;
        }
        if (arg === "dark" || arg === "light" || arg === "auto" || arg === "system") {
          const scheme = arg === "auto" || arg === "system" ? "system" : arg;
          model.setAppearance({ ...appearance, scheme });
          model.setNotice(t("composer.scheme_set", { scheme }));
          return true;
        }
        if ((THEME_IDS as string[]).includes(arg)) {
          const themeId = normalizeThemeId(arg);
          model.setAppearance({ ...appearance, themeId });
          model.setNotice(t("composer.theme_set", { theme: themeName(themeId) }));
          return true;
        }
        model.setNotice(t("composer.theme_usage"));
        return true;
      }
      case "/thinking":
      case "/vim":
      case "/mouse":
        model.setNotice(t("composer.command_unsupported", { command: resolved }));
        return true;
      case "/quit":
        model.confirm({
          title: t("composer.quit_title"),
          body: t("composer.quit_body"),
          confirmLabel: t("composer.quit_confirm"),
          danger: true,
          onConfirm: () => {
            model.client.shutdown?.();
          },
        });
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

  const replaceSlashToken = (name: string) => {
    const completion = commandCompletion();
    const text = model.draft();
    if (!completion) {
      model.draft.set(`/${name} `);
      popupSuppressed.set(null);
      focus();
      return;
    }
    const rest = text.slice(completion.start + completion.query.length + 1);
    const prefix = text.slice(0, completion.start);
    const tail = rest.trimStart();
    model.draft.set(`${prefix}/${name}${tail ? ` ${tail}` : " "}`);
    popupSuppressed.set(null);
    focus();
  };

  const choosePopup = (index: number, viaTab: boolean) => {
    const kind = popupKind();
    if (kind === "command") {
      const item = commandItems()[Math.max(0, Math.min(index, commandItems().length - 1))];
      if (!item) {
        return;
      }
      const completion = commandCompletion();
      const atStart = completion?.atStart ?? true;
      if (item.builtin) {
        if (atStart) {
          popupSuppressed.set(null);
          executeBuiltin(item.name, "");
          focus();
        } else {
          replaceSlashToken(item.name.slice(1));
        }
        return;
      }
      if (item.command) {
        replaceSlashToken(item.command.name);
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
    const literal = /^\s/.test(value);
    const trimmed = value.trim();
    if (!literal && trimmed.startsWith("!")) {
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
    if (!literal && trimmed.startsWith("/")) {
      const match = /^\/([^\s]+)(?:\s+([\s\S]*))?$/.exec(trimmed);
      if (match && !match[1].includes("/")) {
        const token = `/${match[1].toLowerCase()}`;
        const resolved = resolveBuiltinAlias(token);
        const args = (match[2] ?? "").trim();
        if (isBuiltinCommand(token)) {
          executeBuiltin(resolved, args);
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
        const candidates = [
          ...BUILTIN_COMMANDS.map((command) => command.name),
          ...commands().map((command) => `/${command.name}`),
        ];
        const near = candidates.find(
          (candidate) =>
            candidate.slice(1, 3) === token.slice(1, 3) &&
            candidate.toLowerCase() !== token,
        );
        model.toast(
          near
            ? t("composer.unknown_command_hint", { command: token, hint: near })
            : t("composer.unknown_command", { command: token }),
        );
        model.draft.set(value);
        return;
      }
    }
    if (!trimmed && model.attachments().length === 0) {
      return;
    }
    const now = Date.now();
    if (now - lastSendAt < 250) {
      return;
    }
    lastSendAt = now;
    if (snapshot().running) {
      model.sendMode("steer");
    } else {
      model.send();
    }
  };

  const handleDrop = async (event: {
    uris: string[];
    files: { file: File | null; name: string; type: string; size: number; status: string }[];
    shiftKey?: boolean;
    modifiers?: { shift?: boolean };
  }) => {
    const paths: string[] = fileUrisToPaths(event.uris ?? []);
    const asPaths = event.shiftKey === true || event.modifiers?.shift === true || shiftHeld();
    if (asPaths) {
      if (paths.length > 0) {
        const quoted = paths
          .map((path) => (/\s/.test(path) ? JSON.stringify(path) : path))
          .join(" ");
        const current = model.draft();
        const before = current.length > 0 && !/\s$/.test(current) ? " " : "";
        model.draft.set(`${current}${before}${quoted} `);
        focus();
      }
      return;
    }
    for (const item of event.files ?? []) {
      const file = item.file;
      if (!file || item.size > MAX_STAGE_BYTES) {
        model.toast(
          t("composer.attachment_too_large", { name: item.name }),
          undefined,
          "danger",
        );
        continue;
      }
      try {
        const bytes = new Uint8Array(await file.arrayBuffer());
        const staged = stageAttachmentBytes(
          model.client,
          item.name || file.name || "file",
          bytes,
          item.type || file.type || "",
          "file",
        );
        if (!staged.ok || !staged.path) {
          model.toast(
            staged.error === "attachment_too_large"
              ? t("composer.attachment_too_large", { name: item.name })
              : localizeHostMessage(
                  staged.error ?? "",
                  t("composer.attachment_read_failed", { name: item.name }),
                ),
            undefined,
            "danger",
          );
          continue;
        }
        paths.push(staged.path);
      } catch {
        model.toast(
          t("composer.attachment_read_failed", { name: item.name }),
          undefined,
          "danger",
        );
      }
    }
    if (paths.length > 0) {
      await model.attachPaths(paths);
    }
  };

  const handlePaste = async (event: {
    text?: string | null;
    files?: File[] | null;
    tooLarge?: { name: string; type?: string | null; size?: number }[] | null;
    uris?: string[] | null;
  }) => {
    const files = event.files ?? [];
    const uris = event.uris ?? [];
    const tooLarge = event.tooLarge ?? [];
    for (const item of tooLarge) {
      model.toast(
        t("composer.attachment_too_large", { name: item.name }),
        undefined,
        "danger",
      );
    }
    const paths: string[] = fileUrisToPaths(uris);
    for (const file of files) {
      const staged = await stageClipboardFile(model, file);
      if (staged) {
        paths.push(staged);
      }
    }
    if (paths.length > 0) {
      await model.attachPaths(paths);
    }
    if (files.length === 0 && uris.length === 0 && tooLarge.length === 0) {
      if (!(event.text ?? "").trim()) {
        await attachClipboardImage(model, platform.idiom !== "terminal");
      }
    }
  };

  const hint = () => {
    if (snapshot().cancelling) {
      return t("composer.hint_stopping");
    }
    if (shellMode()) {
      return t("composer.hint_shell_mode");
    }
    if (snapshot().running) {
      if (model.draft().trim().length > 0 || model.attachments().length > 0) {
        return t("composer.hint_running_with_draft", { mod });
      }
      return t("composer.hint_running_idle", { mod });
    }
    if (snapshot().shellRunning) {
      return t("composer.hint_shell_running");
    }
    return mod === "⌘"
      ? t("composer.hint_send_mac")
      : t("composer.hint_send_other");
  };
  const placeholder = () => {
    if (waiting()) {
      return t("composer.placeholder_waiting");
    }
    if (shellMode()) {
      return t("composer.placeholder_shell");
    }
    return t("composer.placeholder_default");
  };

  const attachmentsHeader = () => {
    const list = model.attachments();
    if (list.length === 0 && !dragActive()) {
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
        class="flex w-full min-w-0 flex-row flex-wrap items-center gap-1.5 pb-0.5"
      >
        <If when={dragActive()}>
          <View
            testID="composer-drop-hint"
            class="flex min-w-0 flex-1 items-center justify-center border border-dashed border-primary bg-card px-2 py-1.5"
          >
            <Text class="min-w-0 truncate font-mono text-[11px] font-bold text-foreground">
              {t("composer.drop_hint")}
            </Text>
          </View>
        </If>
        {list.map((attachment, index) => {
          const dataUrl =
            attachment.kind === "image" ? attachment.image?.dataUrl ?? null : null;
          if (platform.idiom === "terminal") {
            return (
              <ComposerTerminalChip
                model={model}
                attachment={attachment}
                dataUrl={dataUrl}
                index={index}
                previewItems={previewItems}
              />
            );
          }
          if (attachment.kind === "image" && dataUrl) {
            return (
              <ComposerImageTile
                model={model}
                attachment={attachment}
                dataUrl={dataUrl}
                index={index}
                previewItems={previewItems}
              />
            );
          }
          return (
            <ComposerFileChip
              model={model}
              attachment={attachment}
              index={index}
            />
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
                ? t("composer.queue_waiting_shell_no_share")
                : t("composer.queue_waiting_shell_share")
              : entry.attachments.length > 0
                ? entry.attachments.length === 1
                  ? t("composer.queue_waiting_attachments_one", {
                      count: entry.attachments.length,
                    })
                  : t("composer.queue_waiting_attachments_many", {
                      count: entry.attachments.length,
                    })
                : t("composer.queue_waiting");
          return (
            <View class="flex w-full min-w-0 flex-row items-start gap-2 border border-border bg-background px-2 py-1.5">
              <View class="flex min-w-0 flex-1 flex-col gap-0.5">
                <Text class="font-mono text-[11px] font-bold text-muted-foreground">
                  {heading}
                </Text>
                <Text class="min-w-0 font-mono text-xs text-foreground">
                  {expanded || !long
                    ? entry.text || t("composer.queue_attachments_only")
                    : `${entry.text.slice(0, 160)}…`}
                </Text>
                <If when={entry.attachments.length > 0}>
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
                  label={
                    expanded
                      ? t("composer.hide_full_message")
                      : t("composer.show_full_message")
                  }
                  variant="ghost"
                  size="xs"
                  onPress={() => toggle(entry.id)}
                />
              </If>
              <Button
                label={t("composer.take_back")}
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
            {commandMode ? t("composer.commands_heading") : t("composer.files_heading")}
          </Text>
          <Scroll class="max-h-[220px] w-full min-w-0">
            <View
          role="listbox"
          accessibilityLabel={t("composer.model_list_accessibility")}
          class="flex w-full min-w-0 flex-col"
        >
              {items.length === 0
                ? (
                    <Text class="px-2 py-1.5 font-mono text-xs text-muted-foreground">
                      {t("composer.no_files_match")}
                    </Text>
                  )
                : commandMode
                  ? commandItems().map((item, index) => (
                      <View
                        role="button"
                        focusable
                        accessibilityLabel={t("composer.command_accessibility", {
                          name: item.name,
                        })}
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
                        accessibilityLabel={t("composer.use_file_accessibility", {
                          path,
                        })}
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
      onKeyDown={(event) => {
        shiftHeld.set(event.modifiers.shift);
      }}
      onKeyUp={(event) => {
        shiftHeld.set(event.key === "Shift" ? false : event.modifiers.shift);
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
          submitLabel={
            snapshot().running ? t("composer.steer") : t("composer.send")
          }
          stopLabel={
            snapshot().cancelling
              ? t("composer.hint_stopping")
              : t("composer.stop")
          }
          hint=""
          running={stopRunning()}
          cancelling={snapshot().cancelling}
          disabled={waiting()}
          accessibilityLabel={t("composer.message_accessibility")}
          pasteMaxSize={MAX_STAGE_BYTES}
          allowEmptySubmit={model.attachments().length > 0}
          onPaste={(event) => {
            void handlePaste(event);
          }}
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
                {waiting() ? t("composer.answer_to_continue") : hint()}
              </Text>
              <If when={snapshot().contextWindow !== null && snapshot().contextWindow !== undefined}>
                <Text class="shrink-0 font-mono text-[11px] text-muted-foreground">
                  {platform.idiom === "terminal" && model.drawer() !== null
                    ? `${formatTokens(snapshot().contextTokens).replace(/\.0([KM])$/, "$1")}/${formatTokens(snapshot().contextWindow ?? 0).replace(/\.0([KM])$/, "$1")}`
                    : t("composer.context_usage", {
                        used: formatTokens(snapshot().contextTokens),
                        total: formatTokens(snapshot().contextWindow ?? 0),
                      })}
                </Text>
              </If>
            </View>
          }
          onChange={(event) => {
            const before = model.draft();
            const next = event.value;
            if (before.length === 0 && next === "?" && !busyModal() && !popupOpen()) {
              model.openHelp();
              model.draft.set(next);
              setTimeout(() => model.draft.set(""), 0);
              return;
            }
            model.draft.set(next);
            const sid = snapshot().activeId;
            const turn = lastTurn();
            const key = suggestionKeyFor(sid, turn);
            if (key && before.trim().length === 0 && next.trim().length > 0) {
              const suggestion = model.suggestion();
              const matches =
                !!suggestion &&
                suggestion.sessionId === sid &&
                suggestion.turn === turn;
              const accepted =
                matches &&
                suggestion?.status === "ready" &&
                next.trim() === (suggestion.text ?? "").trim();
              if (!accepted) {
                if (
                  matches &&
                  (suggestion?.status === "pending" || suggestion?.status === "ready")
                ) {
                  model.cancelSuggestion(turn, sid);
                }
                dismissedKey.set(key);
              }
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
