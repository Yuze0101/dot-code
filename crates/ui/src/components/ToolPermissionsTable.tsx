import { Text, View } from "nsh";
import {
  Badge,
  Checkbox,
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from "nsh-glyph";
import { read, type Readable } from "./shared";

export type PermissionEffect = "allow" | "ask" | "deny";

export interface ToolPermissionRow {
  tool: string;
  label: string;
  dangerous?: boolean;
  effect: PermissionEffect;
  locked?: boolean;
  lockedReason?: string | null;
  saving?: boolean;
  error?: string | null;
}

export interface ToolPermissionsTableProps {
  rows: Readable<ToolPermissionRow[]>;
  onChange?: (tool: string, effect: PermissionEffect) => void;
}

const EFFECTS: PermissionEffect[] = ["allow", "ask", "deny"];

function effectSymbol(effect: PermissionEffect): string {
  switch (effect) {
    case "allow":
      return "[OK]";
    case "ask":
      return "[?]";
    case "deny":
      return "[!]";
  }
}

function effectLabel(effect: PermissionEffect): string {
  switch (effect) {
    case "allow":
      return "allow";
    case "ask":
      return "ask";
    case "deny":
      return "deny";
  }
}

export function ToolPermissionsTable(props: ToolPermissionsTableProps) {
  const rows = () => read(props.rows);
  const disabledReason = (row: ToolPermissionRow) => {
    if (row.locked === true) {
      return row.lockedReason ?? "由企业策略锁定";
    }
    if (row.saving === true) {
      return "保存中…";
    }
    if (props.onChange === undefined) {
      return "宿主未提供权限回调";
    }
    return null;
  };

  return (
    <View testID="tool-permissions-table" class="flex w-full min-w-0 flex-col gap-2">
      <If when={rows().length === 0}>
        <View class="flex w-full min-w-0 flex-col gap-1 border-t border-b border-border px-1 py-2">
          <Text class="font-mono text-[11px] text-foreground">
            没有可配置的工具
          </Text>
          <Text class="font-mono text-[11px] text-muted-foreground">
            宿主未提供工具权限清单；不会显示假表。
          </Text>
        </View>
      </If>

      <If when={rows().length > 0}>
        <View class="flex w-full min-w-0 flex-col gap-1">
          <Text class="font-mono text-[11px] text-muted-foreground">
            行=工具域，列=权限；更改即时生效
          </Text>
          <View class="w-full min-w-0">
            <Table
              accessibilityLabel="工具权限矩阵"
              class="w-full min-w-0"
              style={{ borderWidth: 0, backgroundColor: "transparent" }}
            >
              <TableHeader style={{ backgroundColor: "transparent" }}>
                <TableRow>
                  <TableHead text="工具域" style={{ borderRightWidth: 0 }} />
                  <TableHead text="允许" style={{ borderRightWidth: 0 }}>
                    <Text class="ml-1 font-mono text-[11px] text-muted-foreground">
                      [OK]
                    </Text>
                  </TableHead>
                  <TableHead text="询问" style={{ borderRightWidth: 0 }}>
                    <Text class="ml-1 font-mono text-[11px] text-muted-foreground">
                      [?]
                    </Text>
                  </TableHead>
                  <TableHead text="拒绝" style={{ borderRightWidth: 0 }}>
                    <Text class="ml-1 font-mono text-[11px] text-muted-foreground">
                      [!]
                    </Text>
                  </TableHead>
                </TableRow>
              </TableHeader>
              <TableBody>
                {rows().map((row) => (
                  <TableRow class={row.locked === true ? "flex-wrap opacity-40" : "flex-wrap"}>
                    <TableCell style={{ borderRightWidth: 0 }}>
                      <View class="flex min-w-0 flex-col gap-1 py-1">
                        <View class="flex min-w-0 flex-row flex-wrap items-center gap-1.5">
                          <Text class="font-mono text-[11px] text-muted-foreground">
                            {row.tool}
                          </Text>
                          <Text class="font-mono text-xs font-bold text-foreground">
                            {row.label}
                          </Text>
                          <If when={row.dangerous === true}>
                            <Badge label="[!] 危险" variant="outline" />
                          </If>
                        </View>
                        <If when={row.dangerous === true && row.effect === "allow"}>
                          <Text class="font-mono text-[11px] text-destructive">
                            [!] 已允许危险域操作，策略由宿主执行
                          </Text>
                        </If>
                        <If when={row.saving === true}>
                          <Text class="font-mono text-[11px] text-primary">
                            [~] 保存中…
                          </Text>
                        </If>
                        <If when={(row.error ?? "").length > 0}>
                          <Text class="font-mono text-[11px] text-destructive">
                            {`[ERR] ${row.error ?? ""} · 已回滚到原值`}
                          </Text>
                        </If>
                        <If when={disabledReason(row) !== null}>
                          <Text class="font-mono text-[11px] text-muted-foreground">
                            {`不可用 · ${disabledReason(row)}`}
                          </Text>
                        </If>
                      </View>
                    </TableCell>
                    {EFFECTS.map((effect) => (
                      <TableCell style={{ borderRightWidth: 0 }}>
                        <View class="flex min-h-9 min-w-[88px] flex-row items-center gap-1.5">
                          <Text class="font-mono text-[11px] text-muted-foreground">
                            {effectSymbol(effect)}
                          </Text>
                          <Checkbox
                            label={effectLabel(effect)}
                            checked={row.effect === effect}
                            disabled={disabledReason(row) !== null}
                            accessibilityLabel={`${row.label}：${effectLabel(effect)}`}
                            accessibilityHint={
                              disabledReason(row) ?? undefined
                            }
                            onCheckedChange={(event) => {
                              if (
                                event.checked &&
                                disabledReason(row) === null
                              ) {
                                props.onChange?.(row.tool, effect);
                              }
                            }}
                          />
                        </View>
                      </TableCell>
                    ))}
                  </TableRow>
                ))}
              </TableBody>
            </Table>
          </View>
        </View>
      </If>
    </View>
  );
}
