import { useRef, useSyncExternalStore } from "react";
import type {
  AiConfigPublic,
  CheckDiagnostic,
  DapStackFrame,
  DapVariable,
  DocEntry,
  FileNode,
  GitCommitInfo,
  GitStatusResult,
  ProcessExitPayload,
  ProjectIndex,
  ToolchainReport,
  VpmOverview,
  WorkspaceInfo,
} from "./types";

export type ActivityId =
  | "explorer"
  | "search"
  | "scm"
  | "run"
  | "extensions"
  | "vpm"
  | "testing"
  | "ai"
  | "devices";

export type BottomTab = "problems" | "output" | "terminal" | "debug" | "build" | "logs";
export type ThemeId = "dark" | "light" | "hc";
export type DebugStatus = "inactive" | "starting" | "running" | "stopped";

export interface OutputLine {
  jobId: number;
  stream: "stdout" | "stderr" | "system";
  text: string;
}

export interface DebugConsoleLine {
  id: number;
  category: string;
  text: string;
}

export interface IdeLogLine {
  id: number;
  time: string;
  source: string;
  message: string;
}

export interface ActiveJob {
  jobId: number;
  label: string;
  kind: string;
  startedAt: number;
}

export interface PtyTabInfo {
  ptyId: number;
  label: string;
  program: string;
}

export interface AiChatEntry {
  role: "user" | "assistant";
  content: string;
}

export interface AiProposal {
  path: string;
  newContent: string;
  expectedOriginal: string | null;
}

export interface OpenFileEntry {
  path: string;
  name: string;
}

export type ModalState =
  | { kind: "new_project" }
  | { kind: "new_entry"; parent: string; isDir: boolean }
  | { kind: "rename_entry"; path: string; currentName: string }
  | {
      kind: "confirm";
      title: string;
      message: string;
      confirmLabel: string;
      danger?: boolean;
      onConfirm: () => void | Promise<void>;
    }
  | {
      kind: "unsaved";
      path: string;
      onSave: () => void | Promise<void>;
      onDiscard: () => void;
    }
  | { kind: "goto_line" }
  | {
      kind: "ai_diff";
      previews: import("./types").EditPreview[];
      edits: import("./types").ProposedEdit[];
    };

export interface StudioState {
  workspace: WorkspaceInfo | null;
  tree: FileNode[];
  treeError: string | null;
  hasManifest: boolean;
  gitRepo: boolean | null;
  gitUnavailableReason: string | null;

  openFiles: OpenFileEntry[];
  activePath: string | null;
  secondaryPath: string | null;
  splitEnabled: boolean;
  activeGroup: 1 | 2;
  dirtyPaths: Record<string, boolean>;
  externalFiles: string[];

  diagnostics: CheckDiagnostic[];
  lspDiagnostics: CheckDiagnostic[];
  checkingPaths: string[];

  toolchain: ToolchainReport | null;
  toolchainLoading: boolean;

  activeJobs: ActiveJob[];
  outputLog: OutputLine[];
  jobResults: ProcessExitPayload[];
  jobLabels: Record<number, string>;
  jobKinds: Record<number, string>;
  selectedOutputJobId: number | null;
  outputFilterText: string;

  debugStatus: DebugStatus;
  debugFile: string | null;
  debugLine: number | null;
  stackFrames: DapStackFrame[];
  selectedFrameId: number | null;
  variables: DapVariable[];
  scopesLoadedFor: number | null;
  debugConsole: DebugConsoleLine[];
  breakpoints: Record<string, number[]>;
  lspRunning: boolean;
  lspError: string | null;

  ideLogs: IdeLogLine[];
  ptyTabs: PtyTabInfo[];
  activePtyId: number | null;
  shells: import("./types").ShellInfo[];

  scmStatus: GitStatusResult | null;
  scmDiff: string;
  scmDiffTitle: string;
  scmDiffLoading: boolean;
  scmLog: GitCommitInfo[];
  commitMessage: string;

  vpmOverview: VpmOverview | null;
  vpmLoading: boolean;

  projectIndex: ProjectIndex | null;

