import { Text, View } from "nsh";
import { t } from "nsh/i18n";
import { localizeHostMessage } from "../host-messages";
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
      return t("components.tool_permissions_table.effect_allow");
    case "ask":
      return t("components.tool_permissions_table.effect_ask");
    case "deny":
      return t("components.tool_permissions_table.effect_deny");
  }
}

export function ToolPermissionsTable(props: ToolPermissionsTableProps) {
  const rows = () => read(props.rows);
  const disabledReason = (row: ToolPermissionRow) => {
    if (row.locked === true) {
      return localizeHostMessage(
        row.lockedReason,
        t("components.tool_permissions_table.locked_by_policy"),
      );
    }
    if (row.saving === true) {
      return t("components.tool_permissions_table.saving");
    }
    if (props.onChange === undefined) {
      return t("components.tool_permissions_table.no_permission_callback");
    }
    return null;
  };

  return (
    <View testID="tool-permissions-table" class="flex w-full min-w-0 flex-col gap-2">
      <If when={rows().length === 0}>
        <View class="flex w-full min-w-0 flex-col gap-1 border-t border-b border-border px-1 py-2">
          <Text class="font-mono text-[11px] text-foreground">
            {t("components.tool_permissions_table.empty_title")}
          </Text>
          <Text class="font-mono text-[11px] text-muted-foreground">
            {t("components.tool_permissions_table.empty_description")}
          </Text>
        </View>
      </If>

      <If when={rows().length > 0}>
        <View class="flex w-full min-w-0 flex-col gap-1">
          <Text class="font-mono text-[11px] text-muted-foreground">
            {t("components.tool_permissions_table.table_hint")}
          </Text>
          <View class="w-full min-w-0">
            <Table
              accessibilityLabel={t(
                "components.tool_permissions_table.table_accessible",
              )}
              class="w-full min-w-0"
              style={{ borderWidth: 0, backgroundColor: "transparent" }}
            >
              <TableHeader style={{ backgroundColor: "transparent" }}>
                <TableRow>
                  <TableHead
                    text={t("components.tool_permissions_table.head_tool")}
                    style={{ borderRightWidth: 0 }}
                  />
                  <TableHead
                    text={t("components.tool_permissions_table.head_allow")}
                    style={{ borderRightWidth: 0 }}
                  >
                    <Text class="ml-1 font-mono text-[11px] text-muted-foreground">
                      [OK]
                    </Text>
                  </TableHead>
                  <TableHead
                    text={t("components.tool_permissions_table.head_ask")}
                    style={{ borderRightWidth: 0 }}
                  >
                    <Text class="ml-1 font-mono text-[11px] text-muted-foreground">
                      [?]
                    </Text>
                  </TableHead>
                  <TableHead
                    text={t("components.tool_permissions_table.head_deny")}
                    style={{ borderRightWidth: 0 }}
                  >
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
                            <Badge
                              label={t(
                                "components.tool_permissions_table.dangerous_badge",
                              )}
                              variant="outline"
                            />
                          </If>
                        </View>
                        <If when={row.dangerous === true && row.effect === "allow"}>
                          <Text class="font-mono text-[11px] text-destructive">
                            {t(
                              "components.tool_permissions_table.dangerous_allowed_warning",
                            )}
                          </Text>
                        </If>
                        <If when={row.saving === true}>
                          <Text class="font-mono text-[11px] text-primary">
                            {t(
                              "components.tool_permissions_table.saving_indicator",
                            )}
                          </Text>
                        </If>
                        <If when={(row.error ?? "").length > 0}>
                          <Text class="font-mono text-[11px] text-destructive">
                            {t(
                              "components.tool_permissions_table.error_rolled_back",
                              { error: localizeHostMessage(row.error) },
                            )}
                          </Text>
                        </If>
                        <If when={disabledReason(row) !== null}>
                          <Text class="font-mono text-[11px] text-muted-foreground">
                            {t(
                              "components.tool_permissions_table.unavailable_with_reason",
                              { reason: disabledReason(row) ?? "" },
                            )}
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
                            accessibilityLabel={t(
                              "components.tool_permissions_table.checkbox_accessible",
                              { label: row.label, effect: effectLabel(effect) },
                            )}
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
