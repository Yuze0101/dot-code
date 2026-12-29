import { signal } from "nsh";
import { ToneConfirmDialog } from "nsh-tone";
import { removeSession } from "../store/session";
import { confirmDelete } from "../store/settings";

/** Thread waiting for delete confirmation, when Confirm before delete is on. */
export const pendingDeleteId = signal<string | null>(null);

/** Delete a thread now, or ask for confirmation first. */
export function requestDeleteSession(sessionId: string): void {
  if (confirmDelete()) pendingDeleteId.set(sessionId);
  else void removeSession(sessionId);
}

/** Global delete confirmation dialog rendered by the app shell. */
export function DeleteConfirmDialog() {
  return (
    <ToneConfirmDialog
      testID="delete-confirm"
      open={pendingDeleteId() !== null}
      title="Delete thread?"
      description="This removes the thread and its local transcript. This cannot be undone."
      confirmLabel="Delete"
      cancelLabel="Cancel"
      destructive
      onCancel={() => pendingDeleteId.set(null)}
      onConfirm={() => {
        const target = pendingDeleteId();
        pendingDeleteId.set(null);
        if (target) void removeSession(target);
      }}
      onOpenChange={(event) => {
        if (!event.open && event.reason !== "confirm") pendingDeleteId.set(null);
      }}
    />
  );
}