  aiConfig: AiConfigPublic | null;
  aiMessages: AiChatEntry[];
  aiBusy: boolean;
  aiError: string | null;

  docs: DocEntry[] | null;
  docsError: string | null;
  openDocPath: string | null;
  openDocContent: string | null;

  sidebarVisible: boolean;
  sidebarWidth: number;
  bottomVisible: boolean;
  bottomHeight: number;
  bottomTab: BottomTab;
  activeActivity: ActivityId;
  theme: ThemeId;

  modal: ModalState | null;
  paletteMode: "command" | "file" | "symbol" | null;
  toasts: { id: number; kind: "info" | "error" | "success"; text: string }[];
  outline: { name: string; kind: string; line: number; col: number }[];
  cursorPosition: { line: number; column: number };
}

const LAYOUT_KEY = "vykro-studio.layout.v1";

export function loadPersistedLayout(): Partial<
  Pick<
    StudioState,
    | "sidebarVisible"
    | "sidebarWidth"
    | "bottomVisible"
    | "bottomHeight"
    | "bottomTab"
    | "activeActivity"
    | "theme"
  >
> {
  try {
    const raw = localStorage.getItem(LAYOUT_KEY);
    if (!raw) return {};
    const parsed = JSON.parse(raw) as Record<string, unknown>;
    const result: Partial<StudioState> = {};
    if (typeof parsed.sidebarVisible === "boolean") result.sidebarVisible = parsed.sidebarVisible;
    if (typeof parsed.sidebarWidth === "number")
      result.sidebarWidth = Math.min(640, Math.max(190, parsed.sidebarWidth));
    if (typeof parsed.bottomVisible === "boolean") result.bottomVisible = parsed.bottomVisible;
    if (typeof parsed.bottomHeight === "number")
      result.bottomHeight = Math.min(700, Math.max(120, parsed.bottomHeight));
    const bt = parsed.bottomTab as BottomTab | undefined;
    if (bt && ["problems", "output", "terminal", "debug", "build", "logs"].includes(bt)) {
      result.bottomTab = bt;
    }
    const act = parsed.activeActivity as ActivityId | undefined;
    if (
      act &&
      ["explorer", "search", "scm", "run", "extensions", "vpm", "testing", "ai", "devices"].includes(act)
    ) {
      result.activeActivity = act;
    }
    const th = parsed.theme as ThemeId | undefined;
    if (th === "dark" || th === "light" || th === "hc") result.theme = th;
    return result;
  } catch {
    return {};
  }
}

export function persistLayout(s: StudioState): void {
  try {
    localStorage.setItem(
      LAYOUT_KEY,
      JSON.stringify({
        sidebarVisible: s.sidebarVisible,
        sidebarWidth: s.sidebarWidth,
        bottomVisible: s.bottomVisible,
        bottomHeight: s.bottomHeight,
        bottomTab: s.bottomTab,
        activeActivity: s.activeActivity,
        theme: s.theme,
      }),
    );
  } catch {
    // Storage quota or private mode: layout simply stays in-memory.
  }
}

function initialState(): StudioState {
  const persisted = loadPersistedLayout();
  return {
    workspace: null,
    tree: [],
    treeError: null,
    hasManifest: false,
    gitRepo: null,
    gitUnavailableReason: null,
    openFiles: [],
    activePath: null,
    secondaryPath: null,
    splitEnabled: false,
    activeGroup: 1,
    dirtyPaths: {},
    externalFiles: [],
    diagnostics: [],
    lspDiagnostics: [],
    checkingPaths: [],
    toolchain: null,
    toolchainLoading: true,
    activeJobs: [],
    outputLog: [],
    jobResults: [],
    jobLabels: {},
    jobKinds: {},
    selectedOutputJobId: null,
    outputFilterText: "",
    debugStatus: "inactive",
    debugFile: null,
    debugLine: null,
    stackFrames: [],
    selectedFrameId: null,
    variables: [],
    scopesLoadedFor: null,
    debugConsole: [],
    breakpoints: {},
    lspRunning: false,
    lspError: null,
    ideLogs: [],
    ptyTabs: [],
    activePtyId: null,
    shells: [],
    scmStatus: null,
    scmDiff: "",
    scmDiffTitle: "",
    scmDiffLoading: false,
    scmLog: [],
    commitMessage: "",
    vpmOverview: null,
    vpmLoading: false,
    projectIndex: null,
    aiConfig: null,
    aiMessages: [],
    aiBusy: false,
    aiError: null,
    docs: null,
    docsError: null,
    openDocPath: null,
    openDocContent: null,
    sidebarVisible: true,
    sidebarWidth: 290,
    bottomVisible: true,
    bottomHeight: 240,
    bottomTab: "problems",
    activeActivity: "explorer",
    theme: "dark",
    modal: null,
    paletteMode: null,
    toasts: [],
    outline: [],
    cursorPosition: { line: 1, column: 1 },
    ...persisted,
  };
}

