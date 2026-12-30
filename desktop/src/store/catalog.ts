import { signal } from "nsh";
import type {
  ContextSnapshot,
  JobOutput,
  ModelInfo,
  RestoredUsage,
  StatsSummary,
  WireJob,
  WorkspaceFileContent,
  WorkspaceFileNode,
  WorkspaceFiles,
} from "../model/types";
import { messageOf } from "../model/protocol";
import * as daemon from "./daemon";

/** Model catalog and per-session usage statistics. */
export const models = signal<ModelInfo[]>([]);
export const modelsError = signal("");
export const stats = signal<StatsSummary | null>(null);
/** Transcript context items for the Context inspector. */
export const contextSnapshot = signal<ContextSnapshot>({ items: [], tokens: 0 });
export const contextLoading = signal(false);
/** Managed jobs for the Jobs inspector (running + finished). */
export const jobList = signal<WireJob[]>([]);
export const jobsLoading = signal(false);
export const jobOutputs = signal<Record<number, JobOutput>>({});
/** Workspace file tree for the Files inspector. */
export const DEFAULT_FILES_DEPTH = 2;
export const workspaceFiles = signal<WorkspaceFiles>({ cwd: "", entries: [], truncated: false, depth: 0 });
export const workspaceFilesLoading = signal(false);
/** Extra depth slices fetched when expanding truncated folders. */
export const loadedWorkspaceSlices = signal<WorkspaceFileNode[]>([]);
/** Opened file contents for the Files inspector tabs. */
export const workspaceFileContents = signal<Record<string, WorkspaceFileContent>>({});
export const workspaceFileLoading = signal<Record<string, boolean>>({});
export const workspaceFileErrors = signal<Record<string, string>>({});

let statsGeneration = 0;
let contextGeneration = 0;
let jobsGeneration = 0;
let workspaceFilesGeneration = 0;
let workspaceFilesSessionId = "";
const workspaceSliceDepths = new Set<number>();

export async function loadModels(): Promise<void> {
  try {
    models.set(await daemon.listModels());
    modelsError.set("");
  } catch (error) {
    modelsError.set(messageOf(error));
  }
}

export async function loadStats(
  sessionId: string | null,
  onRestored?: (usage: RestoredUsage) => void,
): Promise<void> {
  const generation = ++statsGeneration;
  if (!sessionId) {
    stats.set(null);
    return;
  }
  try {
    const parsed = await daemon.fetchStats(sessionId);
    if (generation === statsGeneration) {
      stats.set(parsed.summary);
      if (parsed.usage) onRestored?.(parsed.usage);
    }
  } catch {
    if (generation === statsGeneration) stats.set(null);
  }
}

export function clearStats(): void {
  statsGeneration += 1;
  stats.set(null);
}

export async function loadContext(sessionId: string | null): Promise<void> {
  const generation = ++contextGeneration;
  if (!sessionId) {
    contextSnapshot.set({ items: [], tokens: 0 });
    contextLoading.set(false);
    return;
  }
  contextLoading.set(true);
  try {
    const snapshot = await daemon.fetchContext(sessionId);
    if (generation === contextGeneration) contextSnapshot.set(snapshot);
  } catch {
    if (generation === contextGeneration) contextSnapshot.set({ items: [], tokens: 0 });
  } finally {
    if (generation === contextGeneration) contextLoading.set(false);
  }
}

export function clearContext(): void {
  contextGeneration += 1;
  contextSnapshot.set({ items: [], tokens: 0 });
  contextLoading.set(false);
}

export async function loadJobs(sessionId: string | null): Promise<void> {
  const generation = ++jobsGeneration;
  if (!sessionId) {
    jobList.set([]);
    jobOutputs.set({});
    jobsLoading.set(false);
    return;
  }
  jobsLoading.set(true);
  try {
    const jobs = await daemon.fetchJobs(sessionId);
    if (generation === jobsGeneration) jobList.set(jobs);
  } catch {
    if (generation === jobsGeneration) jobList.set([]);
  } finally {
    if (generation === jobsGeneration) jobsLoading.set(false);
  }
}

export function clearJobs(): void {
  jobsGeneration += 1;
  jobList.set([]);
  jobOutputs.set({});
  jobsLoading.set(false);
}

