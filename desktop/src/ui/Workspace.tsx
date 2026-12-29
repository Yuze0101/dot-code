import { computed, View, windowSize } from "nsh";
import { ToneSplitPane, useToneMetrics } from "nsh-tone";
import { Conversation } from "./Conversation";
import { WorkbenchContent } from "./Workbench";
import { panelOpen, panelWidth, setPanelOpen, sidebarPinned } from "../store/ui";
import {
  PANEL_GAP,
  SIDEBAR_WIDTH,
  WINDOW_GUTTER,
  WORKBENCH_DEFAULT_WIDTH,
  WORKBENCH_MAX_WIDTH,
  WORKBENCH_MIN_WIDTH,
} from "./layout";
import { borderSubtle, raisedSurface } from "./theme";

function clampWidth(value: number): number {
  return Math.max(WORKBENCH_MIN_WIDTH, Math.min(WORKBENCH_MAX_WIDTH, Math.round(value)));
}

/**
 * Main area: a ToneSplitPane between the conversation and the inspector.
 * The split supplies the draggable divider, handle grip and keyboard stepping;
 * the inspector's collapse/expand is driven by `panelOpen`, so the split's own
 * arrows and restore pill are hidden and the grip appears on hover.
 */
export function Workspace() {
  const metrics = useToneMetrics();
  const radius = () => metrics().radii.lg;
  const containerWidth = computed(() =>
    Math.max(
      1,
      windowSize().width -
        WINDOW_GUTTER * 2 -
        (sidebarPinned() ? SIDEBAR_WIDTH + PANEL_GAP : 0),
    ),
  );
  const ratio = computed(() => 1 - panelWidth() / containerWidth());
  const defaultRatio = computed(
    () => 1 - WORKBENCH_DEFAULT_WIDTH / containerWidth(),
  );

  return (
    <View
      testID="workspace-card"
      style={{
        flex: 1,
        minWidth: 0,
        minHeight: 0,
        backgroundColor: raisedSurface(),
        borderWidth: 1,
        borderColor: borderSubtle(),
        borderRadius: radius(),
        overflow: "hidden",
      }}
    >
      <ToneSplitPane
        testID="workspace-split"
        ratio={ratio()}
        defaultRatio={defaultRatio()}
        onRatioChange={(next) => {
          const width = containerWidth() * (1 - next);
          if (Math.abs(width - panelWidth()) >= 1) panelWidth.set(clampWidth(width));
        }}
        collapsed={panelOpen() ? null : "second"}
        onCollapsedChange={(next) => setPanelOpen(next !== "second")}
        showCollapseButtons={false}
        showRestore={false}
        showHandleOnHover
        minFirstPx={280}
        minSecondPx={WORKBENCH_MIN_WIDTH}
        stackBelow={0}
        locale="en"
        style={{
          flex: 1,
          minHeight: 0,
          backgroundColor: "transparent",
          borderWidth: 0,
          borderRadius: 0,
        }}
        firstStyle={{ backgroundColor: "transparent" }}
        secondStyle={{ backgroundColor: "transparent" }}
        first={<Conversation />}
        second={<WorkbenchContent />}
      />
    </View>
  );
}
