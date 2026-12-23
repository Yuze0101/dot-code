import {
  cleanup,
  effect,
  keymap,
  platform,
  Scroll,
  signal,
  Text,
  View,
  windowSize,
} from "nsh";
import { t, type TranslationKey } from "nsh/i18n";
import {
  Input,
  NativeSelect,
  PixelIcon,
  Popover,
  PopoverContent,
  PopoverTrigger,
  Spinner,
} from "nsh-glyph";
import type { AppModel } from "./app-model";
import { localizeHostMessage } from "./host-messages";
import {
  modelFavorites,
  toggleModelFavorite,
} from "./model-favorites";
import { REASONING_EFFORT_ORDER, effortLabel } from "./reasoning";
import {
  Divider,
  IconButton,
  MenuHeading,
  MenuPanel,
  MenuRow,
} from "./ui-kit";
import { formatTokens, parseJson } from "./workspace-state";
import type { ProfileInfo, Snapshot } from "./workspace-types";

const ADVANCED_EFFORTS: Record<string, true> = { max: true, ultra: true };

const EFFORT_DESCRIPTION_KEYS: Record<string, TranslationKey> = {
  auto: "composer.effort_desc.auto",
  default: "composer.effort_desc.auto",
  none: "composer.effort_desc.none",
  minimal: "composer.effort_desc.minimal",
  low: "composer.effort_desc.low",
  medium: "composer.effort_desc.medium",
  high: "composer.effort_desc.high",
  xhigh: "composer.effort_desc.xhigh",
  max: "composer.effort_desc.max",
  ultra: "composer.effort_desc.ultra",
};

type PickerView = "model" | "reasoning" | "advanced";

interface ModelRow {
  connection: string;
  model: string;
  custom?: boolean;
  source: string;
}

interface StagedModel {
  connection: string;
  model: string;
}

interface ReasoningRow {
  key: string;
  kind: "default" | "level" | "more";
  effort: string | null;
  label: string;
  description: string;
  current: boolean;
  defaultTag: boolean;
}

interface AdvancedRow {
  key: string;
  effort: string;
  label: string;
  description: string;
  current: boolean;
}

type Revealable = {
  measure?: () => Promise<unknown | null>;
  reveal?: (options?: {
    vertical?: "start" | "center" | "end" | "nearest";
    animated?: boolean;
  }) => void;
};

interface ApplyResult {
  ok: boolean;
  error?: string;
  pending?: boolean;
  message?: string;
  model?: string;
  connection?: string;
  reasoningEffort?: string | null;
  previousEffort?: string | null;
  previousModel?: string | null;
  previousConnection?: string | null;
  clamped?: boolean;
}

export function modelLabel(id: string): string {
  const value = String(id || "").trim();
  return value || t("composer.model_unknown");
}

export function currentConnection(snapshot: Snapshot): string {
  return (
    snapshot.connection ||
    snapshot.profiles.find((profile) => profile.default)?.name ||
    snapshot.profiles[0]?.name ||
    ""
  );
}

function effortDescription(level: string | null): string {
  const key = EFFORT_DESCRIPTION_KEYS[level ?? "auto"];
  return key ? t(key) : t("composer.effort_desc.generic");
}

function sortEfforts(levels: string[]): string[] {
  const rank = (level: string) => {
    const index = REASONING_EFFORT_ORDER.indexOf(
      level as (typeof REASONING_EFFORT_ORDER)[number],
    );
    return index >= 0 ? index : REASONING_EFFORT_ORDER.length;
  };
  return levels
    .map((level, index) => ({ level, index, rank: rank(level) }))
    .sort((left, right) => left.rank - right.rank || left.index - right.index)
    .map((item) => item.level);
}

function splitEfforts(supported: string[]): {
  ordinary: string[];
  advanced: string[];
} {
  return {
    ordinary: sortEfforts(
      supported.filter((level) => ADVANCED_EFFORTS[level] !== true),
    ),
    advanced: sortEfforts(
      supported.filter((level) => ADVANCED_EFFORTS[level] === true),
    ),
  };
}

function rowKey(row: ModelRow): string {
  return `${row.connection}:${row.custom ? "custom:" : "model:"}${row.model}`;
}

function clampIndex(index: number, count: number): number {
  if (count <= 0) {
    return 0;
  }
  return Math.max(0, Math.min(index, count - 1));
}