export async function loadWorkspaceFiles(
  sessionId: string | null,
  depth = DEFAULT_FILES_DEPTH,
): Promise<void> {
  const generation = ++workspaceFilesGeneration;
  if (!sessionId) {
    workspaceFiles.set({ cwd: "", entries: [], truncated: false, depth: 0 });
    loadedWorkspaceSlices.set([]);
    workspaceSliceDepths.clear();
    workspaceFilesSessionId = "";
    workspaceFilesLoading.set(false);
    clearWorkspaceFileContents();
    return;
  }
  const reset = workspaceFilesSessionId !== sessionId;
  workspaceFilesSessionId = sessionId;
  if (reset) {
    loadedWorkspaceSlices.set([]);
    workspaceSliceDepths.clear();
    clearWorkspaceFileContents();
  }
  workspaceFilesLoading.set(true);
  try {
    const files = await daemon.fetchWorkspaceFiles(sessionId, depth);
    if (generation === workspaceFilesGeneration) workspaceFiles.set(files);
  } catch {
    if (generation === workspaceFilesGeneration) {
      workspaceFiles.set({ cwd: "", entries: [], truncated: false, depth: 0 });
    }
  } finally {
    if (generation === workspaceFilesGeneration) workspaceFilesLoading.set(false);
  }
}

/** Fetch one deeper slice of the current session's workspace tree on demand. */
export async function loadWorkspaceFilesDepth(depth: number): Promise<void> {
  const sessionId = workspaceFilesSessionId;
  if (!sessionId || workspaceSliceDepths.has(depth)) return;
  workspaceSliceDepths.add(depth);
  try {
    const files = await daemon.fetchWorkspaceFiles(sessionId, depth);
    if (workspaceFilesSessionId !== sessionId) return;
    const byPath = new Map<string, WorkspaceFileNode>();
    for (const entry of [...loadedWorkspaceSlices(), ...files.entries]) {
      byPath.set(entry.path, entry);
    }
    loadedWorkspaceSlices.set(Array.from(byPath.values()));
  } catch {
    workspaceSliceDepths.delete(depth);
  }
}

export function clearWorkspaceFileContents(): void {
  workspaceFileContents.set({});
  workspaceFileLoading.set({});
  workspaceFileErrors.set({});
}

export async function loadWorkspaceFileContent(
  sessionId: string,
  path: string,
): Promise<void> {
  if (workspaceFilesSessionId !== sessionId) return;
  if (workspaceFileContents()[path] || workspaceFileLoading()[path]) return;
  workspaceFileLoading.update((current) => ({ ...current, [path]: true }));
  workspaceFileErrors.update((current) => {
    if (!(path in current)) return current;
    const next = { ...current };
    delete next[path];
    return next;
  });
  try {
    const content = await daemon.fetchWorkspaceFile(sessionId, path);
    if (workspaceFilesSessionId !== sessionId) return;
    workspaceFileContents.update((current) => ({ ...current, [path]: content }));
  } catch (error) {
    if (workspaceFilesSessionId !== sessionId) return;
    workspaceFileErrors.update((current) => ({ ...current, [path]: messageOf(error) }));
  } finally {
    workspaceFileLoading.update((current) => {
      if (!(path in current)) return current;
      const next = { ...current };
      delete next[path];
      return next;
    });
  }
}

export function clearWorkspaceFiles(): void {
  workspaceFilesGeneration += 1;
  workspaceFiles.set({ cwd: "", entries: [], truncated: false, depth: 0 });
  loadedWorkspaceSlices.set([]);
  workspaceSliceDepths.clear();
  workspaceFilesSessionId = "";
  workspaceFilesLoading.set(false);
  clearWorkspaceFileContents();
}

export async function loadJobTail(sessionId: string, jobId: number): Promise<void> {
  try {
    const output = await daemon.fetchJobTail(sessionId, jobId);
    jobOutputs.update((current) => ({ ...current, [jobId]: output }));
  } catch {
    // A job whose output file was cleaned up stays selectable without a tail.
  }
}

export function modelInfo(id: string | null): ModelInfo | undefined {
  if (!id) return undefined;
  return models().find((item) => item.id === id);
}
