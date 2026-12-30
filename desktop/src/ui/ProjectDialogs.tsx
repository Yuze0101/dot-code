import { FileDialog } from "nsh/desktop";
import {
  ToneButton,
  ToneConfirmDialog,
  ToneDialog,
  ToneField,
  ToneInput,
  ToneInputGroup,
  ToneInputGroupButton,
} from "nsh-tone";
import { messageOf } from "../model/protocol";
import {
  addProject,
  closeProjectDialog,
  projectDialog,
  projectDialogBusy,
  projectDialogError,
  projectDraft,
  removeProject,
  renameProject,
} from "../store/projects";

/** Add / rename / remove dialogs for sidebar projects. */
export function ProjectDialogs() {
  const state = () => projectDialog();
  const mode = () => state()?.mode ?? null;
  const renameTarget = () => {
    const current = state();
    return current?.mode === "rename" ? current.project : null;
  };
  const removeTarget = () => {
    const current = state();
    return current?.mode === "remove" ? current.project : null;
  };

  const submitAdd = async (): Promise<void> => {
    const path = projectDraft().trim();
    if (!path || projectDialogBusy()) return;
    await addProject(path);
  };

  const browseFolder = async (): Promise<void> => {
    try {
      const directory = projectDraft().trim();
      const picked = await FileDialog.openFolder({
        title: "Add project",
        directory: directory || null,
      });
      if (!picked) return;
      projectDraft.set(picked);
      if (projectDialogError()) projectDialogError.set("");
    } catch (error) {
      projectDialogError.set(messageOf(error));
    }
  };

  const submitRename = async (): Promise<void> => {
    const project = renameTarget();
    const name = projectDraft().trim();
    if (!project || !name || projectDialogBusy()) return;
    await renameProject(project.id, name);
  };

  const confirmRemove = async (): Promise<void> => {
    const project = removeTarget();
    if (!project || projectDialogBusy()) return;
    await removeProject(project.id);
  };

  return (
    <>
      <ToneDialog
        testID="add-project-dialog"
        open={mode() === "add"}
        title="Add project"
        description="Enter a folder path to keep its threads together in the sidebar."
        onOpenChange={(event) => {
          if (!event.open) closeProjectDialog();
        }}
        footer={
          <>
            <ToneButton
              testID="add-project-cancel"
              variant="ghost"
              label="Cancel"
              disabled={projectDialogBusy()}
              onPress={closeProjectDialog}
            />
            <ToneButton
              testID="add-project-submit"
              label="Add project"
              loading={projectDialogBusy()}
              disabled={projectDraft().trim().length === 0}
              onPress={() => void submitAdd()}
            />
          </>
        }
      >
        <ToneField
          testID="add-project-field"
          label="Folder path"
          error={projectDialogError() || null}
        >
          <ToneInputGroup invalid={Boolean(projectDialogError())}>
            <ToneInput
              testID="add-project-path"
              value={projectDraft()}
              onChange={(event) => {
                projectDraft.set(event.value);
                if (projectDialogError()) projectDialogError.set("");
              }}
              onSubmit={() => void submitAdd()}
              placeholder="~/code/my-project"
              accessibilityLabel="Folder path"
              autoFocus
              selectTextOnFocus
            />
            <ToneInputGroupButton
              testID="add-project-browse"
              align="inline-end"
              icon="folder"
              label="Browse…"
              onPress={() => void browseFolder()}
            />
          </ToneInputGroup>
        </ToneField>
      </ToneDialog>

      <ToneDialog
        testID="rename-project-dialog"
        open={mode() === "rename"}
        title="Rename project"
        description="Change the name shown in the sidebar. The folder stays the same."
        onOpenChange={(event) => {
          if (!event.open) closeProjectDialog();
        }}
        footer={
          <>
            <ToneButton
              testID="rename-project-cancel"
              variant="ghost"
              label="Cancel"
              disabled={projectDialogBusy()}
              onPress={closeProjectDialog}
            />
            <ToneButton
              testID="rename-project-save"
              label="Save"
              loading={projectDialogBusy()}
              disabled={projectDraft().trim().length === 0}
              onPress={() => void submitRename()}
            />
          </>
        }
      >
        <ToneInput
          testID="rename-project-input"
          label="Project name"
          value={projectDraft()}
          onChange={(event) => {
            projectDraft.set(event.value);
            if (projectDialogError()) projectDialogError.set("");
          }}
          onSubmit={() => void submitRename()}
          placeholder="Project name"
          error={projectDialogError() || null}
          autoFocus
          selectTextOnFocus
        />
      </ToneDialog>

      <ToneConfirmDialog
        testID="remove-project-dialog"
        open={mode() === "remove"}
        title="Remove project?"
        description={
          removeTarget()
            ? `Remove "${removeTarget()!.name}" from the sidebar. The folder and its threads are kept.`
            : undefined
        }
        confirmLabel="Remove"
        cancelLabel="Cancel"
        destructive
        loading={projectDialogBusy()}
        onCancel={closeProjectDialog}
        onConfirm={() => void confirmRemove()}
        onOpenChange={(event) => {
          if (!event.open && event.reason !== "confirm") closeProjectDialog();
        }}
      />
    </>
  );
}
