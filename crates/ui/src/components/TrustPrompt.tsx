import { Text, View } from "nsh";
import { Badge, Button, NoticeBanner } from "nsh-glyph";
import { read, type Readable } from "./shared";

export type TrustPromptState = "pending" | "submitting" | "trusted" | "revoked";

export interface TrustPromptProps {
  projectPath: Readable<string>;
  projectName?: Readable<string | null>;
  state?: Readable<TrustPromptState>;
  error?: Readable<string | null>;
  compact?: boolean;
  onTrust?: () => void;
  onDecline?: () => void;
  onCancel?: () => void;
  onRevoke?: () => void;
  onTrustAgain?: () => void;
}

export function TrustPrompt(props: TrustPromptProps) {
  const state = () => read(props.state ?? "pending");
  const name = () => read(props.projectName ?? null) || read(props.projectPath);
  const error = () => read(props.error ?? null);
  const compact = props.compact === true;

  return (
    <View testID="trust-prompt" class="flex w-full min-w-0 flex-col gap-2">
      <If
        when={
          state() === "trusted"
        }
      >
        <View class="flex w-full min-w-0 flex-row flex-wrap items-center gap-2 border-l-2 border-l-primary bg-card px-3 py-2">
          <Badge label="[OK] TRUSTED" variant="accent" />
          <Text class="min-w-0 flex-1 truncate font-mono text-xs font-bold text-foreground">
            {`Project instructions enabled · ${name()}`}
          </Text>
          <If when={props.onRevoke !== undefined}>
            <Button
              label="REVOKE"
              variant="ghost"
              size="xs"
              accessibilityLabel="Revoke project trust"
              onPress={props.onRevoke}
            />
          </If>
        </View>
      </If>

      <If when={state() === "revoked"}>
        <View class="flex w-full min-w-0 flex-row flex-wrap items-center gap-2 border-l-2 border-l-border bg-card px-3 py-2">
          <Badge label="UNTRUSTED" variant="outline" dot />
          <Text class="min-w-0 flex-1 truncate font-mono text-xs text-muted-foreground">
            {`Project instructions and skills stay off · ${name()}`}
          </Text>
          <Button
            label="TRUST AGAIN"
            variant="outline"
            size="xs"
            accessibilityLabel="Trust project again"
            onPress={props.onTrustAgain}
          />
        </View>
      </If>

      <If when={compact && (state() === "pending" || state() === "submitting")}>
        <View class="flex w-full min-w-0 flex-col gap-2 border-l-2 border-l-primary bg-card px-3 py-2">
          <Text class="min-w-0 truncate font-mono text-xs font-bold text-foreground">
            {`Trust ${name()}?`}
          </Text>
          <View class="flex w-full min-w-0 flex-row flex-wrap items-center gap-1">
            <Button
              label={state() === "submitting" ? "Saving..." : "Trust"}
              size="xs"
              loading={state() === "submitting"}
              disabled={state() === "submitting"}
              accessibilityLabel="Trust project and continue"
              onPress={props.onTrust}
            />
            <Button
              label="Do not trust"
              variant="outline"
              size="xs"
              disabled={state() === "submitting"}
              accessibilityLabel="Do not trust project"
              onPress={props.onDecline}
            />
          </View>
        </View>
      </If>

      <If when={!compact && (state() === "pending" || state() === "submitting")}>
        <View class="flex w-full min-w-0 flex-col gap-2 border-l-2 border-l-primary bg-card px-3 py-2">
          <View class="flex w-full min-w-0 flex-row flex-wrap items-center gap-2">
            <Text class="font-mono text-xs font-bold text-foreground">
              {`Trust ${name()}?`}
            </Text>
            <Badge label="PROJECT INSTRUCTIONS" variant="outline" />
          </View>
          <Text class="font-mono text-[13px] leading-relaxed text-muted-foreground">
            Trust enables this project's AGENTS.md instructions, project skills, and project
            commands for Dot Code sessions.
          </Text>
          <View class="flex w-full min-w-0 flex-col gap-1">
            <Text class="font-mono text-[11px] text-foreground">[+] AGENTS.md</Text>
            <Text class="font-mono text-[11px] text-foreground">[+] .dot-code/skills</Text>
            <Text class="font-mono text-[11px] text-foreground">[+] project command discovery</Text>
          </View>
          <Text class="font-mono text-[11px] text-muted-foreground">
            :: trust controls what Dot Code reads; it does not restrict Bash
          </Text>
          <View class="flex w-full min-w-0 flex-row flex-wrap items-center gap-2">
            <Button
              label={state() === "submitting" ? "Saving trust..." : "Trust and continue"}
              size="sm"
              loading={state() === "submitting"}
              disabled={state() === "submitting"}
              accessibilityLabel="Trust project and continue"
              onPress={props.onTrust}
            />
            <Button
              label="Do not trust"
              variant="outline"
              size="sm"
              disabled={state() === "submitting"}
              accessibilityLabel="Do not trust project"
              onPress={props.onDecline}
            />
            <Button
              label="Cancel"
              variant="ghost"
              size="sm"
              disabled={state() === "submitting"}
              accessibilityLabel="Cancel trust prompt"
              onPress={props.onCancel}
            />
          </View>
        </View>
      </If>

      <If when={error() !== null}>
        <NoticeBanner
          tone="danger"
          title="TRUST UPDATE FAILED"
          body={error() ?? ""}
          accessibilityLabel="Trust update failed"
        />
      </If>
    </View>
  );
}
