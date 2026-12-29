import { computed, View } from "nsh";
import {
  ToneButton,
  ToneChatMessage,
  ToneDropdownMenu,
  TonePromptComposer,
  type ToneMenuItem,
  type ToneModelOption,
} from "nsh-tone";
import { effortLevels, modelLabel } from "../model/models";
import { models, stats } from "../store/catalog";
import {
  sessionBusy,
  sessionContextPercent,
  sessionContextTokens,
  sessionContextWindow,
  sessionCostUsd,
  sessionEffort,
  sessionModel,
  sessionRows,
  setActiveEffort,
  setActiveModel,
  stop,
  submit,
} from "../store/session";
import { input } from "../store/ui";
import { THREAD_COLUMN_WIDTH } from "./layout";
import { bubbleSurface } from "./theme";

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

/** Composer docked under the conversation column. */
export function Composer() {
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
        <Each
          of={sessionRows().filter((row) => row.kind === "queued")}
          key={(row) => row.id}
        >
          {(row) => (
            <View testID={"queued-" + row().id} style={{ width: "100%" }}>
              <ToneChatMessage role="system" content={"Queued: " + row().text} />
            </View>
          )}
        </Each>
        <TonePromptComposer
          testID="composer"
          value={input()}
          onChange={(value) => input.set(value)}
          onSubmit={() => void submit()}
          onStop={() => void stop()}
          streaming={sessionBusy()}
          placeholder="Ask dot-code to build, fix, or explain…"
          models={options()}
          model={sessionModel() ?? ""}
          onModelChange={(value) => void setActiveModel(value || null)}
          footerAccessory={<EffortControl />}
          contextPercent={sessionContextPercent()}
          contextMeter={contextMeter()}
          style={{ width: "100%", backgroundColor: bubbleSurface() }}
        />
      </View>
    </View>
  );
}
