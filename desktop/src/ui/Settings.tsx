import { keymap, signal, View, type JSX } from "nsh";
import {
  ToneButton,
  ToneCard,
  ToneDensityToggle,
  ToneEmptyState,
  ToneFontSizeControl,
  ToneInput,
  ToneKbd,
  ToneListCell,
  ToneListGroup,
  TonePageHeader,
  ToneScrollArea,
  ToneSegmentedControl,
  ToneSelect,
  ToneSidebarNav,
  ToneSwitch,
  type ToneFontSize,
  type ToneSidebarNavGroup,
} from "nsh-tone";
import { effortForModel, effortLevels, modelLabel, resolveDraftPicks } from "../model/models";
import { models } from "../store/catalog";
import { applyDraftPicksToDraft } from "../store/session";
import {
  CONTEXT_WINDOW_OPTIONS,
  DEFAULT_TOOL_MODES,
  confirmDelete,
  draftPicks,
  type DraftPicks,
  markdownDensity,
  rememberDraftPick,
  setConfirmDelete,
  setMarkdownDensity,
  setThemePreference,
  setUiAccent,
  setUiCanvas,
  setUiDensity,
  setUiFontSize,
  setUiFontWeight,
  setUiMotion,
  setUiRadius,
  themePreference,
  uiAccent,
  uiCanvas,
  uiDensity,
  uiFontSize,
  uiFontWeight,
  uiMotion,
  uiRadius,
} from "../store/settings";
import {
  setSettingsOpen,
  setSettingsSection,
  setSidebarPinned,
  settingsOpen,
  settingsSection,
  showArchived,
  sidebarPinned,
} from "../store/ui";

const THEME_OPTIONS = [
  { value: "light", label: "Light" },
  { value: "dark", label: "Dark" },
  { value: "system", label: "System" },
] as const;

const CANVAS_OPTIONS = [
  { value: "neutral", label: "Neutral" },
  { value: "sand", label: "Sand" },
  { value: "slate", label: "Slate" },
  { value: "paper", label: "Paper" },
] as const;

const ACCENT_OPTIONS = [
  { value: "obsidian", label: "Graphite" },
  { value: "terracotta", label: "Tomato" },
  { value: "cobalt", label: "Blue" },
  { value: "forest", label: "Jade" },
  { value: "indigo", label: "Iris" },
  { value: "crimson", label: "Red" },
] as const;

const FONT_STEPS = [12, 13, 14, 15, 16, 17, 18, 19, 20] as const;

const FONT_WEIGHT_OPTIONS = [
  { value: "light", label: "Light" },
  { value: "normal", label: "Normal" },
  { value: "bold", label: "Bold" },
] as const;

const RADIUS_OPTIONS = [
  { value: "none", label: "None" },
  { value: "sm", label: "Small" },
  { value: "md", label: "Medium" },
  { value: "lg", label: "Large" },
  { value: "full", label: "Full" },
] as const;

const MOTION_OPTIONS = [
  { value: "full", label: "Full" },
  { value: "reduced", label: "Reduced" },
  { value: "instant", label: "Instant" },
] as const;

const TOOL_OPTIONS = [
  { value: "", label: "Daemon default" },
  ...DEFAULT_TOOL_MODES.map((tool) => ({
    value: tool,
    label: tool === "auto" ? "Auto" : tool,
  })),
];

interface SectionMeta {
  id: string;
  label: string;
  icon: string;
  subtitle: string;
}

const SECTIONS: SectionMeta[] = [
  {
    id: "general",
    label: "General",
    icon: "sliders-horizontal",
    subtitle: "Sidebar and thread list preferences",
  },
  {
    id: "appearance",
    label: "Appearance",
    icon: "sun-moon",
    subtitle: "Theme, type, spacing, corners and motion",
  },
  {
    id: "models",
    label: "Models",
    icon: "cpu",
    subtitle: "Defaults for new threads, tools and reasoning effort",
  },
  {
    id: "keyboard",
    label: "Keyboard",
    icon: "settings",
    subtitle: "Keyboard shortcuts available in the app",
  },
];

const SECTION_BY_ID = new Map(SECTIONS.map((section) => [section.id, section]));

function modelOptions() {
  return [
    { value: "", label: "Daemon default", group: "Defaults" },
    ...models().map((model) => ({
      value: model.id,
      label: modelLabel(model),
      group: "Models",
    })),
  ];
}

