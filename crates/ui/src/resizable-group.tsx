import type { JSX } from "nsh";
import { platform, signal, Text, View } from "nsh";
import { ResizablePanelGroup } from "nsh/base";

const GROUP =
  "flex h-full min-h-0 min-w-0 w-full overflow-hidden bg-background focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring";
const HANDLE =
  "flex items-center justify-center bg-border hover:bg-primary hover:text-primary-foreground active:bg-primary active:text-primary-foreground focus-visible:bg-primary focus-visible:text-primary-foreground";
const READOUT =
  "whitespace-nowrap border border-primary bg-background px-1 font-mono text-[11px] font-bold tabular-nums text-accent-foreground";
const GRIP_FRAME = "group flex h-7 w-3.5 items-center justify-center";
const GRIP_GRID = "flex flex-col gap-0.5";
const GRIP_ROW = "flex flex-row gap-0.5";
const GRIP_DOT =
  "size-0.5 shrink-0 bg-muted-foreground group-hover:bg-primary group-hover:text-primary-foreground group-active:bg-primary group-active:text-primary-foreground";

function widthLabel(width: number): string {
  if (platform.idiom === "terminal") {
    const columns = Math.max(1, Math.round(width / 8));
    return `⟨ ${columns}col ⟩`;
  }
  return `⟨ ${Math.round(width)}px ⟩`;
}

function matrixGrip(): JSX.Element {
  const rows = [0, 1, 2, 3];
  const columns = [0, 1];
  return (
    <View class={GRIP_FRAME} accessibilityElementsHidden={true}>
      <View class={GRIP_GRID}>
        {rows.map(() => (
          <View class={GRIP_ROW}>
            {columns.map(() => (
              <View class={GRIP_DOT} />
            ))}
          </View>
        ))}
      </View>
    </View>
  );
}

export function WorkspaceResizableGroup(props: {
  label: string;
  step: number;
  width: () => number;
  enabled: () => boolean;
  onStep: (delta: number) => void;
  onEdge: (start: boolean) => void;
  class?: string;
  children?: JSX.Element;
}) {
  const focused = signal(false);
  return (
    <View
      class={`${GROUP} ${props.class ?? ""}`}
      role="group"
      accessibilityLabel={props.label}
      focusable={props.enabled()}
      captureKeys={focused() ? ["left", "right", "home", "end"] : "none"}
      onFocus={() => focused.set(true)}
      onBlur={() => focused.set(false)}
      onKeyDown={(event) => {
        if (event.isComposing || !focused() || !props.enabled()) {
          return;
        }
        if (event.key === "Home") {
          props.onEdge(true);
        } else if (event.key === "End") {
          props.onEdge(false);
        } else if (event.key === "ArrowLeft") {
          props.onStep(-props.step);
        } else if (event.key === "ArrowRight") {
          props.onStep(props.step);
        }
      }}
    >
      <ResizablePanelGroup
        axis="horizontal"
        handleClass={HANDLE}
        handleAccessibilityLabel={props.label}
        renderHandle={(handle) => (
          <If
            when={handle.state === "dragging" || focused()}
            else={matrixGrip()}
          >
            <Text class={READOUT}>{widthLabel(props.width())}</Text>
          </If>
        )}
      >
        {props.children}
      </ResizablePanelGroup>
    </View>
  );
}
