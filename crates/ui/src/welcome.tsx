import { platform, Scroll, signal, Text, View } from "nsh";
import { t, type TranslationKey } from "nsh/i18n";
import {
  Button,
  Input,
  PixelIcon,
  Popover,
  PopoverContent,
  PopoverTrigger,
} from "nsh-glyph";
import type { AppModel } from "./app-model";
import { Divider, IconButton, MenuPanel, MenuRow, NoticeBanner } from "./ui-kit";
import type { ProjectRow } from "./workspace-types";

interface SetupTile {
  id: string;
  nameKey: TranslationKey;
  detailKey: TranslationKey;
  icon: string;
}

const SETUP_TILES: readonly SetupTile[] = [
  {
    id: "openai",
    nameKey: "welcome.setup_tile.openai_name",
    detailKey: "welcome.setup_tile.openai_detail",
    icon: "globe",
  },
  {
    id: "anthropic",
    nameKey: "welcome.setup_tile.anthropic_name",
    detailKey: "welcome.setup_tile.anthropic_detail",
    icon: "sparkles",
  },
  {
    id: "gemini",
    nameKey: "welcome.setup_tile.gemini_name",
    detailKey: "welcome.setup_tile.gemini_detail",
    icon: "globe",
  },
  {
    id: "more",
    nameKey: "welcome.setup_tile.more_name",
    detailKey: "welcome.setup_tile.more_detail",
    icon: "plus",
  },
] as const;

