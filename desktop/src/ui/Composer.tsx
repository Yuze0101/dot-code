import { computed, Text, View } from "nsh";
import { TonePromptComposer, type ToneModelOption } from "nsh-tone";
import { contextPercent, formatCompact, formatCost, modelLabel } from "../model/models";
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
import { ink, inkMuted } from "./theme";
import { THREAD_COLUMN_WIDTH } from "./layout";

function ContextRow(props: { label: string; value: string }) {
  return (
    <View
      style={{
        flexDirection: "row",
        alignItems: "center",
        justifyContent: "space-between",
        gap: 16,
      }}
    >
      <Text style={{ fontSize: 12, color: inkMuted() }}>{props.label}</Text>
      <Text style={{ fontSize: 12, color: ink() }}>{props.value}</Text>
    </View>
  );
}

/** Hover/focus detail for the composer context badge. */
function ContextDetails() {
  const window = () =>
    sessionContextWindow() ??
    models().find((model) => model.id === sessionModel())?.context_window ??
    0;
  const used = () => sessionContextTokens();
  const summary = () => stats();
  const cost = () => sessionCostUsd() ?? summary()?.cost_usd ?? null;
  const model = () => {
    const id = sessionModel();
    return id ? modelLabel(models().find((item) => item.id === id)) : "Default model";
  };
  return (
    <View testID="composer-context-details" style={{ gap: 4, minWidth: 220 }}>
      <Text style={{ fontSize: 12, fontWeight: 600, color: ink(), paddingBottom: 2 }}>
        Context
      </Text>
      <ContextRow
        label="Used / window"
        value={
          formatCompact(used()) +
          " / " +
          (window() > 0 ? formatCompact(window()) : "—") +
          (window() > 0 ? " (" + contextPercent(used(), window()) + "%)" : "")
        }
      />
      <ContextRow label="Model" value={model()} />
      <ContextRow label="Input tokens" value={formatCompact(summary()?.input_tokens ?? 0)} />
      <ContextRow label="Output tokens" value={formatCompact(summary()?.output_tokens ?? 0)} />
      <ContextRow label="Cached tokens" value={formatCompact(summary()?.cached_tokens ?? 0)} />
      <ContextRow
        label="Cache hit rate"
        value={
          summary()?.cache_hit_rate !== undefined
            ? Math.round((summary()?.cache_hit_rate ?? 0) * 100) + "%"
            : "—"
        }
      />
      <ContextRow label="Cost" value={formatCost(cost())} />
    </View>
  );
}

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
          contextDetails={<ContextDetails />}
          style={{ width: "100%" }}
        />
      </View>
    </View>
  );
}
