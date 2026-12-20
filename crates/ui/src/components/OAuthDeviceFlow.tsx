import { effect, signal, Text, View } from "nsh";
import {
  Badge,
  Button,
  CodeText,
  Dialog,
  DialogBody,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
  NoticeBanner,
  ShimmerLabel,
} from "nsh-glyph";
import { formatClock, read, type Readable } from "./shared";

export type OAuthFlowState =
  | "ready"
  | "waiting"
  | "success"
  | "expired"
  | "denied"
  | "browserUnavailable";

export interface OAuthDeviceFlowProps {
  open?: Readable<boolean>;
  embedded?: Readable<boolean>;
  providerName: Readable<string>;
  state: Readable<OAuthFlowState>;
  verificationUrl?: Readable<string | null>;
  userCode?: Readable<string | null>;
  account?: Readable<string | null>;
  expiresAt?: Readable<number | null>;
  error?: Readable<string | null>;
  onOpenChange?: (open: boolean) => void;
  onOpenBrowser?: () => void;
  onCopyCode?: () => void;
  onCancel?: () => void;
  onRestart?: () => void;
  onDone?: () => void;
}

export function OAuthDeviceFlow(props: OAuthDeviceFlowProps) {
  const open = () => read(props.open ?? false);
  const embedded = () => read(props.embedded ?? false);
  const provider = () => read(props.providerName);
  const state = () => read(props.state);
  const url = () => read(props.verificationUrl ?? null);
  const code = () => read(props.userCode ?? null);
  const account = () => read(props.account ?? null);
  const expiresAt = () => read(props.expiresAt ?? null);
  const error = () => read(props.error ?? null);
  const now = signal(Date.now());
  effect(() => {
    const deadline = expiresAt();
    const current = state();
    if (
      deadline === null ||
      current === "success" ||
      current === "denied" ||
      current === "expired"
    ) {
      return;
    }
    const timer = setInterval(() => now.set(Date.now()), 1000);
    return () => clearInterval(timer);
  });

  const remaining = () => {
    const deadline = expiresAt();
    if (deadline === null) {
      return null;
    }
    return Math.max(0, Math.ceil((deadline - now()) / 1000));
  };

  const statusBadge = () => {
    switch (state()) {
      case "ready":
        return { label: "READY", variant: "outline" as const, dot: false };
      case "waiting":
        return { label: "WAITING", variant: "accent" as const, dot: true };
      case "success":
        return { label: "SIGNED IN", variant: "accent" as const, dot: false };
      case "expired":
        return { label: "EXPIRED", variant: "outline" as const, dot: true };
      case "denied":
        return { label: "DENIED", variant: "destructive" as const, dot: true };
      case "browserUnavailable":
        return { label: "MANUAL URL", variant: "outline" as const, dot: false };
    }
  };

  const content = () => {
    const badge = statusBadge();
    return (
      <View testID="oauth-device-flow" class="flex w-full min-w-0 flex-col gap-3">
        <View class="flex w-full min-w-0 flex-row flex-wrap items-center gap-2">
          <Text class="font-mono text-xs font-bold text-foreground">
            {provider()}
          </Text>
          <Badge label={badge.label} variant={badge.variant} dot={badge.dot} />
          <View class="flex-1" />
          <If when={remaining() !== null}>
            <Text class="font-mono text-[11px] tabular-nums text-muted-foreground">
              {remaining()! > 0
                ? `expires in ${remaining()}s`
                : "expired"}
            </Text>
          </If>
        </View>

        <If
          when={
            state() === "ready" ||
            state() === "waiting" ||
            state() === "browserUnavailable"
          }
        >
          <View class="flex w-full min-w-0 flex-col gap-2">
            <Text class="font-mono text-[11px] font-bold text-muted-foreground">
              1 · OPEN THIS LINK
            </Text>
            <If when={(url() ?? "").length > 0}>
              <View class="w-full min-w-0 border border-border bg-background p-2">
                <CodeText
                  text={url()}
                  selectable
                  wrap
                  accessibilityLabel="Authorization URL"
                  class="w-full text-[11px]"
                />
              </View>
            </If>
            <If when={(url() ?? "").length === 0}>
              <Text class="font-mono text-[11px] text-muted-foreground">
                Waiting for the host to provide an authorization URL.
              </Text>
            </If>
            <If when={url() !== null && props.onOpenBrowser !== undefined}>
              <View class="flex w-full min-w-0 flex-row flex-wrap items-center gap-2">
                <Button
                  label={
                    state() === "browserUnavailable"
                      ? "BROWSER UNAVAILABLE"
                      : "OPEN BROWSER"
                  }
                  variant="outline"
                  size="sm"
                  icon="link"
                  disabled={state() === "browserUnavailable"}
                  accessibilityLabel="Open browser for authorization"
                  onPress={props.onOpenBrowser}
                />
                <Text class="min-w-0 flex-1 font-mono text-[11px] text-muted-foreground">
                  {state() === "browserUnavailable"
                    ? "The browser cannot be opened automatically; use the URL or code manually."
                    : "The browser opens only when you press the button."}
                </Text>
              </View>
            </If>

            <Text class="font-mono text-[11px] font-bold text-muted-foreground">
              2 · ENTER THIS CODE
            </Text>
            <If when={(code() ?? "").length > 0}>
              <View class="flex w-full min-w-0 flex-row flex-wrap items-center gap-2 border border-border bg-card px-3 py-2">
                <Text
                  testID="oauth-user-code"
                  class="min-w-0 flex-1 truncate font-mono text-xl font-bold tracking-[0.22em] text-foreground"
                >
                  {code() ?? ""}
                </Text>
                <If when={props.onCopyCode !== undefined}>
                  <Button
                    label="COPY CODE"
                    variant="outline"
                    size="xs"
                    icon="copy"
                    accessibilityLabel="Copy verification code"
                    onPress={props.onCopyCode}
                  />
                </If>
              </View>
            </If>
            <If when={(code() ?? "").length === 0}>
              <Text class="font-mono text-[11px] text-muted-foreground">
                No one-time code was issued for this flow.
              </Text>
            </If>
            <If when={state() === "waiting"}>
              <ShimmerLabel
                label="Waiting for authorization"
                state="running"
                slowed
                accessibilityLabel="Waiting for authorization"
              />
            </If>
          </View>
        </If>

        <If when={state() === "success"}>
          <NoticeBanner
            tone="success"
            title="SIGN-IN COMPLETE"
            body={`Signed in${account() ? ` as ${account()}` : ""}${
              expiresAt() !== null ? ` · expires ${formatClock(new Date(expiresAt()!).toISOString())}` : ""
            }`}
            accessibilityLabel="Sign-in complete"
          />
        </If>

        <If when={state() === "expired"}>
          <NoticeBanner
            tone="warning"
            title="CODE EXPIRED"
            body="The verification window closed. Generate a fresh code to continue."
            accessibilityLabel="Authorization code expired"
          />
        </If>

        <If when={state() === "denied"}>
          <NoticeBanner
            tone="danger"
            title="AUTHORIZATION DENIED"
            body="The provider rejected the sign-in. You can try again with a new request."
            accessibilityLabel="Authorization denied"
          />
        </If>

        <If when={error() !== null}>
          <NoticeBanner
            tone="danger"
            title="SIGN-IN ERROR"
            body={error() ?? ""}
            accessibilityLabel="OAuth sign-in error"
          />
        </If>

        <View class="flex w-full min-w-0 flex-row flex-wrap items-center gap-2 border-t border-border pt-2">
          <If
            when={
              (state() === "ready" ||
                state() === "waiting" ||
                state() === "browserUnavailable") &&
              props.onCancel !== undefined
            }
          >
            <Button
              label="CANCEL"
              variant="ghost"
              size="sm"
              accessibilityLabel="Cancel OAuth sign-in"
              onPress={props.onCancel}
            />
          </If>
          <If
            when={
              (state() === "expired" ||
                state() === "denied" ||
                state() === "browserUnavailable") &&
              props.onRestart !== undefined
            }
          >
            <Button
              label="NEW CODE"
              variant="outline"
              size="sm"
              icon="refresh"
              accessibilityLabel="Generate a new sign-in request"
              onPress={props.onRestart}
            />
          </If>
          <If when={state() === "success" && props.onDone !== undefined}>
            <Button
              label="DONE"
              size="sm"
              accessibilityLabel="Finish OAuth sign-in"
              onPress={props.onDone}
            />
          </If>
        </View>
      </View>
    );
  };

  return (
    <If
      when={embedded()}
      else={
        <Dialog
          open={open()}
          onOpenChange={({ open: next }) => props.onOpenChange?.(next)}
        >
          <DialogContent showCloseButton={false} class="max-w-[640px]">
            <DialogHeader>
              <DialogTitle text={`Sign in to ${provider()}`} />
              <DialogDescription text="Complete the one-time device authorization to connect this account." />
            </DialogHeader>
            <DialogBody
              testID="oauth-device-panel"
              size="md"
              accessibilityLabel="OAuth device sign-in"
            >
              {content()}
            </DialogBody>
            <DialogFooter>
              <Button
                label="CLOSE"
                variant="ghost"
                size="sm"
                accessibilityLabel="Close OAuth sign-in"
                onPress={() => props.onOpenChange?.(false)}
              />
            </DialogFooter>
          </DialogContent>
        </Dialog>
      }
    >
      <View class="flex w-full min-w-0 flex-col">{content()}</View>
    </If>
  );
}
