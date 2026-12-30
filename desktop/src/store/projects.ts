import { signal } from "nsh";
import type { Project } from "../model/types";
import { messageOf } from "../model/protocol";
import * as daemon from "./daemon";

/** Registered project folders in sidebar order. */
export const projects = signal<Project[]>([]);
export const projectsError = signal("");

export type ProjectDialogState =
  | { mode: "add" }
  | { mode: "rename"; project: Project }
  | { mode: "remove"; project: Project }
  | null;

/** Which project dialog is open (shared by the sidebar and command palette). */
export const projectDialog = signal<ProjectDialogState>(null);
export const projectDraft = signal("");
export const projectDialogError = signal("");
export const projectDialogBusy = signal(false);

/** Trim the daemon's JSON-RPC prefix so dialog errors read cleanly. */
function projectError(error: unknown): string {
  return messageOf(error).replace(/^daemon error -?\d+: /, "");
}

export async function loadProjects(): Promise<void> {
  try {
    projects.set(await daemon.listProjects());
    projectsError.set("");
  } catch (error) {
    projectsError.set(projectError(error));
  }
}

export function openAddProjectDialog(): void {
  projectDraft.set("");
  projectDialogError.set("");
  projectDialogBusy.set(false);
  projectDialog.set({ mode: "add" });
}

export function openRenameProjectDialog(project: Project): void {
  projectDraft.set(project.name);
  projectDialogError.set("");
  projectDialogBusy.set(false);
  projectDialog.set({ mode: "rename", project });
}

export function openRemoveProjectDialog(project: Project): void {
  projectDialogError.set("");
  projectDialogBusy.set(false);
  projectDialog.set({ mode: "remove", project });
}

export function closeProjectDialog(): void {
  if (projectDialogBusy()) return;
  projectDialog.set(null);
}

export async function addProject(path: string): Promise<Project | null> {
  projectDialogBusy.set(true);
  projectDialogError.set("");
  try {
    const project = await daemon.addProject(path);
    await loadProjects();
    projectDialog.set(null);
    return project;
  } catch (error) {
    projectDialogError.set(projectError(error));
    return null;
  } finally {
    projectDialogBusy.set(false);
  }
}

export async function renameProject(id: string, name: string): Promise<Project | null> {
  projectDialogBusy.set(true);
  projectDialogError.set("");
  try {
    const project = await daemon.renameProject(id, name);
    await loadProjects();
    projectDialog.set(null);
    return project;
  } catch (error) {
    projectDialogError.set(projectError(error));
    return null;
  } finally {
    projectDialogBusy.set(false);
  }
}

export async function removeProject(id: string): Promise<boolean> {
  projectDialogBusy.set(true);
  projectDialogError.set("");
  try {
    await daemon.removeProject(id);
    await loadProjects();
    projectDialog.set(null);
    return true;
  } catch (error) {
    projectDialogError.set(projectError(error));
    return false;
  } finally {
    projectDialogBusy.set(false);
  }
}

/** Register an existing folder from a sidebar group without a dialog. */
export async function addProjectQuietly(path: string): Promise<void> {
  try {
    await daemon.addProject(path);
    await loadProjects();
  } catch (error) {
    projectsError.set(projectError(error));
  }
}