/** Remembered picks as they actually apply: a pick the catalog no longer
 * offers reads as its "Default" entry here, the same as on a new thread. */
function resolvedPicks() {
  return resolveDraftPicks(draftPicks(), models());
}

function effortOptions() {
  return [
    { value: "", label: "Default" },
    ...effortLevels(models(), resolvedPicks().model).map((level) => ({
      value: level,
      label: level,
    })),
  ];
}

function GeneralSection() {
  return (
    <ToneListGroup testID="settings-general-group" title="Sidebar and threads">
      <ToneListCell
        testID="settings-pin-sidebar-row"
        title="Pin sidebar open"
        description="Keep the thread list visible. When off, hover the sidebar button to peek."
        wrap
        trailing={
          <ToneSwitch
            testID="settings-pin-sidebar"
            checked={sidebarPinned()}
            onCheckedChange={(checked) => setSidebarPinned(checked)}
            accessibilityLabel="Pin sidebar open"
          />
        }
      />
      <ToneListCell
        testID="settings-show-archived-row"
        title="Show archived threads"
        description="List archived threads under the archived group in the sidebar."
        wrap
        trailing={
          <ToneSwitch
            testID="settings-show-archived"
            checked={showArchived()}
            onCheckedChange={(checked) => showArchived.set(checked)}
            accessibilityLabel="Show archived threads"
          />
        }
      />
      <ToneListCell
        testID="settings-confirm-delete-row"
        title="Confirm before delete"
        description="Ask for confirmation before deleting a thread and its local transcript."
        wrap
        trailing={
          <ToneSwitch
            testID="settings-confirm-delete"
            checked={confirmDelete()}
            onCheckedChange={(checked) => setConfirmDelete(checked)}
            accessibilityLabel="Confirm before delete"
          />
        }
      />
    </ToneListGroup>
  );
}

function AppearanceSection() {
  return (
    <View style={{ gap: 24 }}>
      <ToneListGroup testID="settings-theme-group" title="Theme">
        <ToneListCell
          testID="settings-theme-row"
          title="Color theme"
          description="Choose Light, Dark or follow the system appearance."
          wrap
          trailing={
            <ToneSegmentedControl
              testID="settings-theme"
              options={THEME_OPTIONS}
              value={themePreference()}
              onChange={(value) => setThemePreference(value)}
              size="sm"
              variant="track"
              accessibilityLabel="Theme"
            />
          }
        />
        <ToneListCell
          testID="settings-canvas-row"
          title="Canvas"
          description="Background palette for the whole window."
          wrap
          trailing={
            <ToneSegmentedControl
              testID="settings-canvas"
              options={CANVAS_OPTIONS}
              value={uiCanvas()}
              onChange={(value) => setUiCanvas(value)}
              size="sm"
              variant="track"
              accessibilityLabel="Canvas"
            />
          }
        />
        <ToneListCell
          testID="settings-accent-row"
          title="Accent color"
          description="Color used for selected controls, focus and highlights."
          wrap
          trailing={
            <ToneSegmentedControl
              testID="settings-accent"
              options={ACCENT_OPTIONS}
              value={uiAccent()}
              onChange={(value) => setUiAccent(value)}
              size="sm"
              variant="track"
              accessibilityLabel="Accent color"
            />
          }
        />
      </ToneListGroup>

      <ToneListGroup testID="settings-type-group" title="Typography">
        <ToneListCell
          testID="settings-font-size-row"
          title="Font size"
          description="Base size for text and controls, from 12 to 20."
          wrap
          trailing={
            <ToneFontSizeControl
              testID="settings-font-size"
              variant="stepper"
              size={Number(uiFontSize())}
              steps={FONT_STEPS}
              onChange={(value) => setUiFontSize(String(value) as ToneFontSize)}
              accessibilityLabel="Font size"
            />
          }
        />
        <ToneListCell
          testID="settings-font-weight-row"
          title="Font weight"
          description="Weight scale for interface text."
          wrap
          trailing={
            <ToneSegmentedControl
              testID="settings-font-weight"
              options={FONT_WEIGHT_OPTIONS}
              value={uiFontWeight()}
              onChange={(value) => setUiFontWeight(value)}
              size="sm"
              variant="track"
              accessibilityLabel="Font weight"
            />
          }
        />
      </ToneListGroup>

      <ToneListGroup testID="settings-shape-group" title="Spacing and shape">
        <ToneListCell
          testID="settings-density-row"
          title="Density"
          description="Spacing used by controls, rows, padding and section gaps."
          wrap
          trailing={
            <ToneDensityToggle
              testID="settings-density"
              density={uiDensity()}
              onChange={(value) => setUiDensity(value)}
              size="sm"
              accessibilityLabel="Density"
            />
          }
        />
        <ToneListCell
          testID="settings-radius-row"
          title="Corner radius"
          description="Roundness of buttons, fields, cards and panels."
          wrap
          trailing={
            <ToneSegmentedControl
              testID="settings-radius"
              options={RADIUS_OPTIONS}
              value={uiRadius()}
              onChange={(value) => setUiRadius(value)}
              size="sm"
              variant="track"
              accessibilityLabel="Corner radius"
            />
          }
        />
        <ToneListCell
          testID="settings-markdown-density-row"
          title="Reply density"
          description="Line height, block spacing and reading width of Markdown replies."
          wrap
          trailing={
            <ToneDensityToggle
              testID="settings-markdown-density"
              density={markdownDensity()}
              onChange={(value) => setMarkdownDensity(value)}
              size="sm"
              accessibilityLabel="Reply density"
            />
          }
        />
      </ToneListGroup>

      <ToneListGroup testID="settings-motion-group" title="Motion">
        <ToneListCell
          testID="settings-motion-row"
          title="Interface motion"
          description="Use full animations, reduced transitions or switch motion off."
          wrap
          trailing={
            <ToneSegmentedControl
              testID="settings-motion"
              options={MOTION_OPTIONS}
              value={uiMotion()}
              onChange={(value) => setUiMotion(value)}
              size="sm"
              variant="track"
              accessibilityLabel="Interface motion"
            />
          }
        />
      </ToneListGroup>
    </View>
  );
}

