import { colorScheme, setColorScheme, signal, View, type JSX } from "nsh";
import {
  ToneButton,
  ToneEmptyState,
  ToneInput,
  ToneLabel,
  TonePageHeader,
  ToneScrollArea,
  ToneSegmentedControl,
  ToneSelect,
  ToneSeparator,
  ToneSidebarNav,
  ToneSwitch,
  type ToneSidebarNavGroup,
} from "nsh-tone";
import { effortLevels, modelLabel } from "../model/models";
import { models } from "../store/catalog";
import { draftPicks, rememberDraftPick } from "../store/settings";
import {
  setSettingsOpen,
  setSettingsSection,
  setSidebarPinned,
  settingsOpen,
  settingsSection,
  showArchived,
  sidebarPinned,
} from "../store/ui";
import { borderSubtle, raisedSurface } from "./theme";

const THEME_OPTIONS = [
  { value: "light", label: "Light" },
  { value: "dark", label: "Dark" },
] as const;

interface SectionMeta {
  id: string;
  label: string;
  icon: string;
  subtitle: string;
  group: string;
}

const SECTIONS: SectionMeta[] = [
  {
    id: "general",
    label: "General",
    icon: "sliders-horizontal",
    subtitle: "Sidebar and thread list preferences",
    group: "Application",
  },
  {
    id: "appearance",
    label: "Appearance",
    icon: "sun-moon",
    subtitle: "Theme used by the desktop window",
    group: "Application",
  },
  {
    id: "models",
    label: "Models",
    icon: "cpu",
    subtitle: "Defaults for new threads and reasoning effort",
    group: "Coding",
  },
];

const SECTION_BY_ID = new Map(SECTIONS.map((section) => [section.id, section]));

/** A setting row: title and description on the left, control on the right. */
function SettingRow(props: {
  testID?: string;
  title: string;
  description?: string;
  children?: JSX.Element;
}) {
  return (
    <View
      testID={props.testID}
      style={{
        flexDirection: "row",
        alignItems: "center",
        justifyContent: "space-between",
        gap: 24,
        paddingVertical: 14,
      }}
    >
      <View style={{ flex: 1, minWidth: 0, gap: 3 }}>
        <ToneLabel label={props.title} size="md" />
        {props.description ? (
          <ToneLabel label={props.description} size="sm" tone="muted" />
        ) : null}
      </View>
      {props.children ? (
        <View style={{ flexShrink: 0, alignItems: "flex-end" }}>
          {props.children}
        </View>
      ) : null}
    </View>
  );
}

function SettingGroup(props: { title: string; children: JSX.Element | JSX.Element[] }) {
  return (
    <View style={{ gap: 0 }}>
      <View style={{ paddingBottom: 6 }}>
        <ToneLabel label={props.title} size="md" />
      </View>
      <ToneSeparator testID="settings-group-rule" tone="subtle" />
      {props.children}
    </View>
  );
}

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

function effortOptions() {
  return [
    { value: "", label: "Default" },
    ...effortLevels(models(), draftPicks().model).map((level) => ({
      value: level,
      label: level,
    })),
  ];
}

function GeneralSection() {
  return (
    <SettingGroup title="Sidebar and threads">
      <SettingRow
        testID="settings-pin-sidebar-row"
        title="Pin sidebar open"
        description="Keep the thread list visible. When off, hover the sidebar button to peek."
      >
        <ToneSwitch
          testID="settings-pin-sidebar"
          checked={sidebarPinned()}
          onCheckedChange={(checked) => setSidebarPinned(checked)}
          accessibilityLabel="Pin sidebar open"
        />
      </SettingRow>
      <ToneSeparator tone="subtle" />
      <SettingRow
        testID="settings-show-archived-row"
        title="Show archived threads"
        description="List archived threads under the archived group in the sidebar."
      >
        <ToneSwitch
          testID="settings-show-archived"
          checked={showArchived()}
          onCheckedChange={(checked) => showArchived.set(checked)}
          accessibilityLabel="Show archived threads"
        />
      </SettingRow>
    </SettingGroup>
  );
}

