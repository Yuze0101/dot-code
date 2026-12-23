import { effect, signal, Text, View } from "nsh";
import { t } from "nsh/i18n";
import { Badge, Button, Input, ListPicker, NoticeBanner } from "nsh-glyph";
import { read, type Readable } from "./shared";

export interface ProjectPickerProject {
  cwd: string;
  name: string;
  root?: string;
  branch?: string;
  trusted: boolean;
  exists: boolean;
  recent?: boolean;
  modifiedCount?: number;
}

export interface ProjectInspection {
  cwd: string;
  root: string;
  exists: boolean;
  branch: string;
  trusted: boolean;
  isGit?: boolean;
}

export interface ProjectPickerProps {
  projects: Readable<ProjectPickerProject[]>;
  recentDirs?: Readable<string[]>;
  currentCwd?: Readable<string | null>;
  query?: Readable<string | null>;
  inspecting?: Readable<boolean>;
  inspection?: Readable<ProjectInspection | null>;
  error?: Readable<string | null>;
  placeholder?: string;
  debounceMs?: number;
  onQueryChange?: (query: string) => void;
  onInspect?: (path: string) => void;
  onChooseFolder?: () => void;
  onSelect?: (project: ProjectPickerProject) => void;
  onAdd?: (path: string) => void;
  onTrust?: (project: ProjectPickerProject) => void;
}