function ModelsSection() {
  const update = (patch: Partial<DraftPicks>): void => {
    rememberDraftPick(patch);
    applyDraftPicksToDraft();
  };
  const picks = resolvedPicks;

  const setModel = (value: string | null): void => {
    const model = value || null;
    update({ model, effort: effortForModel(models(), model, draftPicks().effort) });
  };

  const setEffort = (value: string | null): void => {
    update({ effort: value || null });
  };

  return (
    <ToneListGroup testID="settings-models-group" title="New thread defaults">
      <ToneListCell
        testID="settings-default-model-row"
        title="Default model"
        description="Model used when a new thread starts."
        wrap
        trailing={
          <View style={{ width: 220 }}>
            <ToneSelect
              testID="settings-default-model"
              options={modelOptions()}
              value={picks().model ?? ""}
              onChange={(event) => setModel(event.value)}
              size="sm"
              accessibilityLabel="Default model"
            />
          </View>
        }
      />
      <ToneListCell
        testID="settings-default-effort-row"
        title="Default reasoning effort"
        description="Reasoning effort used when a new thread starts."
        wrap
        trailing={
          <View style={{ width: 220 }}>
            <ToneSelect
              testID="settings-default-effort"
              options={effortOptions()}
              value={picks().effort ?? ""}
              onChange={(event) => setEffort(event.value)}
              size="sm"
              accessibilityLabel="Default reasoning effort"
            />
          </View>
        }
      />
      <ToneListCell
        testID="settings-default-tool-row"
        title="Default code mode"
        description="Code mode used when a new thread starts."
        wrap
        trailing={
          <View style={{ width: 220 }}>
            <ToneSelect
              testID="settings-default-tool"
              options={TOOL_OPTIONS}
              value={picks().tool ?? ""}
              onChange={(event) => update({ tool: event.value || null })}
              size="sm"
              accessibilityLabel="Default code mode"
            />
          </View>
        }
      />
      <ToneListCell
        testID="settings-default-window-row"
        title="Default context window"
        description="Context window override applied to new threads."
        wrap
        trailing={
          <View style={{ width: 220 }}>
            <ToneSelect
              testID="settings-default-window"
              options={CONTEXT_WINDOW_OPTIONS}
              value={picks().contextWindow === null ? "" : String(picks().contextWindow)}
              onChange={(event) => update({ contextWindow: event.value || null })}
              size="sm"
              accessibilityLabel="Default context window"
            />
          </View>
        }
      />
    </ToneListGroup>
  );
}