function AppearanceSection() {
  return (
    <SettingGroup title="Theme">
      <SettingRow
        testID="settings-theme-row"
        title="Color theme"
        description="Choose the theme used by the desktop window."
      >
        <ToneSegmentedControl
          testID="settings-theme"
          options={THEME_OPTIONS}
          value={colorScheme()}
          onChange={(value) => setColorScheme(value)}
          size="sm"
          variant="track"
          accessibilityLabel="Theme"
        />
      </SettingRow>
    </SettingGroup>
  );
}

function ModelsSection() {
  const setModel = (value: string | null): void => {
    const model = value || null;
    const levels = effortLevels(models(), model);
    const current = draftPicks().effort;
    const effort = current && levels.includes(current) ? current : null;
    rememberDraftPick({ model, effort });
  };

  const setEffort = (value: string | null): void => {
    rememberDraftPick({ effort: value || null });
  };

  return (
    <SettingGroup title="New thread defaults">
      <SettingRow
        testID="settings-default-model-row"
        title="Default model"
        description="Model used when a new thread starts."
      >
        <View style={{ width: 220 }}>
          <ToneSelect
            testID="settings-default-model"
            options={modelOptions()}
            value={draftPicks().model ?? ""}
            onChange={(event) => setModel(event.value)}
            size="sm"
            accessibilityLabel="Default model"
          />
        </View>
      </SettingRow>
      <ToneSeparator tone="subtle" />
      <SettingRow
        testID="settings-default-effort-row"
        title="Default reasoning effort"
        description="Reasoning effort used when a new thread starts."
      >
        <View style={{ width: 220 }}>
          <ToneSelect
            testID="settings-default-effort"
            options={effortOptions()}
            value={draftPicks().effort ?? ""}
            onChange={(event) => setEffort(event.value)}
            size="sm"
            accessibilityLabel="Default reasoning effort"
          />
        </View>
      </SettingRow>
    </SettingGroup>
  );
}

function SectionContent(props: { id: string }) {
  if (props.id === "appearance") return <AppearanceSection />;
  if (props.id === "models") return <ModelsSection />;
  return <GeneralSection />;
}

/** Full-page settings view, opened from the sidebar or command palette. */
export function Settings() {
  const query = signal("");
  if (!settingsOpen()) return null;

  const filteredGroups = (): ToneSidebarNavGroup[] => {
    const needle = query().trim().toLowerCase();
    const itemsByGroup = new Map<string, ToneSidebarNavGroup["items"] extends ReadonlyArray<infer T> ? T[] : never>();
    for (const section of SECTIONS) {
      if (needle && !section.label.toLowerCase().includes(needle)) continue;
      const item = { id: section.id, label: section.label, icon: section.icon as never };
      const list = itemsByGroup.get(section.group) ?? [];
      list.push(item);
      itemsByGroup.set(section.group, list);
    }
    const groups: ToneSidebarNavGroup[] = [];
    for (const [label, items] of itemsByGroup) groups.push({ label, items });
    return groups;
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
        backgroundColor: raisedSurface(),
        borderWidth: 1,
        borderColor: borderSubtle(),
        borderRadius: 12,
        overflow: "hidden",
      }}
    >
      <View
        testID="settings-sidebar"
        style={{
          width: 240,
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

      <View
        testID="settings-main"
        style={{
          flex: 1,
          minWidth: 0,
          minHeight: 0,
          marginTop: 2,
          marginBottom: 2,
          marginRight: 2,
          borderRadius: 10,
          borderWidth: 1,
          borderColor: borderSubtle(),
          backgroundColor: raisedSurface(),
          overflow: "hidden",
        }}
      >
        <ToneScrollArea padding={0} style={{ flex: 1, minHeight: 0 }}>
          <View
            testID="settings-content"
            style={{
              paddingHorizontal: 48,
              paddingTop: 32,
              paddingBottom: 48,
              maxWidth: 860,
              width: "100%",
            }}
          >
            <View style={{ paddingBottom: 28 }}>
              <TonePageHeader
                testID="settings-header"
                title={active().label}
                meta={active().subtitle}
                bordered={false}
              />
            </View>
            <SectionContent id={active().id} />
          </View>
        </ToneScrollArea>
      </View>
    </View>
  );
}
