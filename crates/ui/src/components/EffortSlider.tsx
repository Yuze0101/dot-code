import { signal, Text, View } from "nsh";
import { t } from "nsh/i18n";
import { Slider } from "nsh-glyph";
import { effortLabel } from "../reasoning";
import { read, type Readable } from "./shared";

export interface EffortSliderProps {
  value: Readable<string | null>;
  efforts: Readable<string[]>;
  disabled?: boolean;
  onChange?: (effort: string | null) => void;
  onChangeEnd?: (effort: string | null) => void;
  testID?: string;
  emptyLabel?: string;
}

export function EffortSlider(props: EffortSliderProps) {
  const value = () => read(props.value);
  const efforts = () => read(props.efforts);
  const disabled = () => props.disabled ?? false;
  const dragging = signal<number | null>(null);

  const notches = () => ["default", ...efforts()];
  const stepLabels = () => notches().map((effort) => effortLabel(effort === "default" ? null : effort));
  const selectedIndex = () => {
    const current = value();
    if (!current) {
      return 0;
    }
    const index = efforts().indexOf(current);
    return index >= 0 ? index + 1 : 0;
  };
  const shownIndex = () => dragging() ?? selectedIndex();
  const effortAt = (index: number): string | null => {
    if (index <= 0) {
      return null;
    }
    return efforts()[index - 1] ?? null;
  };
  const isAuto = () => {
    const current = value();
    return !current || current.trim().toLowerCase() === "auto";
  };
  const choose = (index: number, ended: boolean) => {
    if (disabled()) {
      return;
    }
    const next = effortAt(index);
    if (!ended) {
      dragging.set(index);
      props.onChange?.(next);
      return;
    }
    props.onChangeEnd?.(next);
    dragging.set(null);
  };

  return (
    <View testID={props.testID} class="flex w-full min-w-0 flex-col gap-1.5">
      <View class="flex w-full min-w-0 flex-row items-center justify-between gap-2">
        <Text class="font-mono text-[11px] font-bold text-muted-foreground">
          {t("components.effort_slider.title")}
        </Text>
        <If when={efforts().length > 0}>
          <Text
            class="shrink-0 font-mono text-[11px] font-bold text-foreground"
            accessibilityLabel={t("components.effort_slider.current_accessibility", {
              effort: effortLabel(value()),
            })}
          >
            {`[ ${effortLabel(value())} ]`}
          </Text>
        </If>
      </View>
      <If when={efforts().length > 0}>
        <Slider
          value={shownIndex()}
          min={0}
          max={Math.max(0, notches().length - 1)}
          step={1}
          stepLabels={stepLabels()}
          valueLabel={effortLabel(effortAt(shownIndex()))}
          showValue={true}
          disabled={disabled()}
          accessibilityLabel={t("components.effort_slider.accessibility", {
            effort: effortLabel(value()),
          })}
          testID={`${props.testID ?? "effort-slider"}-input`}
          onChange={(event) => {
            const raw = event.value;
            if (typeof raw !== "number") {
              return;
            }
            const index = Math.max(0, Math.min(notches().length - 1, Math.round(raw)));
            if (index !== shownIndex() || dragging() === null) {
              choose(index, false);
            }
          }}
          onChangeEnd={(event) => {
            const raw = event.value;
            if (typeof raw !== "number") {
              return;
            }
            const index = Math.max(0, Math.min(notches().length - 1, Math.round(raw)));
            choose(index, true);
          }}
        />
        <Text class="font-mono text-[10px] text-muted-foreground">
          {disabled()
            ? t("components.effort_slider.disabled_hint")
            : isAuto()
              ? t("components.effort_slider.auto_hint")
              : t("components.effort_slider.sent_hint", {
                  effort: effortLabel(value()).toLowerCase(),
                })}
        </Text>
      </If>
      <If when={efforts().length === 0}>
        <Text class="font-mono text-[11px] text-muted-foreground">
          {props.emptyLabel ?? t("components.effort_slider.empty")}
        </Text>
      </If>
    </View>
  );
}