export function ModelChip(props: { model: AppModel }) {
  const model = props.model;
  const open = signal(false);
  const view = signal<PickerView>("model");
  const pickedConnection = signal("");
  const query = signal("");
  const handledPanel = signal(0);
  const highlight = signal(0);
  const highlightTouched = signal(false);
  const reasoningHighlight = signal(0);
  const advancedHighlight = signal(0);
  const staged = signal<StagedModel | null>(null);
  const pickerError = signal("");
  const optionRefs: Record<string, Revealable> = {};
  let suppressPopoverClose = false;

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
  const errorFor = (name: string) => catalogFor(name)?.error ?? null;
  const favoriteIds = (name: string) => modelFavorites(name);
  const isFavorite = (name: string, modelId: string) =>
    modelFavorites(name).includes(modelId);

  const toggleFavoriteFor = (name: string, modelId: string) => {
    const previousRow = selectedRow();
    const previousKey = previousRow ? rowKey(previousRow) : null;
    toggleModelFavorite(name, modelId);
    if (previousKey !== null) {
      const index = orderedRows().findIndex((row) => rowKey(row) === previousKey);
      if (index >= 0) {
        highlight.set(index);
      }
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
    const selected = connection();
    if (!snapshot().activeId) {
      const first = list.find((item) => item.name === selected);
      return first ? [first, ...list.filter((item) => item !== first)] : list;
    }
    const current = list.find((item) => item.name === selected);
    return current ? [current] : [];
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
      ? [connection()]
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

  const rows = (): ModelRow[] => {
    const current = snapshot();
    const q = query().trim().toLowerCase();
    if (q) {
      const list: ModelRow[] = [];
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
              (row) =>
                !row.custom &&
                row.connection === profile.name &&
                row.model === id,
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
        const target = current.activeId
          ? connection()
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
      ...ids
        .filter((id) => favorites.includes(id))
        .map((id) => ({
          connection: name,
          model: id,
          source: sourceFor(name, id),
        })),
      ...ids
        .filter((id) => !favorites.includes(id))
        .map((id) => ({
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
      rows: ModelRow[];
    }[] = [];
    if (favoriteRows.length > 0) {
      result.push({
        heading: t("composer.favorites_heading"),
        rows: favoriteRows,
      });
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
  const selectedIndex = () => clampIndex(highlight(), orderedRows().length);
  const selectedRow = (): ModelRow | null =>
    orderedRows()[selectedIndex()] ?? null;

  const effectiveEffort = (): string | null => {
    const current = snapshot();
    if (current.reasoningEffort !== null) {
      return current.reasoningEffort;
    }
    if (!current.activeId) {
      return (
        profileFor(currentConnection(current))?.reasoningEffort ?? null
      );
    }
    return null;
  };

  const isCurrentSelection = (conn: string, modelId: string) => {
    const current = snapshot();
    return (
      modelId === current.model &&
      conn === currentConnection(current)
    );
  };

  const effortsFor = (conn: string, modelId: string): string[] | null => {
    const catalog = catalogFor(conn);
    const entry = catalog?.models.find((item) => item.id === modelId);
    if (entry && Array.isArray(entry.reasoning_efforts)) {
      return entry.reasoning_efforts;
    }
    const current = snapshot();
    if (
      modelId === current.model &&
      conn === currentConnection(current)
    ) {
      return current.reasoningEfforts;
    }
    return null;
  };

  const reasoningRows = (): ReasoningRow[] => {
    const stagedModel = staged();
    if (!stagedModel) {
      return [];
    }
    const supported = effortsFor(stagedModel.connection, stagedModel.model) ?? [];
    const { ordinary, advanced } = splitEfforts(supported);
    const isCurrent = isCurrentSelection(
      stagedModel.connection,
      stagedModel.model,
    );
    const currentEffort = effectiveEffort();
    const result: ReasoningRow[] = [
      {
        key: "default",
        kind: "default",
        effort: null,
        label: effortLabel(null),
        description: effortDescription(null),
        current: isCurrent && currentEffort === null,
        defaultTag: true,
      },
    ];
    for (const level of ordinary) {
      result.push({
        key: `level:${level}`,
        kind: "level",
        effort: level,
        label: effortLabel(level),
        description: effortDescription(level),
        current: isCurrent && currentEffort === level,
        defaultTag: false,
      });
    }
    if (advanced.length > 0) {
      const levels = advanced.map((level) => effortLabel(level)).join(" and ");
      result.push({
        key: "more",
        kind: "more",
        effort: null,
        label: t("composer.picker.more_reasoning"),
        description: t(
          advanced.length > 1
            ? "composer.picker.more_reasoning_desc_many"
            : "composer.picker.more_reasoning_desc_one",
          { levels },
        ),
        current:
          isCurrent &&
          currentEffort !== null &&
          advanced.includes(currentEffort),
        defaultTag: false,
      });
    }
    return result;
  };

  const advancedRows = (): AdvancedRow[] => {
    const stagedModel = staged();
    if (!stagedModel) {
      return [];
    }
    const supported = effortsFor(stagedModel.connection, stagedModel.model) ?? [];
    const { advanced } = splitEfforts(supported);
    const isCurrent = isCurrentSelection(
      stagedModel.connection,
      stagedModel.model,
    );
    const currentEffort = effectiveEffort();
    return advanced.map((level) => ({
      key: `advanced:${level}`,
      effort: level,
      label: effortLabel(level),
      description: effortDescription(level),
      current: isCurrent && currentEffort === level,
    }));
  };

  const reasoningActiveIndex = () =>
    clampIndex(reasoningHighlight(), reasoningRows().length);
  const advancedActiveIndex = () =>
    clampIndex(advancedHighlight(), advancedRows().length);

  const loadFor = (conn: string) => {
    pickedConnection.set(conn);
    highlightTouched.set(false);
    highlight.set(0);
    pickerError.set("");
    if (conn) {
      model.client.loadConnectionModels?.(conn) ?? model.client.loadModels(conn);
    }
  };

  const close = () => {
    open.set(false);
    pickerError.set("");
  };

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

  const resetReasoningHighlight = (conn: string, modelId: string) => {
    const supported = effortsFor(conn, modelId) ?? [];
    const { ordinary, advanced } = splitEfforts(supported);
    const isCurrent = isCurrentSelection(conn, modelId);
    const currentEffort = effectiveEffort();
    let index = 0;
    if (isCurrent && currentEffort !== null) {
      const ordinaryIndex = ordinary.indexOf(currentEffort);
      if (ordinaryIndex >= 0) {
        index = ordinaryIndex + 1;
      } else if (advanced.includes(currentEffort)) {
        index = ordinary.length + 1;
      }
    }
    reasoningHighlight.set(
      clampIndex(index, 1 + ordinary.length + (advanced.length > 0 ? 1 : 0)),
    );
  };

  const openModelView = () => {
    const current = snapshot();
    pickedConnection.set(currentConnection(current));
    query.set("");
    view.set("model");
    staged.set(null);
    pickerError.set("");
    highlightTouched.set(false);
    highlight.set(0);
    loadOpenCatalogs();
    open.set(true);
  };

  const openEffortView = () => {
    const current = snapshot();
    const conn = currentConnection(current);
    const modelId = current.model;
    if (modelId === "NO MODEL" || !conn) {
      model.setNotice(t("composer.choose_connection_and_model_first"));
      if (!hasReadyProfile()) {
        model.openSettings("models");
        return;
      }
      openModelView();
      return;
    }
    const supported = effortsFor(conn, modelId);
    if (supported === null || supported.length === 0) {
      model.setNotice(
        t("composer.model_no_reasoning_levels", {
          model: modelLabel(modelId),
        }),
      );
      openModelView();
      return;
    }
    pickedConnection.set(conn);
    query.set("");
    staged.set({ connection: conn, model: modelId });
    view.set("reasoning");
    pickerError.set("");
    resetReasoningHighlight(conn, modelId);
    loadOpenCatalogs();
    open.set(true);
  };

  effect(() => {
    const request = model.composerPanel();
    if (!request || request.seq === handledPanel()) {
      return;
    }
    handledPanel.set(request.seq);
    if (request.target === "effort") {
      openEffortView();
    } else {
      const current = snapshot();
      if (current.model === "NO MODEL" && !hasReadyProfile()) {
        model.setNotice(t("composer.choose_connection_and_model_first"));
        model.openSettings("models");
        return;
      }
      openModelView();
    }
  });

  effect(() => {
    if (
      !open() ||
      view() !== "model" ||
      highlightTouched()
    ) {
      return;
    }
    const current = snapshot();
    const list = orderedRows();
    if (list.length === 0) {
      if (highlight() !== 0) {
        highlight.set(0);
      }
      return;
    }
    const q = query().trim().toLowerCase();
    let index = 0;
    if (q) {
      const exact = list.findIndex(
        (row) => !row.custom && row.model.toLowerCase() === q,
      );
      index = exact >= 0 ? exact : 0;
    } else {
      const currentIndex = list.findIndex(
        (row) =>
          !row.custom &&
          row.connection === currentConnection(current) &&
          row.model === current.model,
      );
      index = currentIndex >= 0 ? currentIndex : 0;
    }
    if (highlight() !== index) {
      highlight.set(index);
    }
  });

  const activeOptionKey = () => {
    const currentView = view();
    if (currentView === "model") {
      const row = orderedRows()[selectedIndex()];
      return row ? `model:${rowKey(row)}` : "";
    }
    if (currentView === "reasoning") {
      const row = reasoningRows()[reasoningActiveIndex()];
      return row ? `reasoning:${row.key}` : "";
    }
    const row = advancedRows()[advancedActiveIndex()];
    return row ? `advanced:${row.key}` : "";
  };

  effect(() => {
    if (!open()) {
      return;
    }
    const key = activeOptionKey();
    const node = optionRefs[key];
    if (!node) {
      return;
    }
    let cancelled = false;
    const timer = setTimeout(() => {
      if (node.measure) {
        void node.measure().then((bounds) => {
          if (!cancelled && bounds) {
            node.reveal?.({ vertical: "nearest", animated: false });
          }
        });
      } else {
        node.reveal?.({ vertical: "nearest", animated: false });
      }
    }, 0);
    return () => {
      cancelled = true;
      clearTimeout(timer);
    };
  });

  const moveList = (
    target: "model" | "reasoning" | "advanced",
    delta: number,
  ) => {
    if (target === "model") {
      highlightTouched.set(true);
      const count = orderedRows().length;
      if (count === 0) {
        highlight.set(0);
        return;
      }
      highlight.set(
        (((selectedIndex() + delta) % count) + count) % count,
      );
      return;
    }
    if (target === "reasoning") {
      const count = reasoningRows().length;
      if (count === 0) {
        reasoningHighlight.set(0);
        return;
      }
      reasoningHighlight.set(
        (((reasoningActiveIndex() + delta) % count) + count) % count,
      );
      return;
    }
    const count = advancedRows().length;
    if (count === 0) {
      advancedHighlight.set(0);
      return;
    }
    advancedHighlight.set(
      (((advancedActiveIndex() + delta) % count) + count) % count,
    );
  };

  const moveActive = (delta: number) => moveList(view(), delta);

  const edgeActive = (edge: "first" | "last") => {
    const currentView = view();
    if (currentView === "model") {
      highlightTouched.set(true);
      const count = orderedRows().length;
      highlight.set(edge === "first" ? 0 : Math.max(0, count - 1));
      return;
    }
    if (currentView === "reasoning") {
      const count = reasoningRows().length;
      reasoningHighlight.set(
        edge === "first" ? 0 : Math.max(0, count - 1),
      );
      return;
    }
    const count = advancedRows().length;
    advancedHighlight.set(
      edge === "first" ? 0 : Math.max(0, count - 1),
    );
  };

  const enterAdvanced = () => {
    const stagedModel = staged();
    if (!stagedModel) {
      return;
    }
    const advanced = advancedRows();
    if (advanced.length === 0) {
      return;
    }
    const currentIndex = advanced.findIndex((row) => row.current);
    advancedHighlight.set(currentIndex >= 0 ? currentIndex : 0);
    pickerError.set("");
    view.set("advanced");
  };

  const goBack = () => {
    pickerError.set("");
    if (view() === "advanced") {
      view.set("reasoning");
      return;
    }
    if (view() === "reasoning") {
      view.set("model");
      staged.set(null);
      return;
    }
    close();
  };

  const applySelection = (
    conn: string,
    modelId: string,
    effort: string | null,
    clampPrevious: boolean,
  ) => {
    const modelIdTrimmed = modelId.trim();
    if (!conn) {
      pickerError.set(t("composer.choose_connection_first"));
      return;
    }
    if (!modelIdTrimmed) {
      return;
    }
    const before = snapshot();
    const raw = model.client.applyModelEffort(
      conn,
      modelIdTrimmed,
      effort,
      clampPrevious,
    );
    const result = parseJson<ApplyResult>(raw, { ok: false });
    if (!result.ok) {
      const fallback = clampPrevious
        ? t("composer.select_model_failed")
        : t("composer.change_effort_failed");
      const message = localizeHostMessage(result.error, fallback);
      pickerError.set(message);
      return;
    }
    model.refresh();
    const previousEffort =
      "previousEffort" in result
        ? result.previousEffort ?? null
        : before.reasoningEffort;
    const nextEffort =
      "reasoningEffort" in result
        ? result.reasoningEffort ?? null
        : snapshot().reasoningEffort;
    const previousModel = result.previousModel ?? before.model;
    const previousConnection = result.previousConnection ?? before.connection;
    const nextModel = result.model ?? modelIdTrimmed;
    const nextConnection = result.connection ?? conn;
    const modelChanged =
      previousModel !== nextModel || previousConnection !== nextConnection;
    const pending = before.running || result.pending === true;
    const notices: string[] = [];
    if (!before.activeId) {
      notices.push(
        t("composer.model_default_set", {
          model: modelLabel(nextModel),
          connection: profileLabel(nextConnection),
        }),
      );
    } else if (modelChanged) {
      notices.push(
        pending
          ? t("composer.model_for_next_message", {
              model: modelLabel(nextModel),
            })
          : t("composer.model_set", { model: modelLabel(nextModel) }),
      );
    }
    if (!clampPrevious && nextEffort !== previousEffort) {
      notices.push(
        t(pending ? "composer.effort_set_next" : "composer.effort_set", {
          effort: effortLabel(nextEffort),
        }),
      );
    }
    if (previousEffort && nextEffort !== previousEffort) {
      if (result.clamped === true || clampPrevious) {
        notices.push(
          nextEffort
            ? t("composer.effort_clamped", {
                before: effortLabel(previousEffort),
                after: effortLabel(nextEffort),
                model: modelLabel(nextModel),
              })
            : t("composer.effort_cleared_for_model", {
                before: effortLabel(previousEffort),
                model: modelLabel(nextModel),
              }),
        );
      }
    }
    if (notices.length > 0) {
      model.setNotice(notices.join(" · "));
    }
    open.set(false);
    view.set("model");
    staged.set(null);
    pickerError.set("");
  };

  const chooseModelRow = (row: ModelRow) => {
    pickerError.set("");
    const modelId = row.model.trim();
    if (!row.connection) {
      pickerError.set(t("composer.choose_connection_first"));
      return;
    }
    if (!modelId) {
      return;
    }
    const supported = effortsFor(row.connection, modelId);
    if (supported !== null) {
      const { ordinary, advanced } = splitEfforts(supported);
      if (ordinary.length <= 1 && advanced.length === 0) {
        applySelection(row.connection, modelId, null, true);
        return;
      }
      staged.set({ connection: row.connection, model: modelId });
      view.set("reasoning");
      resetReasoningHighlight(row.connection, modelId);
      return;
    }
    applySelection(row.connection, modelId, null, true);
  };

  const chooseModelAtIndex = (row: ModelRow, index: number) => {
    highlightTouched.set(true);
    highlight.set(index);
    chooseModelRow(row);
  };

  const chooseHighlighted = () => {
    const row = selectedRow();
    if (row) {
      chooseModelAtIndex(row, selectedIndex());
      return;
    }
    if (query().trim().length > 0) {
      chooseModelRow({
        connection: connection(),
        model: query().trim(),
        custom: true,
        source: "",
      });
    }
  };

  const applyReasoningRow = (row: ReasoningRow, index: number) => {
    const stagedModel = staged();
    if (!stagedModel) {
      return;
    }
    reasoningHighlight.set(index);
    if (row.kind === "more") {
      enterAdvanced();
      return;
    }
    applySelection(
      stagedModel.connection,
      stagedModel.model,
      row.effort,
      false,
    );
  };

  const applyAdvancedRow = (row: AdvancedRow, index: number) => {
    const stagedModel = staged();
    if (!stagedModel) {
      return;
    }
    advancedHighlight.set(index);
    applySelection(
      stagedModel.connection,
      stagedModel.model,
      row.effort,
      false,
    );
  };

  const chooseActive = () => {
    const currentView = view();
    if (currentView === "model") {
      chooseHighlighted();
      return;
    }
    if (currentView === "reasoning") {
      const index = reasoningActiveIndex();
      const row = reasoningRows()[index];
      if (row) {
        applyReasoningRow(row, index);
      }
      return;
    }
    const index = advancedActiveIndex();
    const row = advancedRows()[index];
    if (row) {
      applyAdvancedRow(row, index);
    }
  };

  effect(() => {
    if (!open()) {
      return;
    }
    const currentView = view();
    const bindings = [
      keymap.bind(
        "escape",
        () => {
          suppressPopoverClose = true;
          setTimeout(() => {
            suppressPopoverClose = false;
          }, 50);
          goBack();
        },
        { when: "always", overFocused: true },
      ),
      keymap.bind(
        "down",
        () => moveActive(1),
        { when: "always", overFocused: true },
      ),
      keymap.bind(
        "up",
        () => moveActive(-1),
        { when: "always", overFocused: true },
      ),
      keymap.bind(
        "home",
        () => edgeActive("first"),
        { when: "always", overFocused: true },
      ),
      keymap.bind(
        "end",
        () => edgeActive("last"),
        { when: "always", overFocused: true },
      ),
      keymap.bind(
        "mod+d",
        () => {
          if (view() !== "model") {
            return;
          }
          const row = selectedRow();
          if (row && !row.custom) {
            toggleFavoriteFor(row.connection, row.model);
          }
        },
        { when: "always", overFocused: true },
      ),
    ];
    if (currentView !== "model") {
      bindings.push(
        keymap.bind(
          "enter",
          () => chooseActive(),
          { when: "always", overFocused: true },
        ),
      );
    }
    cleanup(() => {
      for (const unbind of bindings) {
        unbind();
      }
    });
  });

  const modelText = () => {
    const current = snapshot().model;
    return current === "NO MODEL" ? t("composer.no_model") : modelLabel(current);
  };

  const hasReadyProfile = () =>
    snapshot().profiles.some((profile) => profile.credentialReady);

  const effortHint = () => {
    const effort = effectiveEffort();
    return effort ? effortLabel(effort) : "";
  };

  const modelDescription = (conn: string, modelId: string) => {
    const entry = catalogFor(conn)?.models.find((item) => item.id === modelId);
    const parts: string[] = [];
    if (entry?.display_name && entry.display_name !== modelId) {
      parts.push(entry.display_name);
    }
    if (entry?.context_window) {
      parts.push(
        t("composer.model_context_window", {
          tokens: formatTokens(entry.context_window),
        }),
      );
    }
    return parts.join(" · ");
  };

  const hasEffortHeader = () => {
    const current = snapshot();
    if (current.reasoningEfforts.length > 0) {
      return true;
    }
    const catalogs = [
      current.models,
      ...Object.values(current.modelCatalogs),
    ];
    return catalogs.some((catalog) =>
      catalog.models.some(
        (item) => (item.reasoning_efforts?.length ?? 0) > 0,
      ),
    );
  };

  const listHeightClass = () => {
    const height = windowSize().height;
    if (platform.idiom === "terminal") {
      return height < 480 ? "max-h-[112px]" : "max-h-[180px]";
    }
    return height < 680 ? "max-h-[180px]" : "max-h-[280px]";
  };

  const footerHint = () => {
    const currentView = view();
    if (currentView === "model") {
      return t("composer.picker.footer_model");
    }
    if (currentView === "reasoning" && reasoningActiveIndex() === 0) {
      return t("composer.picker.footer_default");
    }
    return t("composer.picker.footer_apply");
  };

  const renderError = () => (
    <If when={pickerError().length > 0}>
      <View role="alert" class="px-2.5 py-1.5">
        <Text class="font-mono text-[11px] text-destructive">
          {pickerError()}
        </Text>
      </View>
    </If>
  );

  function ModelView() {
    return (
      <View
        testID="model-picker-view-model"
        class="flex w-full min-w-0 flex-col"
      >
        <View class="flex w-full min-w-0 flex-row items-center gap-2 px-2.5 pt-2">
          <Text
            testID="model-picker-title"
            class="min-w-0 flex-1 truncate font-mono text-xs font-bold text-foreground"
          >
            {hasEffortHeader()
              ? t("composer.picker.model_title_effort")
              : t("composer.picker.model_title")}
          </Text>
          <Text class="shrink-0 font-mono text-[10px] text-muted-foreground">
            {snapshot().activeId
              ? t("composer.picker.session_scope")
              : t("composer.picker.default_scope")}
          </Text>
        </View>
        <View class="flex w-full min-w-0 flex-col gap-2 p-2">
          <If when={profiles().length > 1}>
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
              const key =
                event.key.length > 1 ? event.key.toLowerCase() : event.key;
              if (key === "down" || key === "arrowdown") {
                moveActive(1);
              } else if (key === "up" || key === "arrowup") {
                moveActive(-1);
              } else if (key === "home") {
                edgeActive("first");
              } else if (key === "end") {
                edgeActive("last");
              } else if (key === "enter") {
                chooseActive();
              } else if (key === "escape") {
                goBack();
              }
            }}
            onChange={(event) => {
              query.set(event.value);
              highlightTouched.set(false);
              highlight.set(0);
            }}
          />
        </View>
        <Scroll class={`${listHeightClass()} w-full min-w-0`}>
          <View
            role="listbox"
            accessibilityLabel={t("composer.model_list_accessibility")}
            class="flex w-full min-w-0 flex-col"
          >
            <If when={loadingFor(connection())}>
              <View class="flex flex-row items-center gap-2 px-2.5 py-2">
                <Spinner
                  variant="matrix"
                  size="sm"
                  accessibilityLabel={t(
                    "composer.loading_models_accessibility",
                  )}
                />
                <Text class="font-mono text-xs text-muted-foreground">
                  {t("composer.loading_models")}
                </Text>
              </View>
            </If>
            <If
              when={
                !loadingFor(connection()) &&
                (errorFor(connection()) ?? "").length > 0
              }
            >
              <Text class="px-2.5 py-2 font-mono text-[11px] text-destructive">
                {localizeHostMessage(
                  errorFor(connection()),
                  errorFor(connection()) ?? "",
                )}
              </Text>
            </If>
            {(() => {
              let index = 0;
              return sections().map((section) => (
              <View class="flex w-full min-w-0 flex-col">
                <If when={section.heading !== null}>
                  <MenuHeading text={section.heading ?? ""} />
                </If>
                {section.rows.map((row) => {
                  const rowIndex = index++;
                  const selected = isCurrentSelection(
                    row.connection,
                    row.model,
                  ) && !row.custom;
                  const highlighted = rowIndex === selectedIndex();
                  const key = rowKey(row);
                  const description = row.custom
                    ? ""
                    : modelDescription(row.connection, row.model);
                  const source = row.source;
                  return (
                    <View class="flex w-full min-w-0 flex-row items-center gap-1">
                      <View
                        ref={(node) => {
                          if (node) {
                            optionRefs[`model:${key}`] = node as Revealable;
                          } else {
                            delete optionRefs[`model:${key}`];
                          }
                        }}
                        role="option"
                        focusable
                        accessibilityLabel={
                          row.custom
                            ? t("composer.use_query_label", { query: row.model })
                            : t("composer.use_model_accessibility", {
                                model: row.model,
                              })
                        }
                        accessibilityState={{
                          selected: highlighted,
                          current: selected,
                        }}
                        onPress={() => chooseModelAtIndex(row, rowIndex)}
                        class={`flex min-w-0 flex-1 cursor-pointer flex-row items-center gap-2 px-2.5 py-1.5 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring ${
                          highlighted ? "bg-secondary" : "hover:bg-secondary"
                        }`}
                      >
                        <View class="flex min-w-0 flex-1 flex-col">
                          <Text class="min-w-0 truncate font-mono text-xs text-foreground">
                            {row.custom
                              ? t("composer.use_query_label", {
                                  query: row.model,
                                })
                              : modelLabel(row.model)}
                          </Text>
                          <If when={description.length > 0}>
                            <Text class="min-w-0 truncate font-mono text-[10px] text-muted-foreground">
                              {description}
                            </Text>
                          </If>
                        </View>
                        <If when={source.length > 0}>
                          <Text class="max-w-[100px] shrink-0 truncate font-mono text-[10px] text-muted-foreground">
                            {source}
                          </Text>
                        </If>
                        <If when={selected}>
                          <Text class="shrink-0 font-mono text-[10px] text-muted-foreground">
                            {t("composer.picker.current_tag")}
                          </Text>
                          <PixelIcon name="check" size="xs" tone="primary" />
                        </If>
                      </View>
                      <If when={!row.custom}>
                        <IconButton
                          icon="star"
                          glyph={
                            isFavorite(row.connection, row.model) ? "★" : "☆"
                          }
                          terminalGlyph={
                            isFavorite(row.connection, row.model) ? "★" : "☆"
                          }
                          active={isFavorite(row.connection, row.model)}
                          label={
                            isFavorite(row.connection, row.model)
                              ? t("composer.remove_favorite_label", {
                                  model: row.model,
                                })
                              : t("composer.add_favorite_label", {
                                  model: row.model,
                                })
                          }
                          onPress={() =>
                            toggleFavoriteFor(row.connection, row.model)
                          }
                        />
                      </If>
                    </View>
                  );
                })}
              </View>
            ))})()}
            <If
              when={
                !loadingFor(connection()) &&
                orderedRows().length === 0 &&
                query().trim().length === 0
              }
            >
              <Text class="px-2.5 py-2 font-mono text-[11px] text-muted-foreground">
                {t("composer.connection_no_models")}
              </Text>
            </If>
          </View>
        </Scroll>
        {renderError()}
        <View class="flex w-full min-w-0 flex-row items-center justify-between gap-2 px-2.5 pb-1.5">
          <Text class="min-w-0 truncate font-mono text-[10px] text-muted-foreground">
            {footerHint()}
          </Text>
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
      </View>
    );
  }

  function ReasoningView() {
    const stagedModel = () => staged();
    const isCurrent = () => {
      const currentStaged = stagedModel();
      return currentStaged
        ? isCurrentSelection(currentStaged.connection, currentStaged.model)
        : false;
    };
    const unsupported = () => {
      const currentStaged = stagedModel();
      const effort = effectiveEffort();
      const supported = currentStaged
        ? effortsFor(currentStaged.connection, currentStaged.model) ?? []
        : [];
      return (
        isCurrent() &&
        effort !== null &&
        supported.length > 0 &&
        !supported.includes(effort)
      );
    };
    return (
      <View
        testID="model-picker-view-reasoning"
        class="flex w-full min-w-0 flex-col"
      >
        <View class="flex w-full min-w-0 flex-row items-center gap-1 px-2 pt-2">
          <IconButton
            icon="chevron-left"
            glyph="<"
            terminalGlyph="<"
            label={t("composer.picker.back")}
            onPress={goBack}
          />
          <View class="flex min-w-0 flex-1 flex-col">
            <Text
              testID="model-picker-title"
              class="min-w-0 truncate font-mono text-xs font-bold text-foreground"
            >
              {t("composer.picker.reasoning_title", {
                model: modelLabel(stagedModel()?.model ?? snapshot().model),
              })}
            </Text>
            <If when={stagedModel() !== null && !isCurrent()}>
              <Text class="min-w-0 truncate font-mono text-[10px] text-muted-foreground">
                {t("composer.picker.reasoning_current", {
                  model: modelLabel(snapshot().model),
                })}
              </Text>
            </If>
          </View>
        </View>
        <Scroll class={`${listHeightClass()} w-full min-w-0`}>
          <View
            role="listbox"
            accessibilityLabel={t(
              "composer.picker.reasoning_list_accessibility",
            )}
            class="flex w-full min-w-0 flex-col py-1"
          >
            {reasoningRows().map((row, rowIndex) => {
              const highlighted = rowIndex === reasoningActiveIndex();
              const fullKey = `reasoning:${row.key}`;
              return (
                <View
                  ref={(node) => {
                    if (node) {
                      optionRefs[fullKey] = node as Revealable;
                    } else {
                      delete optionRefs[fullKey];
                    }
                  }}
                  role="option"
                  focusable
                  accessibilityLabel={
                    row.kind === "more"
                      ? t("composer.picker.more_reasoning_accessibility")
                      : row.kind === "default"
                        ? t("composer.picker.default_option_accessibility")
                        : t("composer.picker.option_accessibility", {
                            effort: row.label,
                          })
                  }
                  accessibilityState={{
                    selected: highlighted,
                    current: row.current,
                  }}
                  onPress={() => applyReasoningRow(row, rowIndex)}
                  class={`flex w-full min-w-0 cursor-pointer flex-col gap-0.5 px-2.5 py-1.5 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring ${
                    highlighted ? "bg-secondary" : "hover:bg-secondary"
                  }`}
                >
                  <View class="flex w-full min-w-0 flex-row items-center gap-2">
                    <Text class="min-w-0 flex-1 truncate font-mono text-xs text-foreground">
                      {row.label}
                    </Text>
                    <If when={row.defaultTag}>
                      <Text class="shrink-0 font-mono text-[10px] text-muted-foreground">
                        {t("composer.picker.default_tag")}
                      </Text>
                    </If>
                    <If when={row.current}>
                      <Text class="shrink-0 font-mono text-[10px] text-muted-foreground">
                        {t("composer.picker.current_tag")}
                      </Text>
                    </If>
                    <If when={row.kind === "more"}>
                      <PixelIcon name="chevron-right" size="xs" tone="muted" />
                    </If>
                    <If when={row.kind === "level" && row.current}>
                      <PixelIcon name="check" size="xs" tone="primary" />
                    </If>
                  </View>
                  <Text class="min-w-0 font-mono text-[10px] text-muted-foreground">
                    {row.description}
                  </Text>
                </View>
              );
            })}
          </View>
        </Scroll>
        <If when={unsupported()}>
          <Text class="px-2.5 py-1 font-mono text-[10px] text-destructive">
            {t("composer.effort_unsupported_saved", {
              effort: effortLabel(effectiveEffort()),
              model: modelLabel(stagedModel()?.model ?? snapshot().model),
            })}
          </Text>
        </If>
        {renderError()}
        <View class="flex w-full min-w-0 flex-row items-center px-2.5 py-1.5">
          <Text class="min-w-0 truncate font-mono text-[10px] text-muted-foreground">
            {footerHint()}
          </Text>
        </View>
      </View>
    );
  }

  function AdvancedView() {
    return (
      <View
        testID="model-picker-view-advanced"
        class="flex w-full min-w-0 flex-col"
      >
        <View class="flex w-full min-w-0 flex-row items-center gap-1 px-2 pt-2">
          <IconButton
            icon="chevron-left"
            glyph="<"
            terminalGlyph="<"
            label={t("composer.picker.back")}
            onPress={goBack}
          />
          <Text
            testID="model-picker-title"
            class="min-w-0 flex-1 truncate font-mono text-xs font-bold text-foreground"
          >
            {t("composer.picker.advanced_title")}
          </Text>
        </View>
        <Text class="px-2.5 py-1 font-mono text-[11px] text-destructive">
          {t("composer.picker.advanced_warning")}
        </Text>
        <Scroll class={`${listHeightClass()} w-full min-w-0`}>
          <View
            role="listbox"
            accessibilityLabel={t(
              "composer.picker.advanced_list_accessibility",
            )}
            class="flex w-full min-w-0 flex-col py-1"
          >
            {advancedRows().map((row, rowIndex) => {
              const highlighted = rowIndex === advancedActiveIndex();
              const fullKey = `advanced:${row.key}`;
              return (
                <View
                  ref={(node) => {
                    if (node) {
                      optionRefs[fullKey] = node as Revealable;
                    } else {
                      delete optionRefs[fullKey];
                    }
                  }}
                  role="option"
                  focusable
                  accessibilityLabel={t(
                    "composer.picker.option_accessibility",
                    { effort: row.label },
                  )}
                  accessibilityState={{
                    selected: highlighted,
                    current: row.current,
                  }}
                  onPress={() => applyAdvancedRow(row, rowIndex)}
                  class={`flex w-full min-w-0 cursor-pointer flex-col gap-0.5 px-2.5 py-1.5 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring ${
                    highlighted ? "bg-secondary" : "hover:bg-secondary"
                  }`}
                >
                  <View class="flex w-full min-w-0 flex-row items-center gap-2">
                    <Text class="min-w-0 flex-1 truncate font-mono text-xs text-foreground">
                      {row.label}
                    </Text>
                    <If when={row.current}>
                      <Text class="shrink-0 font-mono text-[10px] text-muted-foreground">
                        {t("composer.picker.current_tag")}
                      </Text>
                      <PixelIcon name="check" size="xs" tone="primary" />
                    </If>
                  </View>
                  <Text class="min-w-0 font-mono text-[10px] text-muted-foreground">
                    {row.description}
                  </Text>
                </View>
              );
            })}
          </View>
        </Scroll>
        {renderError()}
        <View class="flex w-full min-w-0 flex-row items-center px-2.5 py-1.5">
          <Text class="min-w-0 truncate font-mono text-[10px] text-muted-foreground">
            {footerHint()}
          </Text>
        </View>
      </View>
    );
  }

  return (
    <Popover
      placement="top"
      align="end"
      open={open()}
      onOpenChange={({ open: next }) => {
        if (next) {
          openModelView();
          return;
        }
        if (suppressPopoverClose) {
          suppressPopoverClose = false;
          return;
        }
        if (view() !== "model") { goBack();
          return;
        }
        close();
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
          snapshot().model === "NO MODEL"
            ? "border-border"
            : "border-border hover:border-primary"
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
            <Text class="shrink-0 font-mono text-[11px] text-muted-foreground">
              ▾
            </Text>
          </If>
          <If when={platform.idiom !== "terminal"}>
            <PixelIcon name="chevron-down" size="xs" tone="muted" />
          </If>
        </View>
      </PopoverTrigger>
      <PopoverContent
        contentClass={
          platform.idiom === "terminal" ? "w-[352px] p-0" : "w-[380px] p-0"
        }
      >
        <MenuPanel class="w-full min-w-0">
          <If when={view() === "model"}>
            <ModelView />
          </If>
          <If when={view() === "reasoning"}>
            <ReasoningView />
          </If>
          <If when={view() === "advanced"}>
            <AdvancedView />
          </If>
        </MenuPanel>
      </PopoverContent>
    </Popover>
  );
}
