import { computed, View, windowSize } from "nsh";
import { ToneSplitPane } from "nsh-tone";
import { Conversation } from "./Conversation";
import { WorkbenchContent } from "./Workbench";
import { panelOpen, panelWidth, setPanelOpen } from "../store/ui";
import {
  SIDEBAR_WIDTH,
  WORKBENCH_DEFAULT_WIDTH,
  WORKBENCH_MAX_WIDTH,
  WORKBENCH_MIN_WIDTH,
} from "./layout";
import { panelSurface } from "./theme";

function clampWidth(value: number): number {
  return Math.max(WORKBENCH_MIN_WIDTH, Math.min(WORKBENCH_MAX_WIDTH, Math.round(value)));
}

/**
 * Main area: a ToneSplitPane between the conversation and a quiet Changes
 * pane. The split pane supplies the draggable divider, collapse button,
 * restore pill and keyboard stepping; LayoutAnimation animates the open/close
 * width change.
 */
export function Workspace() {
  const containerWidth = computed(() =>
    Math.max(1, windowSize().width - SIDEBAR_WIDTH),
  );
  const ratio = computed(() => 1 - panelWidth() / containerWidth());
  const defaultRatio = computed(
    () => 1 - WORKBENCH_DEFAULT_WIDTH / containerWidth(),
  );

  return (
    <View style={{ flex: 1, minWidth: 0, minHeight: 0 }}>
      <ToneSplitPane
        testID="workspace-split"
        ratio={ratio()}
        defaultRatio={defaultRatio()}
        onRatioChange={(next) => {
          const width = containerWidth() * (1 - next);
          if (Math.abs(width - panelWidth()) >= 1) panelWidth.set(clampWidth(width));
        }}
        collapsible="second"
        collapsed={panelOpen() ? null : "second"}
        onCollapsedChange={(next) => setPanelOpen(next !== "second")}
        minFirstPx={280}
        minSecondPx={WORKBENCH_MIN_WIDTH}
        secondLabel="Show changes"
        locale="en"
        style={{
          flex: 1,
          minHeight: 0,
          backgroundColor: "transparent",
          borderWidth: 0,
          borderRadius: 0,
        }}
        firstStyle={{ backgroundColor: "transparent" }}
        secondStyle={{ backgroundColor: panelSurface() }}
        first={<Conversation />}
        second={<WorkbenchContent />}
      />
    </View>
  );
}
