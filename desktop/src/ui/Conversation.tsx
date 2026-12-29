import { computed, Text, View } from "nsh";
import {
  ToneAlert,
  ToneBadge,
  ToneButton,
  ToneDropdownMenu,
  ToneInlineEdit,
  type ToneMenuItem,
} from "nsh-tone";
import { baseName } from "../model/sessions";
import {
  activeSessionId,
  archiveSession,
  cancelJob,
  clearActiveContext,
  removeSession,
  renameActive,
  restoreActiveContext,
  sessionBusy,
  sessionCwd,
  sessionError,
  sessionJobs,
  sessionPeerAlerts,
  sessionStreaming,
  sessionTitle,
  sessions,
} from "../store/session";
import { Thread } from "./Thread";
import { Composer } from "./Composer";
import { borderSubtle, ink, inkMuted } from "./theme";
import { HEADER_HEIGHT } from "./layout";

const workspaceLine = (): string => {
  const cwd = sessionCwd();
  return cwd ? baseName(cwd) + " · " + cwd : "No workspace";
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
          if (id) void removeSession(id);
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
  return (
    <View
      testID="conversation-header"
      style={{
        flexDirection: "row",
        alignItems: "center",
        flexWrap: "wrap",
        gap: 8,
        minHeight: HEADER_HEIGHT,
        paddingHorizontal: 24,
        paddingVertical: 6,
        borderBottomWidth: 1,
        borderBottomColor: borderSubtle(),
      }}
    >
      <View style={{ flex: 1, minWidth: 180, gap: 1 }}>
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
        <Text style={{ fontSize: 12, color: inkMuted(), numberOfLines: 1 }}>
          {workspaceLine()}
        </Text>
      </View>
      <View style={{ flexDirection: "row", alignItems: "center", gap: 6 }}>
        {sessionBusy() ? (
          <ToneBadge
            testID="turn-status"
            label={sessionStreaming() ? "Working" : "Running"}
            tone="accent"
            dot
            size="sm"
          />
        ) : null}
        <ThreadMenu />
      </View>
    </View>
  );
}

function JobsStrip() {
  const jobs = () => sessionJobs();
  if (jobs().length === 0) return null;
  return (
    <View
      testID="jobs-strip"
      style={{
        flexDirection: "row",
        alignItems: "center",
        flexWrap: "wrap",
        gap: 8,
        paddingHorizontal: 24,
        paddingVertical: 8,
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
          <View
            style={{
              flexDirection: "row",
              alignItems: "center",
              gap: 4,
              maxWidth: 280,
            }}
          >
            <Text
              style={{ fontSize: 12, color: ink(), numberOfLines: 1 }}
            >
              {job().command}
            </Text>
            <ToneButton
              testID={"cancel-job-" + job().id}
              variant="ghost"
              size="icon-xs"
              icon="x"
              accessibilityLabel={"Cancel job " + job().id}
              onPress={() => void cancelJob(job().id)}
            />
          </View>
        )}
      </Each>
    </View>
  );
}

function PeerAlerts() {
  const alerts = () => sessionPeerAlerts();
  if (alerts().length === 0) return null;
  return (
    <View style={{ paddingHorizontal: 24, paddingTop: 8 }}>
      <ToneAlert testID="peer-alerts" tone="info" title="Peer messages">
        {alerts().slice(-3).join(" · ")}
      </ToneAlert>
    </View>
  );
}

/** Conversation column: compact header, jobs strip, thread and composer. */
export function Conversation() {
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
      <PeerAlerts />
      <Thread />
      <Composer />
    </View>
  );
}
