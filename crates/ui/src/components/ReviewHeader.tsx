import { cleanup, signal, Text, View } from "nsh";
import { Badge, Button } from "nsh-glyph";
import { read, type Readable } from "./shared";

export interface ReviewChecksSummary {
  state: "passed" | "failed" | "running" | "none";
  passed: number;
  total: number;
  failedName?: string | null;
}

export interface ReviewHeaderView {
  number: number;
  title: string;
  author: string;
  headBranch: string;
  baseBranch: string;
  additions: number;
  deletions: number;
  mergeable: "mergeable" | "conflict" | "checking" | "unknown";
  checks: ReviewChecksSummary;
  url?: string | null;
  readOnly?: boolean;
}

export interface ReviewHeaderProps {
  view: Readable<ReviewHeaderView | null>;
  onOpen?: () => void;
  onCopyLink?: () => void;
}

export function ReviewHeader(props: ReviewHeaderProps) {
  const view = () => read(props.view);
  const copied = signal(false);
  let copyTimer: number | null = null;
  cleanup(() => {
    if (copyTimer !== null) {
      clearTimeout(copyTimer);
    }
  });
  const copyLink = () => {
    if (view()?.readOnly === true || props.onCopyLink === undefined) {
      return;
    }
    props.onCopyLink();
    copied.set(true);
    if (copyTimer !== null) {
      clearTimeout(copyTimer);
    }
    copyTimer = setTimeout(() => copied.set(false), 2000);
  };
  const mergeableBadge = () => {
    switch (view()?.mergeable ?? "unknown") {
      case "mergeable":
        return { label: "[OK] mergeable", variant: "accent" as const };
      case "conflict":
        return { label: "[!] 冲突", variant: "destructive" as const };
      case "checking":
        return { label: "[~] 检查中", variant: "outline" as const };
      case "unknown":
        return { label: "[i] 未知", variant: "outline" as const };
    }
  };
  const checksBadge = () => {
    const checks = view()?.checks;
    if (!checks || checks.state === "none" || checks.total === 0) {
      return null;
    }
    if (checks.state === "failed") {
      return {
        label: `[!] ${checks.passed}/${checks.total} 通过${
          (checks.failedName ?? "").length > 0
            ? ` · 失败 ${checks.failedName}`
            : ` · ${checks.total - checks.passed} 失败`
        }`,
        variant: "destructive" as const,
      };
    }
    if (checks.state === "running") {
      return {
        label: `[~] ${checks.passed}/${checks.total} 运行中`,
        variant: "outline" as const,
      };
    }
    return {
      label: `[OK] ${checks.passed}/${checks.total} 通过`,
      variant: "accent" as const,
    };
  };
  const openDisabled = () =>
    view()?.readOnly === true ||
    props.onOpen === undefined ||
    (view()?.url ?? "").length === 0;
  const openReason = () => {
    if (view()?.readOnly === true) {
      return "只读 · 无可用操作";
    }
    if (props.onOpen === undefined) {
      return "宿主未提供打开回调";
    }
    if ((view()?.url ?? "").length === 0) {
      return "PR 未提供链接";
    }
    return null;
  };
  const copyDisabled = () =>
    view()?.readOnly === true ||
    props.onCopyLink === undefined ||
    (view()?.url ?? "").length === 0;
  const copyReason = () => {
    if (view()?.readOnly === true) {
      return "只读 · 无可用操作";
    }
    if (props.onCopyLink === undefined) {
      return "宿主未提供复制回调";
    }
    if ((view()?.url ?? "").length === 0) {
      return "PR 未提供链接";
    }
    return null;
  };

  return (
    <View testID="review-header" class="flex w-full min-w-0 flex-col">
      <If when={view() === null}>
        <View class="flex w-full min-w-0 flex-row items-center gap-2 border-t border-b border-border px-1 py-2">
          <Text class="font-mono text-[11px] text-muted-foreground">
            未关联 PR
          </Text>
        </View>
      </If>
      <If when={view() !== null}>
        <View class="flex w-full min-w-0 flex-col gap-1.5 border-t border-b border-border px-1 py-2">
          <View class="flex w-full min-w-0 flex-row flex-wrap items-baseline gap-2">
            <Text class="shrink-0 font-mono text-[11px] font-bold text-muted-foreground">
              {`#${view()?.number ?? 0}`}
            </Text>
            <Text class="min-w-0 flex-1 font-mono text-[13px] font-bold leading-relaxed text-foreground">
              {view()?.title ?? ""}
            </Text>
          </View>
          <View class="flex w-full min-w-0 flex-row flex-wrap items-center gap-x-2 gap-y-1">
            <Text class="font-mono text-[11px] font-bold text-foreground">
              {`@${view()?.author ?? ""}`}
            </Text>
            <Text class="font-mono text-[11px] text-muted-foreground">
              {`${view()?.headBranch ?? ""} → ${view()?.baseBranch ?? ""}`}
            </Text>
            <Text class="font-mono text-[11px] tabular-nums text-primary">
              {`+${view()?.additions ?? 0}`}
            </Text>
            <Text class="font-mono text-[11px] tabular-nums text-destructive">
              {`−${view()?.deletions ?? 0}`}
            </Text>
          </View>
          <View class="flex w-full min-w-0 flex-row flex-wrap items-center gap-2">
            <Badge label={mergeableBadge().label} variant={mergeableBadge().variant} />
            <If when={checksBadge() !== null}>
              <Badge
                label={checksBadge()?.label ?? ""}
                variant={checksBadge()?.variant ?? "outline"}
              />
            </If>
            <View class="flex-1" />
            <If when={view()?.readOnly === true}>
              <Text class="font-mono text-[11px] text-muted-foreground">
                只读 · 无可用操作
              </Text>
            </If>
            <If when={view()?.readOnly !== true}>
              <Button
                label="打开 PR"
                variant="outline"
                size="xs"
                icon="external-link"
                disabled={openDisabled()}
                accessibilityLabel="打开 PR"
                accessibilityHint={openReason() ?? undefined}
                onPress={props.onOpen}
              />
              <Button
                label="复制链接"
                variant="ghost"
                size="xs"
                icon="copy"
                disabled={copyDisabled()}
                accessibilityLabel="复制 PR 链接"
                accessibilityHint={copyReason() ?? undefined}
                onPress={copyLink}
              />
            </If>
            <If when={copied()}>
              <Text class="font-mono text-[11px] font-bold text-primary">
                [OK] 已复制
              </Text>
            </If>
          </View>
          <If when={openReason() !== null || copyReason() !== null}>
            <Text class="font-mono text-[11px] text-muted-foreground">
              {[openReason(), copyReason()]
                .filter((part) => part !== null)
                .join(" · ")}
            </Text>
          </If>
        </View>
      </If>
    </View>
  );
}
