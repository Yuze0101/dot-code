import { platform, Scroll, signal, Text, View } from "nsh";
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
import { tr } from "./i18n";

const SETUP_TILES = [
  {
    id: "openai",
    name: "OpenAI",
    detail: "API key or ChatGPT sign-in",
    icon: "globe",
  },
  {
    id: "anthropic",
    name: "Anthropic",
    detail: "Claude models",
    icon: "sparkles",
  },
  {
    id: "gemini",
    name: "Google Gemini",
    detail: "Gemini models",
    icon: "globe",
  },
  {
    id: "more",
    name: "More services",
    detail: "DeepSeek, OpenRouter, Mistral…",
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
    return project.name || (project.cwd ? project.cwd.split("/").filter(Boolean).pop() ?? project.cwd : "Choose a project");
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

  const tiles = () => {
    const detected = snapshot().profiles.some(
      (profile) => profile.name === "magpie" && profile.credentialKind === "local",
    );
    return [
      ...(detected
        ? [
            {
              id: "magpie",
              name: "Magpie",
              detail: "Detected locally · choose a model",
              icon: "sparkles",
            },
          ]
        : []),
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
              {tr("Welcome to Dot Code")}
            </Text>
            <Text class="font-mono text-[13px] text-muted-foreground">
              {tr("Pick the service you have an account with to start.")}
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
                accessibilityLabel={`${tr(tile.name)} · ${tr(tile.detail)}`}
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
                      {tr(tile.name)}
                    </Text>
                    <Text class="min-w-0 truncate font-mono text-[11px] text-muted-foreground">
                      {tr(tile.detail)}
                    </Text>
                  </View>
                </If>
                <If when={platform.idiom !== "terminal"}>
                  <View class="flex min-w-0 flex-1 flex-col gap-0.5">
                    <Text class="font-mono text-sm font-bold text-foreground">
                      {tr(tile.name)}
                    </Text>
                    <Text class="min-w-0 truncate font-mono text-[11px] text-muted-foreground">
                      {tr(tile.detail)}
                    </Text>
                  </View>
                </If>
                <PixelIcon name="chevron-right" size="sm" tone="muted" />
              </View>
            ))}
          </View>
          <Text class="max-w-[560px] text-center font-mono text-[11px] leading-relaxed text-muted-foreground">
            {tr(
              "Dot Code talks to the service directly, with your own account or key. Settings open on Models; you can come back here after connecting.",
              "Dot Code 直接连接服务，使用你自己的账号或 API Key。设置会打开到“模型”页，连接后可以再回来。",
            )}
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
            {tr(
              "One loop, one bash tool, and a transcript the model edits itself.",
              "一个循环，一个 Bash 工具，以及由模型自行编辑的对话记录。",
            )}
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
              accessibilityLabel={tr("Choose a project")}
              class="cursor-pointer border border-border bg-card px-2.5 py-1.5 hover:border-primary"
            >
              <View class="flex flex-row items-center gap-1.5">
                <PixelIcon name="folder" size="sm" tone="muted" />
                <Text class="font-mono text-xs text-muted-foreground">
                  {currentProject().cwd ? "Work in" : "Project"}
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
                      placeholder="Search projects"
                      accessibilityLabel="Search projects"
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
                      No project matches
                    </Text>
                  </If>
                  </View>
                </Scroll>
                <Divider />
                <MenuRow
                  label={tr("No project")}
                  icon="plus-box"
                  onPress={() => {
                    pickerOpen.set(false);
                    projectQuery.set("");
                    model.newChat("");
                  }}
                />
                <MenuRow
                  label="Add project by path…"
                  icon="plus-box"
                  onPress={() => {
                    pickerOpen.set(false);
                    projectQuery.set("");
                    model.prompt({
                      title: "Add project",
                      body: "Absolute path to the project folder.",
                      placeholder: "/path/to/project",
                      confirmLabel: "Add project",
                      onConfirm: (value) => {
                        void model.addProject(value);
                      },
                    });
                  }}
                />
                <If when={platform.idiom !== "terminal"}>
                  <MenuRow
                    label="Choose a folder…"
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
                title="Project not trusted"
                body="You can open this folder, but its AGENTS.md and skills stay off until you trust it. Bash still runs with your full permissions."
              />
              <View class="flex flex-row items-center justify-end gap-2">
                <Button
                  label={tr("Trust project and continue")}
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
