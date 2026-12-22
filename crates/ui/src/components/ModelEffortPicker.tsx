import { signal, Text, View } from "nsh";
import { t } from "nsh/i18n";
import {
  Badge,
  Button,
  ListPicker,
  NoticeBanner,
  Popover,
  PopoverContent,
  PopoverTrigger,
  type ListPickerItem,
} from "nsh-glyph";
import { effortLabel } from "../reasoning";
import {
  hasStoredModelFavorites,
  modelFavorites,
  writeModelFavorites,
} from "../model-favorites";
import { EffortSlider } from "./EffortSlider";
import { read, type Readable } from "./shared";

export interface ModelPickerChoice {
  id: string;
  label: string;
  description?: string | null;
  meta?: string | null;
  badge?: string | null;
  group?: string | null;
  disabled?: boolean;
  disabledReason?: string | null;
  favorite?: boolean;
}

export interface ModelEffortPickerProps {
  models: Readable<ModelPickerChoice[]>;
  model: Readable<string>;
  connection?: Readable<string>;
  effort?: Readable<string | null>;
  efforts?: Readable<string[]>;
  loading?: Readable<boolean>;
  offline?: Readable<boolean>;
  switching?: Readable<boolean>;
  defaultModel?: Readable<string | null>;
  testID?: string;
  onModelChange?: (model: string) => void;
  onEffortChange?: (effort: string | null) => void;
  onSetDefault?: (model: string) => void;
}

