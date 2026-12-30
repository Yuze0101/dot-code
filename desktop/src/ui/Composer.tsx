import { computed, View } from "nsh";
import {
  ToneBadge,
  ToneButton,
  ToneChatMessage,
  ToneDropdownMenu,
  TonePromptComposer,
  useToneMetrics,
  type ToneMenuItem,
  type ToneModelOption,
  type TonePromptAttachment,
} from "nsh-tone";
import {
  attachmentFromFile,
  attachmentFromImagePath,
  attachmentFromUri,
  formatBytes,
  isAudioFile,
  isImageFile,
  MAX_IMAGES,
  SLASH_COMMANDS,
} from "../model/composer";
import type { ComposerAttachment } from "../model/composer";
import { effortLevels, modelLabel } from "../model/models";
import { models, stats } from "../store/catalog";
import {
  sessionBusy,
  sessionContextPercent,
  sessionContextTokens,
  sessionContextWindow,
  sessionCostUsd,
  sessionEffort,
  sessionJobs,
  sessionModel,
  sessionQueued,
  setActiveEffort,
  setActiveModel,
  stop,
  submit,
} from "../store/session";
import { composerAttachments, input, setPanelOpen, setRightTab } from "../store/ui";
import { THREAD_COLUMN_WIDTH } from "./layout";

function JobsPill() {
  const count = () => sessionJobs().length;
  return (
    <If when={count() > 0}>
      {() => (
        <View
          testID="jobs-pill"
          role="button"
          focusable
          accessibilityLabel="Open jobs"
          onPress={() => {
            setRightTab("jobs");
            setPanelOpen(true);
          }}
          style={{ alignSelf: "flex-start" }}
        >
          <ToneBadge
            testID="jobs-count"
            label={count() + (count() === 1 ? " job" : " jobs")}
            tone="accent"
            dot
            size="sm"
          />
        </View>
      )}
    </If>
  );
}

function EffortControl() {
  const items = (): ToneMenuItem[] => {
    const levels = effortLevels(models(), sessionModel());
    return [
      {
        id: "default",
        type: "radio",
        label: "Default",
        checked: !sessionEffort(),
        onSelect: () => void setActiveEffort(null),
      },
      ...levels.map((level) => ({
        id: level,
        type: "radio" as const,
        label: level,
        checked: sessionEffort() === level,
        onSelect: () => void setActiveEffort(level),
      })),
    ];
  };
  return (
    <ToneDropdownMenu
      testID="effort-menu"
      trigger={
        <ToneButton
          testID="effort-trigger"
          variant="ghost"
          size="sm"
          icon="zap"
          label={sessionEffort() ?? "Effort"}
          trailingIcon="chevron-down"
          accessibilityLabel="Select reasoning effort"
        />
      }
      items={items()}
      placement="top"
      align="start"
    />
  );
}

/** Attach a local file path copied from a file manager, loading images inline. */
async function attachPath(path: string): Promise<ComposerAttachment | null> {
  if (isImageFile(path)) {
    try {
      return await attachmentFromImagePath(path);
    } catch {
      return attachmentFromUri(path);
    }
  }
  return attachmentFromUri(path);
}

/** Composer docked under the conversation column. */
export function Composer() {
  const metrics = useToneMetrics();
  const options = computed<ToneModelOption[]>(() => [
    { value: "", label: "Default model", group: "Session" },
    ...models().map((model) => ({
      value: model.id,
      label: modelLabel(model),
      provider: model.provider ?? undefined,
      group: "Models",
    })),
  ]);
  const activeWindow = computed(
    () =>
      sessionContextWindow() ??
      models().find((model) => model.id === sessionModel())?.context_window ??
      0,
  );
  const contextMeter = () => {
    const window = activeWindow();
    if (window <= 0) return undefined;
    return {
      usedTokens: sessionContextTokens(),
      maxTokens: window,
      cacheHitRate: stats()?.cache_hit_rate,
      estimatedCostUsd: sessionCostUsd() ?? undefined,
      showCounts: false,
    };
  };

  const attachments = computed<TonePromptAttachment[]>(() =>
    composerAttachments().map((item) => ({
      id: item.id,
      name: item.name,
      kind: isAudioFile(item.name) ? "audio" : item.kind,
      previewUrl: item.previewUrl,
      size: item.size !== undefined ? formatBytes(item.size) : undefined,
    })),
  );

  const addFiles = async (files: File[]) => {
    const added: ComposerAttachment[] = [];
    let error = "";
    for (const file of files) {
      try {
        added.push(await attachmentFromFile(file));
      } catch (err) {
        error = err instanceof Error ? err.message : String(err);
      }
    }
    if (added.length) {
      const imageCount = composerAttachments().filter((item) => item.kind === "image").length;
      const room = Math.max(0, MAX_IMAGES - imageCount);
      const extraImages = added.filter((item) => item.kind === "image").length - room;
      const kept = added.filter((item, index) => {
        if (item.kind !== "image") return true;
        const seen = added.slice(0, index).filter((a) => a.kind === "image").length;
        return seen < room;
      });
      composerAttachments.set([...composerAttachments(), ...kept]);
      if (extraImages > 0) error = `At most ${MAX_IMAGES} images per message`;
    }
    if (error) void import("../store/session").then((m) => m.addSessionError(error));
  };

  const addUris = async (uris: string[]) => {
    const added: ComposerAttachment[] = [];
    for (const uri of uris) {
      const att = await attachPath(uri);
      if (att) added.push(att);
    }
    if (added.length) composerAttachments.set([...composerAttachments(), ...added]);
  };

  const handleFilesAdded = (files: File[]) => void addFiles(files);

  return (
    <View
      style={{
        paddingHorizontal: 24,
        paddingBottom: 12,
        paddingTop: 6,
        alignItems: "center",
      }}
    >
      <View style={{ width: "100%", maxWidth: THREAD_COLUMN_WIDTH, gap: 6 }}>
        <Each of={sessionQueued()} key={(row) => row.id}>
          {(row) => (
            <View testID={"queued-" + row().id} style={{ width: "100%" }}>
              <ToneChatMessage role="system" content={"Queued: " + row().text} />
            </View>
          )}
        </Each>
        <JobsPill />
        <TonePromptComposer
          testID="composer"
          value={input()}
          onChange={(value) => input.set(value)}
          onSubmit={() => void submit()}
          onStop={() => void stop()}
          streaming={sessionBusy()}
          placeholder="Ask dot-code, type / for commands, or paste files & images…"
          attachments={attachments()}
          onFilesAdded={handleFilesAdded}
          onFileUrisAdded={(uris) => void addUris(uris)}
          onRemoveAttachment={(id) =>
            composerAttachments.set(composerAttachments().filter((item) => item.id !== id))
          }
          slashCommands={SLASH_COMMANDS.map((cmd) => ({
            id: cmd.name,
            command: cmd.name,
            label: cmd.label,
            description: cmd.description,
          }))}
          models={options()}
          model={sessionModel() ?? ""}
          onModelChange={(value) => void setActiveModel(value || null)}
          footerAccessory={<EffortControl />}
          contextPercent={sessionContextPercent()}
          contextMeter={contextMeter()}
          style={{ width: "100%", borderRadius: metrics().radii.xl, padding: 16 }}
        />
      </View>
    </View>
  );
}
