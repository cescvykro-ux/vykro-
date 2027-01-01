import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type {
  AiChatMessage,
  AiChatResult,
  AiConfigPublic,
  AndroidDeviceProbe,
  CheckDiagnostic,
  DocEntry,
  EditApplyResult,
  EditPreview,
  FileContent,
  FileNode,
  GitCommitInfo,
  GitDiffResult,
  GitStatusResult,
  JobRequest,
  ProjectIndex,
  ProposedEdit,
  PtyOpened,
  RunningJobInfo,
  SearchOptions,
  SearchResult,
  ShellInfo,
  ToolchainReport,
  VpmOverview,
  WorkspaceInfo,
} from "./types";

export function errText(err: unknown): string {
  if (typeof err === "string") return err;
  if (err instanceof Error) return err.message;
  if (err && typeof err === "object" && "message" in err) {
    return String((err as { message: unknown }).message);
  }
  try {
    return JSON.stringify(err);
  } catch {
    return String(err);
  }
}

export const api = {
  // Workspace
  openWorkspace: (path: string) => invoke<WorkspaceInfo>("open_workspace", { path }),
  closeWorkspace: () => invoke<void>("close_workspace"),
  getWorkspace: () => invoke<WorkspaceInfo | null>("get_workspace"),
  pickFolderDialog: () => invoke<string | null>("pick_folder_dialog"),
  pickOpenVykFileDialog: () => invoke<FileContent | null>("pick_open_vyk_file_dialog"),
  pickSaveVykDialog: (defaultName?: string) =>
    invoke<string | null>("pick_save_vyk_dialog", { defaultName: defaultName ?? null }),
  listWorkspaceTree: () => invoke<FileNode[]>("list_workspace_tree"),
  readWorkspaceFile: (path: string) => invoke<FileContent>("read_workspace_file", { path }),
  writeWorkspaceFile: (path: string, content: string) =>
    invoke<FileContent>("write_workspace_file", { path, content }),
  createWorkspaceEntry: (parent: string, name: string, isDir: boolean) =>
    invoke<FileContent>("create_workspace_entry", { parent, name, isDir }),
  renameWorkspaceEntry: (path: string, newName: string) =>
    invoke<string>("rename_workspace_entry", { path, newName }),
  deleteWorkspaceEntry: (path: string) => invoke<void>("delete_workspace_entry", { path }),

  // Toolchain
  getToolchainReport: () => invoke<ToolchainReport>("get_toolchain_report"),
  listAvailableShells: () => invoke<ShellInfo[]>("list_available_shells"),
  probeAndroidDevices: () => invoke<AndroidDeviceProbe>("probe_android_devices"),

  // Jobs
  startJob: (request: JobRequest) => invoke<number>("start_job", { request }),
  cancelJob: (jobId: number) => invoke<boolean>("cancel_job", { jobId }),
  listRunningJobs: () => invoke<RunningJobInfo[]>("list_running_jobs"),

  // Compiler
  checkVykFile: (path: string, content?: string | null, includeIr = false) =>
    invoke<CheckDiagnostic[]>("check_vyk_file", { path, content: content ?? null, includeIr }),
  checkAllFiles: () => invoke<CheckDiagnostic[]>("check_all_files"),
  projectIndex: () => invoke<ProjectIndex>("project_index"),

  // LSP
  lspStart: (force = false) => invoke<Record<string, unknown>>("lsp_start", { force }),
  lspRequest: (method: string, params: unknown) => invoke<unknown>("lsp_request", { method, params }),
  lspNotify: (method: string, params: unknown) => invoke<void>("lsp_notify", { method, params }),
  lspStop: () => invoke<void>("lsp_stop"),
  lspStatus: () => invoke<boolean>("lsp_status"),

  // DAP
  debugLaunch: (program: string, breakpoints: number[]) =>
    invoke<unknown>("debug_launch", { program, breakpoints }),
  dapRequest: (command: string, args: unknown) =>
    invoke<Record<string, unknown>>("dap_request", { command, args }),
  dapStop: () => invoke<void>("dap_stop"),
  dapStatus: () => invoke<boolean>("dap_status"),

  // PTY terminal
  ptyOpen: (shellId?: string | null, cwd?: string | null, cols = 80, rows = 24) =>
    invoke<PtyOpened>("pty_open", { shellId: shellId ?? null, cwd: cwd ?? null, cols, rows }),
  ptyWrite: (ptyId: number, data: string) => invoke<void>("pty_write", { ptyId, data }),
  ptyResize: (ptyId: number, cols: number, rows: number) =>
    invoke<void>("pty_resize", { ptyId, cols, rows }),
  ptyClose: (ptyId: number) => invoke<void>("pty_close", { ptyId }),

  // Git
  gitStatus: () => invoke<GitStatusResult>("git_status"),
  gitDiff: (path?: string | null, staged = false) =>
    invoke<GitDiffResult>("git_diff", { path: path ?? null, staged }),
  gitLog: () => invoke<GitCommitInfo[]>("git_log"),

  // VPM
  getVpmOverview: () => invoke<VpmOverview>("get_vpm_overview"),

  // Search
  searchInWorkspace: (options: SearchOptions) =>
    invoke<SearchResult>("search_in_workspace", { options }),

  // AI
  getAiConfig: () => invoke<AiConfigPublic>("get_ai_config"),
  setAiConfig: (baseUrl: string, model: string, apiKey?: string | null, clearKey = false) =>
    invoke<AiConfigPublic>("set_ai_config", {
      baseUrl,
      model,
      apiKey: apiKey ?? null,
      clearKey,
    }),
  aiChat: (messages: AiChatMessage[], temperature?: number) =>
    invoke<AiChatResult>("ai_chat", { messages, temperature: temperature ?? null }),
  previewAiEdits: (edits: ProposedEdit[]) => invoke<EditPreview[]>("preview_ai_edits", { edits }),
  applyAiEdits: (edits: ProposedEdit[]) => invoke<EditApplyResult[]>("apply_ai_edits", { edits }),

  // Docs & OS
  listDocs: () => invoke<DocEntry[]>("list_docs"),
  readDoc: (relativePath: string) => invoke<string>("read_doc", { relativePath }),
  revealInExplorer: (path: string) => invoke<void>("reveal_in_explorer", { path }),
  quitApp: () => invoke<void>("quit_app"),
};

export async function onEvent<T>(event: string, handler: (payload: T) => void): Promise<UnlistenFn> {
  return listen<T>(event, (e) => handler(e.payload));
}
