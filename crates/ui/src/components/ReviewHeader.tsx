import { cleanup, signal, Text, View } from "nsh";
import { t } from "nsh/i18n";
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
        return {
          label: t("components.review_header.mergeable"),
          variant: "accent" as const,
        };
      case "conflict":
        return {
          label: t("components.review_header.conflict"),
          variant: "destructive" as const,
        };
      case "checking":
        return {
          label: t("components.review_header.checking"),
          variant: "outline" as const,
        };
      case "unknown":
        return {
          label: t("components.review_header.unknown"),
          variant: "outline" as const,
        };
    }
  };
  const checksBadge = () => {
    const checks = view()?.checks;
    if (!checks || checks.state === "none" || checks.total === 0) {
      return null;
    }
    if (checks.state === "failed") {
      return {
        label:
          (checks.failedName ?? "").length > 0
            ? t("components.review_header.checks_failed_with_name", {
                passed: checks.passed,
                total: checks.total,
                name: checks.failedName ?? "",
              })
            : t("components.review_header.checks_failed_count", {
                passed: checks.passed,
                total: checks.total,
                failed: checks.total - checks.passed,
              }),
        variant: "destructive" as const,
      };
    }
    if (checks.state === "running") {
      return {
        label: t("components.review_header.checks_running", {
          passed: checks.passed,
          total: checks.total,
        }),
        variant: "outline" as const,
      };
    }
    return {
      label: t("components.review_header.checks_passed", {
        passed: checks.passed,
        total: checks.total,
      }),
      variant: "accent" as const,
    };
  };
  const openDisabled = () =>
    view()?.readOnly === true ||
    props.onOpen === undefined ||
    (view()?.url ?? "").length === 0;
  const openReason = () => {
    if (view()?.readOnly === true) {
      return t("components.review_header.read_only");
    }
    if (props.onOpen === undefined) {
      return t("components.review_header.no_open_callback");
    }
    if ((view()?.url ?? "").length === 0) {
      return t("components.review_header.no_pr_link");
    }
    return null;
  };
  const copyDisabled = () =>
    view()?.readOnly === true ||
    props.onCopyLink === undefined ||
    (view()?.url ?? "").length === 0;
  const copyReason = () => {
    if (view()?.readOnly === true) {
      return t("components.review_header.read_only");
    }
    if (props.onCopyLink === undefined) {
      return t("components.review_header.no_copy_callback");
    }
    if ((view()?.url ?? "").length === 0) {
      return t("components.review_header.no_pr_link");
    }
    return null;
  };

  return (
    <View testID="review-header" class="flex w-full min-w-0 flex-col">
      <If when={view() === null}>
        <View class="flex w-full min-w-0 flex-row items-center gap-2 border-t border-b border-border px-1 py-2">
          <Text class="font-mono text-[11px] text-muted-foreground">
            {t("components.review_header.no_linked_pr")}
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
                {t("components.review_header.read_only")}
              </Text>
            </If>
            <If when={view()?.readOnly !== true}>
              <Button
                label={t("components.review_header.open_pr")}
                variant="outline"
                size="xs"
                icon="external-link"
                disabled={openDisabled()}
                accessibilityLabel={t("components.review_header.open_pr")}
                accessibilityHint={openReason() ?? undefined}
                onPress={props.onOpen}
              />
              <Button
                label={t("components.review_header.copy_link")}
                variant="ghost"
                size="xs"
                icon="copy"
                disabled={copyDisabled()}
                accessibilityLabel={t("components.review_header.copy_pr_link_accessible")}
                accessibilityHint={copyReason() ?? undefined}
                onPress={copyLink}
              />
            </If>
            <If when={copied()}>
              <Text class="font-mono text-[11px] font-bold text-primary">
                {t("components.review_header.copied")}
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
