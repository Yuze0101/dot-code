import { signal, Text, View } from "nsh";
import { t } from "nsh/i18n";
import {
  Badge,
  Button,
  Empty,
  EmptyDescription,
  EmptyHeader,
  EmptyMedia,
  EmptyTitle,
  PixelIcon,
} from "nsh-glyph";
import { read, type Readable } from "./shared";

export interface HomeSample {
  id: string;
  label: string;
  hint?: string | null;
  stale?: boolean;
}

export interface HomeProject {
  cwd: string;
  name: string;
  branch?: string | null;
  trusted: boolean;
}

export interface HomeStartProps {
  project: Readable<HomeProject | null>;
  projects?: Readable<HomeProject[]>;
  samples?: Readable<HomeSample[]>;
  activeSample?: Readable<string | null>;
  onSelectProject?: (project: HomeProject) => void;
  onOpenFolder?: () => void;
  onSampleFill?: (sample: HomeSample) => void;
  onNewChat?: () => void;
}

export function HomeStart(props: HomeStartProps) {
  const project = () => read(props.project);
  const projects = () => read(props.projects ?? []);
  const activeSample = () => read(props.activeSample ?? null);
  const samples = () =>
    read(props.samples ?? []).filter((sample) => sample.stale !== true);
  const selectedIndex = signal(0);
  const clampedIndex = () => {
    const list = samples();
    if (list.length === 0) {
      return 0;
    }
    return Math.max(0, Math.min(selectedIndex(), list.length - 1));
  };

  const fillSelected = () => {
    const sample = samples()[clampedIndex()];
    if (sample) {
      props.onSampleFill?.(sample);
    }
  };

  const moveSample = (delta: number) => {
    const list = samples();
    if (list.length === 0) {
      return;
    }
    selectedIndex.set((clampedIndex() + delta + list.length) % list.length);
  };

  return (
    <View
      testID="home-start"
      class="flex w-full min-w-0 flex-col gap-6 bg-background py-4 text-foreground"
      onKeyDown={(event) => {
        if (event.isComposing) {
          return;
        }
        if (event.key === "ArrowDown") {
          moveSample(1);
        } else if (event.key === "ArrowUp") {
          moveSample(-1);
        } else if (event.key === "Enter" && samples().length > 0) {
          fillSelected();
        }
      }}
    >
      <View class="flex w-full min-w-0 flex-col gap-2">
        <View class="flex w-full min-w-0 flex-row flex-wrap items-baseline gap-3">
          <Text
            testID="home-wordmark"
            class="font-[family-name:Doto,monospace] text-[32px] font-bold leading-none tracking-tight text-foreground"
          >
            DOT CODE
          </Text>
          <Text class="font-mono text-[20px] font-bold text-primary">▸_</Text>
          <View class="flex-1" />
          <If when={project() !== null}>
            <Badge
              label={
                project()!.trusted
                  ? t("home.trust.badge_granted")
                  : t("home.trust.badge_pending")
              }
              variant={project()!.trusted ? "accent" : "outline"}
            />
          </If>
        </View>
        <Text class="font-mono text-[13px] leading-relaxed text-muted-foreground">
          {project()
            ? t("home.subtitle.project", {
                project: project()!.name,
                branch: project()!.branch || t("home.branch.missing"),
              })
            : t("home.subtitle.none")}
        </Text>
      </View>

      <If when={project() === null}>
        <Empty class="w-full gap-3 border-0 bg-transparent p-4">
          <EmptyHeader class="gap-2">
            <EmptyMedia variant="icon" icon="folder" />
            <EmptyTitle title={t("home.empty.title")} />
            <EmptyDescription description={t("home.empty.description")} />
          </EmptyHeader>
          <Button
            testID="home-open-folder"
            label={t("home.open_folder")}
            icon="folder"
            size="sm"
            accessibilityLabel={t("home.open_folder")}
            onPress={props.onOpenFolder}
          />
        </Empty>
      </If>

      <If when={project() !== null}>
        <View class="flex w-full min-w-0 flex-col gap-3">
          <View class="flex w-full min-w-0 flex-row flex-wrap items-center gap-2">
            <Button
              testID="home-new-chat"
              label={t("home.new_chat.project", {
                project: project()!.name,
                branch: project()!.branch || "main",
              })}
              icon="plus"
              size="sm"
              accessibilityLabel={t("home.new_chat.accessibility")}
              onPress={props.onNewChat}
            />
            <View class="flex min-w-0 flex-1 flex-row flex-wrap items-center gap-2">
              <PixelIcon name="folder" size="sm" tone="muted" />
              <Text class="min-w-0 max-w-[320px] truncate font-mono text-[11px] text-muted-foreground">
                {project()!.cwd}
              </Text>
              <PixelIcon name="git-branch" size="sm" tone="muted" />
              <Text class="shrink-0 font-mono text-[11px] text-muted-foreground">
                {project()!.branch || t("home.branch.none")}
              </Text>
            </View>
          </View>
          <Text class="font-mono text-[11px] text-muted-foreground">
            {project()!.trusted
              ? t("home.trust.detail_granted")
              : t("home.trust.detail_pending")}
          </Text>
        </View>

        <If when={samples().length > 0}>
          <View class="flex w-full min-w-0 flex-col gap-1">
            <View class="flex w-full min-w-0 flex-row flex-wrap items-baseline justify-between gap-2">
              <Text class="font-mono text-[11px] font-bold text-muted-foreground">
                {t("home.samples.title")}
              </Text>
              <Text class="font-mono text-[11px] text-muted-foreground">
                {t("home.samples.hint")}
              </Text>
            </View>
            <View class="flex w-full min-w-0 flex-col">
              {samples().map((sample, index) => (
                <View
                  testID={`home-sample-${sample.id}`}
                  role="button"
                  focusable
                  accessibilityLabel={t("home.samples.fill", {
                    label: sample.label,
                  })}
                  accessibilityState={{
                    selected:
                      activeSample() === sample.id ||
                      index === clampedIndex(),
                  }}
                  captureKeys="all"
                  onPress={() => {
                    selectedIndex.set(index);
                    props.onSampleFill?.(sample);
                  }}
                  onKeyDown={(event) => {
                    if (event.key === "Enter" || event.key === " ") {
                      props.onSampleFill?.(sample);
                    }
                  }}
                  class={`flex min-h-9 w-full min-w-0 cursor-pointer flex-row items-center gap-2 border-l-2 px-2 py-2 hover:bg-secondary focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring ${
                    activeSample() === sample.id
                      ? "border-l-primary bg-secondary"
                      : index === clampedIndex()
                        ? "border-l-border bg-card"
                        : "border-l-transparent"
                  }`}
                >
                  <Text class="shrink-0 font-mono text-[13px] font-bold text-primary">
                    &gt;
                  </Text>
                  <Text class="min-w-0 flex-1 truncate font-mono text-[13px] text-foreground">
                    {sample.label}
                  </Text>
                  <If when={activeSample() === sample.id}>
                    <Badge label={t("home.samples.selected")} variant="accent" />
                  </If>
                  <If when={(sample.hint ?? "").length > 0}>
                    <Text class="shrink-0 font-mono text-[11px] text-muted-foreground">
                      {sample.hint ?? ""}
                    </Text>
                  </If>
                </View>
              ))}
            </View>
          </View>
        </If>

        <If when={projects().length > 0}>
          <View class="flex w-full min-w-0 flex-col gap-1">
            <Text class="font-mono text-[11px] font-bold text-muted-foreground">
              {t("home.recent.title")}
            </Text>
            <View class="flex w-full min-w-0 flex-row flex-wrap items-center gap-2">
              {projects().map((entry) => (
                <View
                  role="button"
                  focusable
                  accessibilityLabel={t("home.recent.switch", {
                    project: entry.name,
                  })}
                  accessibilityState={{ selected: entry.cwd === project()!.cwd }}
                  captureKeys="all"
                  onPress={() => props.onSelectProject?.(entry)}
                  onKeyDown={(event) => {
                    if (event.key === "Enter" || event.key === " ") {
                      props.onSelectProject?.(entry);
                    }
                  }}
                  class={`flex min-h-8 cursor-pointer flex-row items-center gap-1.5 border px-2 py-1 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring ${
                    entry.cwd === project()!.cwd
                      ? "border-primary bg-secondary text-primary"
                      : "border-border bg-card text-foreground hover:border-foreground"
                  }`}
                >
                  <PixelIcon
                    name="folder"
                    size="xs"
                    tone={entry.cwd === project()!.cwd ? "primary" : "muted"}
                  />
                  <Text class="font-mono text-[11px] font-bold">{entry.name}</Text>
                  <If when={(entry.branch ?? "").length > 0}>
                    <Text class="font-mono text-[11px] text-muted-foreground">
                      {entry.branch ?? ""}
                    </Text>
                  </If>
                </View>
              ))}
            </View>
          </View>
        </If>
      </If>
    </View>
  );
}