export function Welcome(props: { model: AppModel }) {
  const model = props.model;
  const snapshot = () => model.state();
  const pickerOpen = signal(false);
  const projectQuery = signal("");

  const ready = () => {
    const value = snapshot().model;
    return value.length > 0 && value !== "NO MODEL";
  };
  const allProjects = () => {
    const seen = new Set<string>();
    const rows: ProjectRow[] = [];
    for (const project of [...snapshot().projects, ...snapshot().projectCatalog]) {
      if (!project.cwd || !project.exists || seen.has(project.cwd)) {
        continue;
      }
      seen.add(project.cwd);
      rows.push(project);
    }
    return rows;
  };
  const currentProject = () => {
    const current = snapshot();
    const match = allProjects().find((project) => project.cwd === current.currentProject.cwd || project.cwd === current.cwd);
    return match ?? current.currentProject;
  };
  const projectLabel = () => {
    const project = currentProject();
    return (
      project.name ||
      (project.cwd
        ? project.cwd.split("/").filter(Boolean).pop() ?? project.cwd
        : t("welcome.choose_project"))
    );
  };
  const filteredProjects = () => {
    const query = projectQuery().trim().toLowerCase();
    const projects = allProjects();
    if (!query) {
      return projects;
    }
    return projects.filter((project) =>
      `${project.name} ${project.cwd}`.toLowerCase().includes(query),
    );
  };
  const projectPath = (project: ProjectRow) => {
    const stateCwd = snapshot().cwd;
    if (stateCwd && project.cwd.startsWith("/")) {
      return project.cwd;
    }
    return project.root || project.cwd;
  };

  const tiles = (): SetupTile[] => {
    const detected = snapshot().profiles.some(
      (profile) => profile.name === "magpie" && profile.credentialKind === "local",
    );
    const magpie: SetupTile = {
      id: "magpie",
      nameKey: "welcome.setup_tile.magpie_name",
      detailKey: "welcome.setup_tile.magpie_detail",
      icon: "sparkles",
    };
    return [
      ...(detected ? [magpie] : []),
      ...SETUP_TILES,
    ];
  };

  const openSetup = (id: string) => {
    const target = id === "more" ? null : id;
    model.openSettings("models");
    if (target) {
      model.client.loadModels(target);
      setTimeout(() => {
        model.client.loadModels(target);
      }, 50);
    }
  };

  const trustCurrent = () => {
    const project = currentProject();
    if (project.cwd) {
      model.trustProject(project.cwd);
    }
  };

  return (
    <View
      testID="welcome"
      class="flex min-h-0 w-full flex-1 flex-col items-center justify-center gap-6 px-6 py-8"
    >
      <If when={!ready()}>
        <View class="flex w-full max-w-[680px] flex-col items-center gap-5">
          <View class="flex flex-row items-baseline gap-2">
            <Text class="font-[family-name:Doto,monospace] text-3xl font-bold tracking-tight text-foreground">
              DOT CODE
            </Text>
            <Text class="font-mono text-base font-bold text-primary">&gt;_</Text>
          </View>
          <View class="flex w-full flex-col items-center gap-1.5 text-center">
            <Text class="font-mono text-lg font-bold text-foreground">
              {t("welcome.title")}
            </Text>
            <Text class="font-mono text-[13px] text-muted-foreground">
              {t("welcome.subtitle")}
            </Text>
          </View>
          <View
            class={
              platform.idiom === "terminal"
                ? "flex w-full max-w-[680px] flex-col gap-1.5"
                : "grid w-full grid-cols-2 gap-2"
            }
          >
            {tiles().map((tile) => (
              <View
                role="button"
                focusable
                accessibilityLabel={`${t(tile.nameKey)} · ${t(tile.detailKey)}`}
                onPress={() => openSetup(tile.id)}
                onKeyDown={(event) => {
                  if (event.key === "Enter" || event.key === " ") {
                    openSetup(tile.id);
                  }
                }}
                class={`flex min-w-0 cursor-pointer flex-row items-center border border-border hover:border-primary hover:bg-secondary ${
                  platform.idiom === "terminal"
                    ? "gap-2 bg-background px-2 py-1"
                    : "gap-3 bg-card px-3 py-3"
                }`}
              >
                <PixelIcon
                  name={tile.icon}
                  size={platform.idiom === "terminal" ? "sm" : "md"}
                  tone="muted"
                />
                <If when={platform.idiom === "terminal"}>
                  <View class="flex min-w-0 flex-1 flex-row items-baseline gap-2">
                    <Text class="shrink-0 font-mono text-xs font-bold text-foreground">
                      {t(tile.nameKey)}
                    </Text>
                    <Text class="min-w-0 truncate font-mono text-[11px] text-muted-foreground">
                      {t(tile.detailKey)}
                    </Text>
                  </View>
                </If>
                <If when={platform.idiom !== "terminal"}>
                  <View class="flex min-w-0 flex-1 flex-col gap-0.5">
                    <Text class="font-mono text-sm font-bold text-foreground">
                      {t(tile.nameKey)}
                    </Text>
                    <Text class="min-w-0 truncate font-mono text-[11px] text-muted-foreground">
                      {t(tile.detailKey)}
                    </Text>
                  </View>
                </If>
                <PixelIcon name="chevron-right" size="sm" tone="muted" />
              </View>
            ))}
          </View>
          <Text class="max-w-[560px] text-center font-mono text-[11px] leading-relaxed text-muted-foreground">
            {t("welcome.setup_note")}
          </Text>
        </View>
      </If>

      <If when={ready()}>
        <View class="flex w-full max-w-[680px] flex-col items-center gap-4">
          <View class="flex flex-row items-baseline gap-2">
            <Text class="font-[family-name:Doto,monospace] text-3xl font-bold tracking-tight text-foreground">
              DOT CODE
            </Text>
            <Text class="font-mono text-base font-bold text-primary">&gt;_</Text>
          </View>
          <Text class="max-w-[560px] text-center font-mono text-[13px] leading-relaxed text-muted-foreground">
            {t("welcome.ready_tagline")}
          </Text>
          <Popover
            placement="bottom"
            align="center"
            open={pickerOpen()}
            onOpenChange={({ open }) => {
              pickerOpen.set(open);
              if (!open) {
                projectQuery.set("");
              }
            }}
          >
            <PopoverTrigger
              label={null}
              accessibilityLabel={t("welcome.choose_project")}
              class="cursor-pointer border border-border bg-card px-2.5 py-1.5 hover:border-primary"
            >
              <View class="flex flex-row items-center gap-1.5">
                <PixelIcon name="folder" size="sm" tone="muted" />
                <Text class="font-mono text-xs text-muted-foreground">
                  {currentProject().cwd
                    ? t("welcome.work_in")
                    : t("welcome.project")}
                </Text>
                <Text class="max-w-[260px] truncate font-mono text-xs font-bold text-foreground">
                  {projectLabel()}
                </Text>
                <PixelIcon name="chevron-down" size="xs" tone="muted" />
              </View>
            </PopoverTrigger>
            <PopoverContent contentClass="min-w-[320px] p-0">
              <MenuPanel class="max-w-[420px]">
                <If when={allProjects().length > 6}>
                  <View class="p-1.5">
                    <Input
                      value={projectQuery()}
                      placeholder={t("welcome.search_projects_placeholder")}
                      accessibilityLabel={t("welcome.search_projects_accessibility")}
                      autoCorrect={false}
                      autoFocus
                      class="h-8 w-full"
                      onChange={(event) => projectQuery.set(event.value)}
                    />
                  </View>
                </If>
                <Scroll class="max-h-[300px] w-full">
                  <View class="flex w-full flex-col">
                  {filteredProjects().map((project) => {
                    const current = currentProject().cwd === project.cwd;
                    return (
                      <View
                        role="button"
                        focusable
                        accessibilityLabel={`${project.name} ${project.cwd}`}
                        onPress={() => {
                          pickerOpen.set(false);
                          projectQuery.set("");
                          model.newChat(project.cwd);
                        }}
                        class="flex min-h-9 w-full min-w-0 cursor-pointer flex-row items-center gap-2 px-2.5 py-1.5 hover:bg-secondary"
                      >
                        <PixelIcon name="folder" size="sm" tone="muted" />
                        <View class="flex min-w-0 flex-1 flex-col">
                          <Text class="min-w-0 truncate font-mono text-xs text-foreground">
                            {project.name}
                          </Text>
                          <Text class="min-w-0 truncate font-mono text-[11px] text-muted-foreground">
                            {projectPath(project)}
                          </Text>
                        </View>
                        <If when={current}>
                          <PixelIcon name="check" size="sm" tone="primary" />
                        </If>
                      </View>
                    );
                  })}
                  <If when={filteredProjects().length === 0}>
                    <Text class="px-2.5 py-2 font-mono text-[11px] text-muted-foreground">
                      {t("welcome.no_project_matches")}
                    </Text>
                  </If>
                  </View>
                </Scroll>
                <Divider />
                <MenuRow
                  label={t("welcome.no_project")}
                  icon="plus-box"
                  onPress={() => {
                    pickerOpen.set(false);
                    projectQuery.set("");
                    model.newChat("");
                  }}
                />
                <MenuRow
                  label={t("welcome.add_project_by_path")}
                  icon="plus-box"
                  onPress={() => {
                    pickerOpen.set(false);
                    projectQuery.set("");
                    model.prompt({
                      title: t("welcome.add_project_title"),
                      body: t("welcome.add_project_body"),
                      placeholder: t("welcome.add_project_path_placeholder"),
                      confirmLabel: t("welcome.add_project_confirm"),
                      onConfirm: (value) => {
                        void model.addProject(value);
                      },
                    });
                  }}
                />
                <If when={platform.idiom !== "terminal"}>
                  <MenuRow
                    label={t("welcome.choose_folder")}
                    icon="folder"
                    onPress={() => {
                      pickerOpen.set(false);
                      projectQuery.set("");
                      void model.addProject();
                    }}
                  />
                </If>
              </MenuPanel>
            </PopoverContent>
          </Popover>
          <If when={currentProject().cwd && !currentProject().trusted && currentProject().exists}>
            <View class="flex w-[560px] max-w-full flex-col gap-2">
              <NoticeBanner
                tone="warning"
                title={t("welcome.project_not_trusted_title")}
                body={t("welcome.project_not_trusted_body")}
              />
              <View class="flex flex-row items-center justify-end gap-2">
                <Button
                  label={t("welcome.trust_and_continue")}
                  size="sm"
                  onPress={trustCurrent}
                />
              </View>
            </View>
          </If>
        </View>
      </If>
    </View>
  );
}
