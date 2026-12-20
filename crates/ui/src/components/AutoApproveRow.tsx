import { signal, Text, View } from "nsh";
import { Badge, Switch } from "nsh-glyph";
import { read, type Readable } from "./shared";

export interface AutoApproveItem {
  id: string;
  label: string;
  description: string;
  enabled: boolean;
  dangerous?: boolean;
  disabled?: boolean;
  disabledReason?: string | null;
  saving?: boolean;
  error?: string | null;
  conflict?: string | null;
}

export interface AutoApproveRowProps {
  items: Readable<AutoApproveItem[]>;
  canEdit?: Readable<boolean>;
  onToggle?: (id: string, enabled: boolean) => void;
  onRejectDangerous?: (id: string, reason: string) => void;
}

export function AutoApproveRow(props: AutoApproveRowProps) {
  const items = () => read(props.items);
  const canEdit = () => read(props.canEdit ?? true);
  const rejected = signal<string | null>(null);
  const rejectionReason =
    "危险操作永不受自动批准影响，始终弹出 ApprovalCard 等待你确认。";

  return (
    <View
      testID="auto-approve-row"
      class="flex w-full min-w-0 flex-col bg-background text-foreground"
    >
      <View class="flex w-full min-w-0 flex-row flex-wrap items-baseline justify-between gap-2 border-b border-border pb-2">
        <Text class="font-mono text-[11px] font-bold text-muted-foreground">
          :: 自动批准
        </Text>
        <Text class="font-mono text-[11px] text-muted-foreground">
          默认全部先问 · 开关即时保存
        </Text>
      </View>

      <If when={items().length === 0}>
        <Text class="px-1 py-3 font-mono text-[11px] text-muted-foreground">
          NO AUTO-APPROVE CATEGORIES
        </Text>
      </If>

      <View class="flex w-full min-w-0 flex-col">
        {items().map((item) => {
          const off = !canEdit() || item.disabled === true || item.saving === true;
          const showRejected = rejected() === item.id;
          return (
            <View
              testID={`auto-approve-${item.id}`}
              class={`flex w-full min-w-0 flex-col gap-1 border-b border-l-2 px-2 py-2 last:border-b-0 ${
                item.dangerous === true
                  ? "border-l-destructive"
                  : "border-l-transparent"
              }`}
            >
              <View class="flex w-full min-w-0 flex-row flex-wrap items-center gap-3">
                <View class="flex min-w-0 flex-1 flex-col gap-0.5">
                  <View class="flex min-w-0 flex-row flex-wrap items-center gap-1.5">
                    <If when={item.dangerous === true}>
                      <Text class="font-mono text-[11px] font-bold text-destructive">
                        [!]
                      </Text>
                    </If>
                    <Text class="min-w-0 font-mono text-[13px] font-bold text-foreground">
                      {item.label}
                    </Text>
                    <If when={item.dangerous === true}>
                      <Badge label="危险操作" variant="destructive" />
                    </If>
                    <If when={item.saving === true}>
                      <Text class="font-mono text-[11px] text-muted-foreground">
                        [~] 保存中...
                      </Text>
                    </If>
                  </View>
                  <Text class="font-mono text-[13px] leading-snug text-muted-foreground">
                    {item.description}
                  </Text>
                </View>
                <View class="shrink-0">
                  <Switch
                    checked={item.dangerous === true ? false : item.enabled}
                    label={null}
                    accessibilityLabel={`切换 ${item.label} 自动批准`}
                    disabled={item.dangerous === true ? !canEdit() : off}
                    onCheckedChange={(event) => {
                      if (item.dangerous === true) {
                        if (event.checked) {
                          rejected.set(item.id);
                          props.onRejectDangerous?.(item.id, rejectionReason);
                        }
                        return;
                      }
                      if (!event.checked && !item.enabled) {
                        return;
                      }
                      rejected.set(null);
                      props.onToggle?.(item.id, event.checked);
                    }}
                  />
                </View>
              </View>
              <If when={(item.disabledReason ?? "").length > 0}>
                <Text class="font-mono text-[11px] text-muted-foreground">
                  {`已禁用 · ${item.disabledReason}`}
                </Text>
              </If>
              <If when={(item.conflict ?? "").length > 0}>
                <Text class="font-mono text-[11px] text-primary">
                  {`[!] ${item.conflict}`}
                </Text>
              </If>
              <If when={(item.error ?? "").length > 0}>
                <Text class="font-mono text-[11px] font-bold text-destructive">
                  {`[ERR] ${item.error} · 已回滚`}
                </Text>
              </If>
              <If when={showRejected}>
                <Text class="font-mono text-[11px] font-bold text-destructive">
                  {`[!] 已拒绝：${rejectionReason}`}
                </Text>
              </If>
            </View>
          );
        })}
      </View>

      <If when={!canEdit()}>
        <Text class="px-2 pt-2 font-mono text-[11px] text-muted-foreground">
          自动批准不可编辑：当前为只读或宿主未提供自动批准回调。
        </Text>
      </If>

      <Text class="border-t border-border px-2 pt-2 font-mono text-[11px] leading-relaxed text-muted-foreground">
        :: 危险操作（rm、git push --force、写项目外路径）永不受自动批准影响，始终弹
        ApprovalCard
      </Text>
    </View>
  );
}
