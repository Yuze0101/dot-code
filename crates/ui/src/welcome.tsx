import { platform, Text, View } from "nsh";
import { t, type TranslationKey } from "nsh/i18n";
import { PixelIcon } from "nsh-glyph";
import type { AppModel } from "./app-model";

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

  const ready = () => {
    const value = snapshot().model;
    return value.length > 0 && value !== "NO MODEL";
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
        <View
          testID="welcome-ready"
          class="flex w-full max-w-[680px] flex-col items-center gap-4"
        >
          <View class="flex flex-row items-baseline gap-2">
            <Text class="font-[family-name:Doto,monospace] text-3xl font-bold tracking-tight text-foreground">
              DOT CODE
            </Text>
            <Text class="font-mono text-base font-bold text-primary">&gt;_</Text>
          </View>
          <Text class="max-w-[560px] text-center font-mono text-[13px] leading-relaxed text-muted-foreground">
            {t("welcome.ready_tagline")}
          </Text>
        </View>
      </If>
    </View>
  );
}
