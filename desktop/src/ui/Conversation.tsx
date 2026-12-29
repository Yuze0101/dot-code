import { Text, View } from "nsh";
import {
  ToneAlert,
  ToneBadge,
  ToneButton,
  ToneDropdownMenu,
  ToneInlineEdit,
  ToneThinkingShimmer,
  ToneToolCallCard,
  type ToneMenuItem,
} from "nsh-tone";
import { baseName } from "../model/sessions";
import {
  activeSessionId,
  archiveSession,
  cancelJob,
  clearActiveContext,
  connection,
  renameActive,
  restoreActiveContext,
  sessionBusy,
  sessionCwd,
  sessionError,
  sessionJobs,
  sessionLoading,
  sessionRows,
  sessionStreaming,
  sessionTitle,
  sessions,
} from "../store/session";
import { requestDeleteSession } from "./DeleteConfirm";
import { Thread } from "./Thread";
import { Composer } from "./Composer";
import { borderSubtle, inkMuted } from "./theme";
import { HEADER_HEIGHT } from "./layout";

const workspaceName = (): string => {
  const cwd = sessionCwd();
  return cwd ? baseName(cwd) : "No workspace";
};

function ThreadMenu() {
  const items = (): ToneMenuItem[] => {
    const id = activeSessionId();
    const archived = sessions().find((item) => item.id === id)?.archived ?? false;
    return [
      {
        id: "archive",
        label: archived ? "Unarchive thread" : "Archive thread",
        icon: "archive",
        disabled: !id,
        onSelect: () => {
          if (id) void archiveSession(id, !archived);
        },
      },
      {
        id: "restore-context",
        label: "Restore context",
        icon: "refresh-cw",
        disabled: !id,
        onSelect: () => void restoreActiveContext(),
      },
      {
        id: "clear-context",
        label: "Clear context",
        icon: "sliders-horizontal",
        disabled: !id,
        onSelect: () => void clearActiveContext(),
      },
      { id: "sep", type: "separator" },
      {
        id: "delete",
        label: "Delete thread",
        icon: "trash",
        destructive: true,
        disabled: !id,
        onSelect: () => {
          if (id) requestDeleteSession(id);
        },
      },
    ];
  };
  return (
    <ToneDropdownMenu
      testID="thread-menu"
      trigger={
        <ToneButton
          testID="thread-actions"
          variant="ghost"
          size="icon-sm"
          icon="settings"
          accessibilityLabel="Thread actions"
        />
      }
      items={items()}
      placement="bottom"
      align="end"
    />
  );
}

function Header() {
  const status = () => {
    if (!sessionBusy()) return undefined;
    return sessionStreaming() ? (
      <ToneThinkingShimmer testID="turn-status" text="Working" />
    ) : (
      <ToneBadge testID="turn-status" label="Running" tone="accent" dot size="sm" />
    );
  };
  return (
    <View
      testID="conversation-header"
      style={{
        flexDirection: "row",
        alignItems: "center",
        gap: 12,
        minHeight: HEADER_HEIGHT,
        paddingHorizontal: 24,
        paddingVertical: 6,
      }}
    >
      <View
        style={{
          flex: 1,
          minWidth: 0,
          flexDirection: "row",
          alignItems: "center",
          gap: 8,
        }}
      >
        <View
          style={{
            flexShrink: 1,
            minWidth: 0,
            flexDirection: "row",
            alignItems: "center",
          }}
        >
          <ToneInlineEdit
            testID="session-title"
            value={sessionTitle()}
            size="lg"
            onSave={(value) => {
              void renameActive(value);
            }}
            showControls={false}
            showEditIcon
            submitOnEnter
            selectAllOnFocus
            accessibilityLabel="Rename thread"
          />
        </View>
        {status()}
        <Text
          style={{
            fontSize: 14,
            color: inkMuted(),
            flexShrink: 0,
            maxWidth: 260,
            numberOfLines: 1,
          }}
        >
          {workspaceName()}
        </Text>
      </View>
      <ThreadMenu />
    </View>
  );
}

function JobsStrip() {
  const jobs = () => sessionJobs();
  return (
    <If when={jobs().length > 0}>
      {() => (
    <View
      testID="jobs-strip"
      style={{
        flexDirection: "row",
        alignItems: "center",
        flexWrap: "wrap",
        gap: 8,
        paddingHorizontal: 24,
        paddingVertical: 6,
        borderBottomWidth: 1,
        borderBottomColor: borderSubtle(),
      }}
    >
      <ToneBadge
        testID="jobs-count"
        label={jobs().length + (jobs().length === 1 ? " job" : " jobs")}
        tone="accent"
        dot
        size="sm"
      />
      <Each of={jobs()} key={(job) => String(job.id)}>
        {(job) => (
          <View testID={"job-" + job().id} style={{ width: 360, maxWidth: "100%" }}>
            <ToneToolCallCard
              kind="terminal"
              toolName="job"
              title={job().command}
              status="running"
              command={job().command}
              durationMs={(job().elapsed_s ?? 0) * 1000}
              onCancel={() => void cancelJob(job().id)}
            />
          </View>
        )}
      </Each>
    </View>
      )}
    </If>
  );
}

/** Conversation column: compact header, jobs strip, thread and composer. */
export function Conversation() {
  const empty = () =>
    sessionRows().length === 0 &&
    !sessionLoading() &&
    !sessionError() &&
    connection().status === "ready";
  return (
    <View style={{ flex: 1, minWidth: 0, minHeight: 0, flexDirection: "column" }}>
      <Header />
      <JobsStrip />
      {sessionError() ? (
        <View style={{ paddingHorizontal: 24, paddingTop: 8 }}>
          <ToneAlert
            testID="session-error"
            tone="destructive"
            dismissible
            onDismiss={() => sessionError.set("")}
          >
            {sessionError()}
          </ToneAlert>
        </View>
      ) : null}
      <View
        style={{
          flex: 1,
          minHeight: 0,
          flexDirection: "column",
          justifyContent: empty() ? "center" : "flex-start",
        }}
      >
        <Thread fill={!empty()} />
        <Composer />
      </View>
    </View>
  );
}