export function ProjectPicker(props: ProjectPickerProps) {
  const localQuery = signal("");
  const query = () => read(props.query ?? null) ?? localQuery();
  const projects = () => read(props.projects);
  const recentDirs = () => read(props.recentDirs ?? []);
  const currentCwd = () => read(props.currentCwd ?? null);
  const inspection = () => read(props.inspection ?? null);
  const inspecting = () => read(props.inspecting ?? false);
  const error = () => read(props.error ?? null);

  const setQuery = (value: string) => {
    localQuery.set(value);
    props.onQueryChange?.(value);
  };

  let lastInspected = "";
  effect(() => {
    const value = query().trim();
    if (!props.onInspect || value === "" || value === lastInspected) {
      return;
    }
    lastInspected = value;
    const timer = setTimeout(() => props.onInspect?.(value), props.debounceMs ?? 250);
    return () => clearTimeout(timer);
  });

  const recentProjects = () => {
    const list = projects();
    const recent = recentDirs();
    const ordered = recent
      .map((cwd) => list.find((project) => project.cwd === cwd))
      .filter((project): project is ProjectPickerProject => project !== undefined);
    for (const project of list) {
      if (!ordered.some((existing) => existing.cwd === project.cwd)) {
        ordered.push(project);
      }
    }
    return ordered;
  };

  const pickerItems = () =>
    recentProjects().map((project) => ({
      id: project.cwd,
      label: project.name || project.cwd,
      description: project.cwd,
      meta: project.branch
        ? t("components.project_picker.item.meta.git", { branch: project.branch })
        : project.exists
          ? t("components.project_picker.item.meta.not_git")
          : t("components.project_picker.item.meta.missing"),
      badge:
        project.cwd === currentCwd()
          ? t("components.project_picker.item.badge.current")
          : project.trusted
            ? t("components.project_picker.item.badge.trusted")
            : t("components.project_picker.item.badge.untrusted"),
      disabled: !project.exists,
      disabledReason: project.exists
        ? null
        : t("components.project_picker.item.disabled.missing"),
    }));

  const inspectionLabel = () => {
    const info = inspection();
    if (!info) {
      return "";
    }
    if (!info.exists) {
      return t("components.project_picker.inspection.missing");
    }
    if (info.isGit === false || (!info.branch && info.isGit !== true)) {
      return t("components.project_picker.inspection.non_git");
    }
    return t("components.project_picker.inspection.git", {
      branch: info.branch || t("components.project_picker.inspection.detached"),
    });
  };

  return (
    <View testID="project-picker" class="flex w-full min-w-0 flex-col gap-3">
      <View class="flex w-full min-w-0 flex-col gap-1">
        <Text class="font-mono text-meta font-bold text-muted-foreground">
          {t("components.project_picker.header")}
        </Text>
        <Input
          testID="project-picker-path"
          value={query()}
          placeholder={
            props.placeholder ?? t("components.project_picker.input.placeholder")
          }
          accessibilityLabel={t("components.project_picker.input.accessibility")}
          autoCorrect={false}
          autoCapitalize="none"
          submitBehavior="submit"
          class="w-full min-w-0"
          onChange={(event) => setQuery(event.value)}
          onSubmit={() => {
            const value = query().trim();
            if (value) {
              props.onInspect?.(value);
            }
          }}
        />
        <View class="flex w-full min-w-0 flex-row flex-wrap items-center gap-2">
          <Button
            label={
              inspecting()
                ? t("components.project_picker.action.checking")
                : t("components.project_picker.action.check")
            }
            icon="check"
            variant="outline"
            size="sm"
            loading={inspecting()}
            disabled={query().trim().length === 0}
            accessibilityLabel={t(
              "components.project_picker.action.check_accessibility",
            )}
            onPress={() => props.onInspect?.(query().trim())}
          />
          <If when={props.onChooseFolder !== undefined}>
            <Button
              label={t("components.project_picker.action.choose_folder")}
              variant="outline"
              size="sm"
              icon="folder"
              accessibilityLabel={t(
                "components.project_picker.action.choose_folder_accessibility",
              )}
              onPress={props.onChooseFolder}
            />
          </If>
          <View class="flex-1" />
          <Button
            label={t("components.project_picker.action.add")}
            icon="plus"
            size="sm"
            disabled={!inspection()?.exists || inspecting()}
            accessibilityLabel={t(
              "components.project_picker.action.add_accessibility",
            )}
            onPress={() => {
              const path = inspection()?.cwd || query().trim();
              if (path) {
                props.onAdd?.(path);
              }
            }}
          />
        </View>
      </View>

      <If when={inspection() !== null || error() !== null}>
        <View class="flex w-full min-w-0 flex-col gap-1 border-l-2 border-l-primary bg-card px-3 py-2">
          <If when={inspecting()}>
            <Text class="font-mono text-meta font-bold text-muted-foreground">
              {t("components.project_picker.status.checking")}
            </Text>
          </If>
          <If when={!inspecting() && inspection() !== null}>
            <Text
              testID="project-picker-status"
              class={`font-mono text-meta font-bold ${
                inspection()?.exists === false ? "text-destructive" : "text-foreground"
              }`}
            >
              {inspectionLabel()}
            </Text>
          </If>
          <If when={inspection()?.exists === true}>
            <Text class="truncate font-mono text-meta text-muted-foreground">
              {inspection()?.cwd ?? ""}
            </Text>
            <View class="flex flex-row flex-wrap items-center gap-2 pt-1">
              <Badge
                label={
                  inspection()?.trusted
                    ? t("components.project_picker.status.trusted")
                    : t("components.project_picker.status.untrusted")
                }
                variant={inspection()?.trusted ? "accent" : "outline"}
                dot={inspection()?.trusted === false}
              />
              <If when={inspection()?.trusted === false}>
                <Button
                  label={t("components.project_picker.action.trust")}
                  icon="check"
                  variant="outline"
                  size="xs"
                  accessibilityLabel={t(
                    "components.project_picker.action.trust_accessibility",
                  )}
                  onPress={() => {
                    const info = inspection();
                    const project =
                      projects().find((item) => item.cwd === info?.cwd) ??
                      ({
                        cwd: info?.cwd ?? query().trim(),
                        name:
                          info?.cwd?.split("/").filter(Boolean).pop() ??
                          t("components.project_picker.project.fallback_name"),
                        root: info?.root,
                        branch: info?.branch,
                        trusted: false,
                        exists: true,
                      } satisfies ProjectPickerProject);
                    props.onTrust?.(project);
                  }}
                />
              </If>
            </View>
          </If>
        </View>
      </If>

      <If when={error() !== null}>
        <NoticeBanner
          tone="danger"
          title={t("components.project_picker.error.title")}
          body={error() ?? ""}
          accessibilityLabel={t("components.project_picker.error.accessibility")}
        />
      </If>

      <View class="flex w-full min-w-0 flex-col gap-1">
        <Text class="font-mono text-meta font-bold text-muted-foreground">
          {t("components.project_picker.recent.title")}
        </Text>
        <ListPicker
          items={pickerItems()}
          value={currentCwd()}
          loading={inspecting()}
          placeholder={t("components.project_picker.recent.placeholder")}
          emptyLabel={t("components.project_picker.recent.empty")}
          noResultsLabel={t("components.project_picker.recent.no_results")}
          accessibilityLabel={t("components.project_picker.recent.accessibility")}
          onSelect={(event) => {
            const project = projects().find((item) => item.cwd === event.id);
            if (project) {
              props.onSelect?.(project);
            }
          }}
        />
      </View>
    </View>
  );
}