let state: StudioState = initialState();
const listeners = new Set<() => void>();
let nextLogId = 1;

export function getState(): StudioState {
  return state;
}

export function setState(patch: Partial<StudioState> | ((prev: StudioState) => Partial<StudioState>)): void {
  const partial = typeof patch === "function" ? patch(state) : patch;
  state = { ...state, ...partial };
  for (const key of Object.keys(partial)) {
    if (LAYOUT_FIELDS.has(key as keyof StudioState)) {
      persistLayout(state);
      break;
    }
  }
  for (const listener of listeners) listener();
}

const LAYOUT_FIELDS = new Set<keyof StudioState>([
  "sidebarVisible",
  "sidebarWidth",
  "bottomVisible",
  "bottomHeight",
  "bottomTab",
  "activeActivity",
  "theme",
]);

export function subscribe(listener: () => void): () => void {
  listeners.add(listener);
  return () => listeners.delete(listener);
}

export function useSelector<T>(
  selector: (s: StudioState) => T,
  isEqual: (a: T, b: T) => boolean = Object.is,
): T {
  const ref = useRef<{
    initialized: boolean;
    snapshot: StudioState | null;
    selection: T;
  }>({ initialized: false, snapshot: null, selection: undefined as T });
  const getSnapshot = () => {
    const current = state;
    if (!ref.current.initialized || ref.current.snapshot !== current) {
      const next = selector(current);
      if (!ref.current.initialized || !isEqual(ref.current.selection, next)) {
        ref.current.selection = next;
      }
      ref.current.snapshot = current;
      ref.current.initialized = true;
    }
    return ref.current.selection;
  };
  return useSyncExternalStore(subscribe, getSnapshot);
}

export function useStudioState(): StudioState {
  return useSyncExternalStore(subscribe, getState);
}

export function shallowArrayEqual<T>(a: T[], b: T[]): boolean {
  if (a === b) return true;
  if (a.length !== b.length) return false;
  for (let i = 0; i < a.length; i++) {
    if (!Object.is(a[i], b[i])) return false;
  }
  return true;
}

export function logIde(source: string, message: string): void {
  const time = new Date().toLocaleTimeString();
  const line: IdeLogLine = { id: nextLogId++, time, source, message };
  setState((s) => ({ ideLogs: [...s.ideLogs.slice(-1999), line] }));
}

export function pushToast(kind: "info" | "error" | "success", text: string): void {
  const id = nextLogId++;
  setState((s) => ({ toasts: [...s.toasts, { id, kind, text }].slice(-5) }));
  window.setTimeout(() => {
    setState((s) => ({ toasts: s.toasts.filter((t) => t.id !== id) }));
  }, kind === "error" ? 8000 : 4500);
}

export function normPath(p: string): string {
  return p.replace(/\//g, "\\").toLowerCase();
}

export function getAllDiagnostics(s: StudioState = state): CheckDiagnostic[] {
  const seen = new Set<string>();
  const out: CheckDiagnostic[] = [];
  for (const d of [...s.lspDiagnostics, ...s.diagnostics]) {
    const key = `${normPath(d.file)}|${d.line}|${d.column}|${d.message}`;
    if (!seen.has(key)) {
      seen.add(key);
      out.push(d);
    }
  }
  return out.sort((a, b) =>
    a.file.localeCompare(b.file) || a.line - b.line || a.column - b.column,
  );
}