export function ModelEffortPicker(props: ModelEffortPickerProps) {
  const models = () => read(props.models);
  const model = () => read(props.model);
  const connection = () => read(props.connection ?? "");
  const effort = () => read(props.effort ?? null);
  const hasPropEffort = props.effort !== undefined;
  const efforts = () => read(props.efforts ?? []);
  const loading = () => read(props.loading ?? false);
  const offline = () => read(props.offline ?? false);
  const switching = () => read(props.switching ?? false);
  const defaultModel = () => read(props.defaultModel ?? null);
  const localEffort = signal<string | null>(null);
  const chosenEffort = () => (hasPropEffort ? effort() : localEffort());

  const favoriteIds = () => {
    const scope = connection();
    if (hasStoredModelFavorites(scope)) {
      return modelFavorites(scope);
    }
    return models()
      .filter((item) => item.favorite === true)
      .map((item) => item.id);
  };

  const pickerItems = (): ListPickerItem[] => {
    const all = models();
    const favorites = new Set(favoriteIds());
    const favoriteItems = all.filter((item) => favorites.has(item.id));
    const otherItems = all.filter((item) => !favorites.has(item.id));
    const otherGroup =
      favoriteItems.length > 0
        ? t("components.model_effort_picker.group.all_models")
        : t("components.model_effort_picker.group.models");
    return [
      ...favoriteItems.map((item) => ({
        ...item,
        group: t("components.model_effort_picker.group.favorites"),
        favorite: true,
      })),
      ...otherItems.map((item) => ({
        ...item,
        group: item.group ?? otherGroup,
        favorite: false,
      })),
    ];
  };

  const selectModel = (id: string) => {
    if (offline() || switching() || id === model()) {
      return;
    }
    props.onModelChange?.(id);
  };

  const changeEffort = (next: string | null) => {
    if (!hasPropEffort) {
      localEffort.set(next);
    }
    props.onEffortChange?.(next);
  };

  return (
    <View testID={props.testID ?? "model-effort-picker"} class="relative min-w-0">
      <Popover placement="bottom" align="start">
        <PopoverTrigger
          label={null}
          accessibilityLabel={t(
            "components.model_effort_picker.trigger.accessibility",
            {
              model: model() || t("components.model_effort_picker.trigger.none"),
            },
          )}
          class="min-w-0 max-w-full cursor-pointer focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-primary"
        >
          <View
            class={`flex min-w-0 max-w-full cursor-pointer flex-row items-center gap-1.5 border bg-background px-2 py-1 hover:border-primary ${
              offline() ? "border-destructive" : "border-border"
            }`}
          >
            <Text
              class={`font-mono text-[11px] ${
                offline() ? "text-destructive" : "text-primary"
              }`}
            >
              {offline() ? "○" : "●"}
            </Text>
            <Text class="min-w-0 max-w-[220px] truncate font-mono text-[11px] font-bold text-foreground">
              {switching()
                ? t("components.model_effort_picker.trigger.switching")
                : model() || t("components.model_effort_picker.trigger.no_model")}
            </Text>
            <If when={chosenEffort() !== null}>
              <Badge label={effortLabel(chosenEffort())} variant="outline" />
            </If>
            <Text class="shrink-0 font-mono text-[11px] text-muted-foreground">▾</Text>
          </View>
        </PopoverTrigger>
        <PopoverContent contentClass="w-[360px]">
          <View testID="model-effort-popover" class="flex w-full min-w-0 flex-col gap-2">
            <View class="flex w-full min-w-0 flex-row items-center justify-between gap-2">
              <Text class="font-mono text-[11px] font-bold text-muted-foreground">
                {t("components.model_effort_picker.popover.title")}
              </Text>
              <Text class="min-w-0 truncate font-mono text-[11px] text-muted-foreground">
                {defaultModel()
                  ? t("components.model_effort_picker.popover.default", {
                      model: defaultModel()!,
                    })
                  : t("components.model_effort_picker.popover.no_default")}
              </Text>
            </View>
            <If when={offline()}>
              <NoticeBanner
                tone="warning"
                title={t("components.model_effort_picker.offline.title")}
                body={t("components.model_effort_picker.offline.body")}
              />
            </If>
            <ListPicker
              items={pickerItems()}
              value={model()}
              loading={loading()}
              disabled={offline() || switching()}
              placeholder={t("components.model_effort_picker.list.placeholder")}
              emptyLabel={t("components.model_effort_picker.list.empty")}
              noResultsLabel={t("components.model_effort_picker.list.no_results")}
              favoritesEnabled
              favorites={favoriteIds()}
              accessibilityLabel={t("components.model_effort_picker.list.accessibility")}
              onSelect={(event) => selectModel(event.id)}
              onFavoriteChange={(event) => {
                if (offline() || switching()) {
                  return;
                }
                const current = favoriteIds();
                const next = event.favorite
                  ? current.includes(event.id)
                    ? current
                    : [...current, event.id]
                  : current.filter((id) => id !== event.id);
                writeModelFavorites(connection(), next);
              }}
            />
            <View class="flex w-full min-w-0 flex-col gap-1 border-t border-border pt-2">
              <View class="flex w-full min-w-0 flex-row flex-wrap items-center justify-between gap-2">
                <Text class="font-mono text-[11px] font-bold text-muted-foreground">
                  {t("components.model_effort_picker.effort.title")}
                </Text>
              </View>
              <If when={efforts().length > 0 && props.onEffortChange !== undefined}>
                <EffortSlider
                  value={() => chosenEffort()}
                  efforts={() => efforts()}
                  disabled={offline() || switching()}
                  onChange={changeEffort}
                  testID="model-effort-slider"
                />
              </If>
              <If when={efforts().length === 0}>
                <Text class="font-mono text-[11px] text-muted-foreground">
                  {t("components.model_effort_picker.effort.none")}
                </Text>
              </If>
              <If when={efforts().length > 0 && props.onEffortChange === undefined}>
                <Text class="font-mono text-[11px] text-foreground">
                  {t("components.model_effort_picker.effort.current", {
                    effort: effortLabel(chosenEffort()),
                  })}
                </Text>
              </If>
              <View class="flex w-full min-w-0 flex-row flex-wrap items-center gap-2">
                <If when={props.onSetDefault !== undefined}>
                  <Button
                    label={t("components.model_effort_picker.action.set_default")}
                    variant="outline"
                    size="xs"
                    icon="star"
                    disabled={
                      offline() ||
                      switching() ||
                      !model() ||
                      model() === defaultModel()
                    }
                    accessibilityLabel={t(
                      "components.model_effort_picker.action.set_default_accessibility",
                    )}
                    onPress={() => props.onSetDefault?.(model())}
                  />
                </If>
                <Text class="min-w-0 flex-1 font-mono text-[11px] text-muted-foreground">
                  {model() === defaultModel()
                    ? t("components.model_effort_picker.default.note_is_default")
                    : t("components.model_effort_picker.default.note_session_only")}
                </Text>
              </View>
            </View>
          </View>
        </PopoverContent>
      </Popover>
    </View>
  );
}