function KeyboardSection() {
  return (
    <ToneListGroup testID="settings-keyboard-group" title="Global shortcuts">
      <ToneListCell
        testID="settings-shortcut-new-thread"
        title="New thread"
        trailing={<ToneKbd keys={keymap.label("mod+n").split("+")} size="sm" />}
      />
      <ToneListCell
        testID="settings-shortcut-toggle-inspector"
        title="Toggle inspector"
        trailing={<ToneKbd keys={keymap.label("mod+b").split("+")} size="sm" />}
      />
      <ToneListCell
        testID="settings-shortcut-palette"
        title="Command palette"
        trailing={<ToneKbd keys={keymap.label("mod+k").split("+")} size="sm" />}
      />
      <ToneListCell
        testID="settings-shortcut-theme"
        title="Toggle light / dark"
        trailing={<ToneKbd keys={keymap.label("mod+shift+l").split("+")} size="sm" />}
      />
    </ToneListGroup>
  );
}

/** Full-page settings view, opened from the sidebar or command palette. */
export function Settings() {
  const query = signal("");
  if (!settingsOpen()) return null;

  const filteredGroups = (): ToneSidebarNavGroup[] => {
    const needle = query().trim().toLowerCase();
    const items = SECTIONS.filter(
      (section) => !needle || section.label.toLowerCase().includes(needle),
    ).map((section) => ({
      id: section.id,
      label: section.label,
      icon: section.icon as never,
    }));
    return items.length > 0 ? [{ items }] : [];
  };

  const active = () => SECTION_BY_ID.get(settingsSection()) ?? SECTIONS[0];

  return (
    <View
      testID="settings-page"
      style={{
        flex: 1,
        minWidth: 0,
        minHeight: 0,
        flexDirection: "row",
        backgroundColor: "transparent",
      }}
    >
      <View
        testID="settings-sidebar"
        style={{
          width: 232,
          flexShrink: 0,
          flexDirection: "column",
          paddingHorizontal: 10,
          paddingTop: 10,
          paddingBottom: 10,
          gap: 8,
        }}
      >
        <ToneButton
          testID="settings-close"
          icon="arrow-left"
          variant="ghost"
          size="sm"
          label="Back to app"
          onPress={() => setSettingsOpen(false)}
          style={{ alignSelf: "flex-start" }}
        />
        <ToneInput
          testID="settings-search"
          value={query()}
          onChange={(event) => query.set(event.value)}
          placeholder="Search"
          leadingIcon="search"
          size="sm"
          clearable
          onClear={() => query.set("")}
          accessibilityLabel="Search settings"
        />
        <ToneScrollArea padding={0} style={{ flex: 1, minHeight: 0 }}>
          {filteredGroups().length === 0 ? (
            <View style={{ paddingTop: 12 }}>
              <ToneEmptyState
                compact
                icon="search"
                title="No matching settings"
                description="Try a different search."
              />
            </View>
          ) : (
            <ToneSidebarNav
              testID="settings-nav"
              groups={filteredGroups()}
              activeId={settingsSection()}
              onSelect={(id) => setSettingsSection(id)}
              ariaLabel="Settings sections"
            />
          )}
        </ToneScrollArea>
      </View>

      <ToneCard
        testID="settings-main"
        variant="raised"
        padding={0}
        style={{
          flex: 1,
          minWidth: 0,
          minHeight: 0,
          marginLeft: 8,
          overflow: "hidden",
        }}
      >
        <ToneScrollArea padding={0} style={{ flex: 1, minHeight: 0 }}>
          <View
            testID="settings-content"
            style={{
              paddingHorizontal: 32,
              paddingTop: 28,
              paddingBottom: 40,
              maxWidth: 760,
              width: "100%",
            }}
          >
            <View style={{ paddingBottom: 24 }}>
              <TonePageHeader
                testID="settings-header"
                title={active().label}
                meta={active().subtitle}
                bordered={false}
              />
            </View>
            {settingsSection() === "appearance" ? (
              <AppearanceSection />
            ) : settingsSection() === "models" ? (
              <ModelsSection />
            ) : settingsSection() === "keyboard" ? (
              <KeyboardSection />
            ) : (
              <GeneralSection />
            )}
          </View>
        </ToneScrollArea>
      </ToneCard>
    </View>
  );
}
