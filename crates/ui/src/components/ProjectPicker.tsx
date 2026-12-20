import { effect, signal, Text, View } from "nsh";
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
      meta: project.branch ? `git ${project.branch}` : project.exists ? "not git" : "missing",
      badge: project.cwd === currentCwd() ? "current" : project.trusted ? "trusted" : "untrusted",
      disabled: !project.exists,
      disabledReason: project.exists ? null : "directory does not exist",
    }));

  const inspectionLabel = () => {
    const info = inspection();
    if (!info) {
      return "";
    }
    if (!info.exists) {
      return "[ERR] directory does not exist";
    }
    if (info.isGit === false || (!info.branch && info.isGit !== true)) {
      return "[—] non-git directory";
    }
    return `[OK] git · ${info.branch || "detached"}`;
  };

  return (
    <View testID="project-picker" class="flex w-full min-w-0 flex-col gap-3">
      <View class="flex w-full min-w-0 flex-col gap-1">
        <Text class="font-mono text-[11px] font-bold text-muted-foreground">:: PROJECT</Text>
        <Input
          testID="project-picker-path"
          value={query()}
          placeholder={props.placeholder ?? "/path/to/project"}
          accessibilityLabel="Project directory"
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
            label={inspecting() ? "CHECKING" : "CHECK"}
            variant="outline"
            size="sm"
            loading={inspecting()}
            disabled={query().trim().length === 0}
            accessibilityLabel="Check directory"
            onPress={() => props.onInspect?.(query().trim())}
          />
          <If when={props.onChooseFolder !== undefined}>
            <Button
              label="CHOOSE FOLDER"
              variant="outline"
              size="sm"
              icon="folder"
              accessibilityLabel="Choose folder"
              onPress={props.onChooseFolder}
            />
          </If>
          <View class="flex-1" />
          <Button
            label="ADD PROJECT"
            size="sm"
            disabled={!inspection()?.exists || inspecting()}
            accessibilityLabel="Add project"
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
            <Text class="font-mono text-[11px] font-bold text-muted-foreground">
              ⠋ CHECKING DIRECTORY
            </Text>
          </If>
          <If when={!inspecting() && inspection() !== null}>
            <Text
              testID="project-picker-status"
              class={`font-mono text-[11px] font-bold ${
                inspection()?.exists === false ? "text-destructive" : "text-foreground"
              }`}
            >
              {inspectionLabel()}
            </Text>
          </If>
          <If when={inspection()?.exists === true}>
            <Text class="truncate font-mono text-[11px] text-muted-foreground">
              {inspection()?.cwd ?? ""}
            </Text>
            <View class="flex flex-row flex-wrap items-center gap-2 pt-1">
              <Badge
                label={inspection()?.trusted ? "TRUSTED" : "UNTRUSTED"}
                variant={inspection()?.trusted ? "accent" : "outline"}
                dot={inspection()?.trusted === false}
              />
              <If when={inspection()?.trusted === false}>
                <Button
                  label="TRUST PROJECT"
                  variant="outline"
                  size="xs"
                  accessibilityLabel="Trust selected project"
                  onPress={() => {
                    const info = inspection();
                    const project =
                      projects().find((item) => item.cwd === info?.cwd) ??
                      ({
                        cwd: info?.cwd ?? query().trim(),
                        name: info?.cwd?.split("/").filter(Boolean).pop() ?? "project",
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
          title="PROJECT CHECK FAILED"
          body={error() ?? ""}
          accessibilityLabel="Project check failed"
        />
      </If>

      <View class="flex w-full min-w-0 flex-col gap-1">
        <Text class="font-mono text-[11px] font-bold text-muted-foreground">
          RECENT PROJECTS
        </Text>
        <View class="w-full min-w-0 border border-border bg-card">
          <ListPicker
            items={pickerItems()}
            value={currentCwd()}
            loading={inspecting()}
            placeholder="Filter projects..."
            emptyLabel="NO RECENT PROJECTS"
            noResultsLabel="NO PROJECT MATCHES {query}"
            accessibilityLabel="Projects"
            onSelect={(event) => {
              const project = projects().find((item) => item.cwd === event.id);
              if (project) {
                props.onSelect?.(project);
              }
            }}
          />
        </View>
      </View>
    </View>
  );
}
