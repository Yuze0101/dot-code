import { computed, View } from "nsh";
import { TonePromptComposer, type ToneModelOption } from "nsh-tone";
import { modelLabel } from "../model/models";
import { models, stats } from "../store/catalog";
import {
  sessionBusy,
  sessionContextPercent,
  sessionContextTokens,
  sessionContextWindow,
  sessionCostUsd,
  sessionModel,
  setActiveModel,
  stop,
  submit,
} from "../store/session";
import { input } from "../store/ui";
import { THREAD_COLUMN_WIDTH } from "./layout";

/** Composer docked under the conversation column. */
export function Composer() {
  const options = computed<ToneModelOption[]>(() => [
    { value: "", label: "Default model", group: "Session" },
    ...models().map((model) => ({
      value: model.id,
      label: modelLabel(model),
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
      model: sessionModel() ?? undefined,
      cacheHitRate: stats()?.cache_hit_rate,
      estimatedCostUsd: sessionCostUsd() ?? undefined,
    };
  };
  return (
    <View
      style={{
        paddingHorizontal: 24,
        paddingBottom: 20,
        paddingTop: 8,
        alignItems: "center",
      }}
    >
      <View style={{ width: "100%", maxWidth: THREAD_COLUMN_WIDTH }}>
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
          contextPercent={sessionContextPercent()}
          contextMeter={contextMeter()}
          style={{ width: "100%" }}
        />
      </View>
    </View>
  );
}
