import { api, errText, onEvent } from "./api";
import { disposeModelForPath, getModelForPath, getOrCreateModel, normalizeKey } from "./buffers";
import { handleDapEvent, pushDebugConsole, stopDebugSession } from "./dapClient";
import { editorBridge } from "./editorBus";
import { closeLspDocument, handleLspNotification, lspDiagnosticsToMarkers, startLspService, stopLspService, syncLspDocument } from "./lspClient";
import { monaco, monacoThemeFor } from "./monacoSetup";
import { normPath, getState, logIde, pushToast, setState, type ThemeId } from "./store";
import { terminalBus } from "./terminalBus";
import type {
  FileContent,
  FileNode,
  JobRequest,
  ProcessExitPayload,
  ProcessOutputPayload,
  ProcessStartedPayload,
  ProcessStepPayload,
} from "./types";

const LAST_WORKSPACE_KEY = "vykro-studio.lastWorkspace";
const checkTimers = new Map<string, number>();
const checkedContents = new Map<string, string>();
let initialized = false;

export function basename(path: string): string {
  const parts = path.replace(/\\/g, "/").split("/").filter(Boolean);
  return parts[parts.length - 1] ?? path;
}

export function joinPath(parent: string, child: string): string {
  const sep = parent.includes("\\") ? "\\" : "/";
  return `${parent.replace(/[\\/]+$/, "")}${sep}${child}`;
}

export function dirname(path: string): string {
  const idx = Math.max(path.lastIndexOf("\\"), path.lastIndexOf("/"));
  if (idx <= 0) return path;
  return path.slice(0, idx);
}

export function isPathInside(root: string, target: string): boolean {
  const r = normPath(root).replace(/\\+$/, "");
  const t = normPath(target).replace(/\\/g, "\\");
  return t === r || t.startsWith(`${r}\\`);
}

export function flattenTree(nodes: FileNode[], out: FileNode[] = []): FileNode[] {
  for (const node of nodes) {
    if (!node.isDir) out.push(node);
    if (node.children) flattenTree(node.children, out);
  }
  return out;
}

export function activeEditorTarget(): string | null {
  const s = getState();
  if (s.activeGroup === 2 && s.secondaryPath) return s.secondaryPath;
  return s.activePath ?? s.secondaryPath;
}

export function activeVykFile(): string | null {
  const primary = activeEditorTarget();
  if (primary && primary.toLowerCase().endsWith(".vyk")) return primary;
  const s = getState();
  for (const f of s.openFiles) {
    if (f.path.toLowerCase().endsWith(".vyk")) return f.path;
  }
  return null;
}

export function applyTheme(theme: ThemeId): void {
  document.documentElement.dataset.theme = theme;
  monaco.editor.setTheme(monacoThemeFor(theme));
  setState({ theme });
}

export async function initStudio(): Promise<void> {
  if (initialized) return;
  initialized = true;

  applyTheme(getState().theme);

  await Promise.all([
    onEvent<ProcessStartedPayload>("process-started", (p) => {
      setState((s) => {
        const others = s.activeJobs.filter((j) => j.jobId !== p.jobId);
        return {
          activeJobs: [...others, { jobId: p.jobId, label: p.label, kind: p.kind, startedAt: Date.now() }],
          jobLabels: { ...s.jobLabels, [p.jobId]: p.label },
          jobKinds: { ...s.jobKinds, [p.jobId]: p.kind },
        };
      });
    }),
    onEvent<ProcessStepPayload>("process-step", (p) => {
      const s = getState();
      if (p.totalSteps > 1) {
        pushOutputLine(p.jobId, "system", `[step ${p.stepIndex + 1}/${p.totalSteps}] ${p.command}\n`);
      }
      void s;
    }),
    onEvent<ProcessOutputPayload>("process-output", (p) => {
      pushOutputLine(p.jobId, p.stream, p.text);
    }),
    onEvent<ProcessExitPayload>("process-exit", (p) => {
      void handleProcessExit(p);
    }),
    onEvent<Record<string, unknown>>("lsp-notification", (msg) => {
      handleLspNotification(msg);
    }),
    onEvent<{ reason: string }>("lsp-exited", (p) => {
      setState({ lspRunning: false, lspError: p.reason });
      logIde("LSP", `language server stopped: ${p.reason}`);
    }),
    onEvent<{ text: string }>("lsp-stderr", (p) => {
      if (p.text.trim()) logIde("LSP", p.text.trimEnd());
    }),
    onEvent<Record<string, unknown>>("dap-event", (msg) => {
      handleDapEvent(msg);
    }),
    onEvent<Record<string, unknown>>("dap-adapter-closed", () => {
      const s = getState();
      if (s.debugStatus !== "inactive") {
        pushDebugConsole("console", "Debug adapter process closed.\n");
        setState({
          debugStatus: "inactive",
          debugLine: null,
          stackFrames: [],
          variables: [],
          selectedFrameId: null,
        });
      }
    }),
    onEvent<{ text: string }>("dap-stderr", (p) => {
      if (p.text.trim()) logIde("DAP", p.text.trimEnd());
    }),
    onEvent<{ ptyId: number; bytesBase64: string }>("pty-output", (p) => {
      terminalBus.emitData(p.ptyId, p.bytesBase64);
    }),
    onEvent<{ ptyId: number; exitCode: number }>("pty-exit", (p) => {
      terminalBus.emitExit(p.ptyId, p.exitCode);
      setState((s) => {
        const tabs = s.ptyTabs.filter((t) => t.ptyId !== p.ptyId);
        const nextActive =
          s.activePtyId === p.ptyId
            ? tabs.length > 0
              ? tabs[tabs.length - 1].ptyId
              : null
            : s.activePtyId;
        return { ptyTabs: tabs, activePtyId: nextActive };
      });
    }),
  ]);

  // Keep Monaco markers synced to deduplicated diagnostics from both compiler check and LSP.
  let lastDiags = getState().diagnostics;
  let lastLspDiags = getState().lspDiagnostics;
  const { subscribe } = await import("./store");
  subscribe(() => {
    const s = getState();
    if (s.diagnostics !== lastDiags || s.lspDiagnostics !== lastLspDiags) {
      lastDiags = s.diagnostics;
      lastLspDiags = s.lspDiagnostics;
      lspDiagnosticsToMarkers([...s.lspDiagnostics, ...s.diagnostics.filter((d) => {
        const key = `${normPath(d.file)}|${d.line}|${d.column}|${d.message}`;
        return !s.lspDiagnostics.some((l) => `${normPath(l.file)}|${l.line}|${l.column}|${l.message}` === key);
      })]);
    }
  });

  void refreshToolchain();
  void refreshAiConfig();
  void api
    .listAvailableShells()
    .then((shells) => setState({ shells }))
    .catch((e) => logIde("Terminal", errText(e)));

  // Restore last open workspace (real folder via guarded Rust workspace service).
  const last = localStorage.getItem(LAST_WORKSPACE_KEY);
  if (last) {
    try {
      await openWorkspaceFolder(last, true);
    } catch {
      localStorage.removeItem(LAST_WORKSPACE_KEY);
    }
  }
}

function pushOutputLine(jobId: number, stream: "stdout" | "stderr" | "system", text: string): void {
  setState((s) => {
    const merged = [...s.outputLog];
    const last = merged[merged.length - 1];
    // Coalesce consecutive chunks on the same stream for fewer state updates.
    if (last && last.jobId === jobId && last.stream === stream) {
      merged[merged.length - 1] = { jobId, stream, text: last.text + text };
    } else {
      merged.push({ jobId, stream, text });
    }
    if (merged.length > 8000) merged.splice(0, merged.length - 8000);
    return { outputLog: merged };
  });
}

async function handleProcessExit(p: ProcessExitPayload): Promise<void> {
  setState((s) => ({
    activeJobs: s.activeJobs.filter((j) => j.jobId !== p.jobId),
    jobResults: [p, ...s.jobResults.filter((r) => r.jobId !== p.jobId)].slice(0, 200),
  }));
  logIde("Process", `${p.label} exited (${p.cancelled ? "cancelled" : p.exitCode}) in ${p.durationMs} ms`);

  if (p.kind === "new_project" && p.success && p.artifact) {
    pushToast("success", `Project created: ${p.artifact}`);
    try {
      await openWorkspaceFolder(p.artifact);
      const mainFile = joinPath(p.artifact, "src\\main.vyk");
      await openFile(mainFile);
    } catch (e) {
      pushToast("error", errText(e));
    }
  } else if (p.kind === "format" && p.success && p.artifact) {
    // `vykro fmt` rewrote the file on disk: sync the Monaco model via undoable edit.
    try {
      const disk = await api.readWorkspaceFile(p.artifact);
      const model = getModelForPath(p.artifact);
      if (model && model.getValue() !== disk.content) {
        model.pushEditOperations(
          [],
          [{ range: model.getFullModelRange(), text: disk.content }],
          () => null,
        );
      }
      setState((s) => ({ dirtyPaths: { ...s.dirtyPaths, [p.artifact as string]: false } }));
      if (p.artifact.toLowerCase().endsWith(".vyk")) {
        await runCheckForFile(p.artifact, disk.content);
      }
      pushToast("success", `Formatted ${basename(p.artifact)}`);
    } catch (e) {
      pushToast("error", `Formatted on disk but could not reload buffer: ${errText(e)}`);
    }
  } else if (p.kind === "test" && !p.success) {
    setState({ bottomVisible: true, bottomTab: "build" });
  } else if (p.kind === "lint" && p.success) {
    pushToast("success", `Lint passed: ${p.label}`);
  }

  // Refresh SCM / VPM after commands that can modify working tree, lockfile, or manifest.
  const s = getState();
  if (s.workspace) {
    if (s.gitRepo) void refreshScm();
    if (p.kind === "vpm") {
      void refreshVpm();
      void refreshTree();
    }
  }
}

export async function refreshToolchain(): Promise<void> {
  setState({ toolchainLoading: true });
  try {
    const report = await api.getToolchainReport();
    setState({ toolchain: report, toolchainLoading: false });
  } catch (e) {
    setState({ toolchainLoading: false });
    logIde("Toolchain", `probe failed: ${errText(e)}`);
  }
}

export async function refreshAiConfig(): Promise<void> {
  try {
    const cfg = await api.getAiConfig();
    setState({ aiConfig: cfg, aiError: null });
  } catch (e) {
    logIde("AI", `could not read config: ${errText(e)}`);
  }
}

// ---- Workspace ----

export async function pickAndOpenFolder(): Promise<void> {
  const picked = await api.pickFolderDialog();
  if (!picked) return;
  const dirtyCount = Object.values(getState().dirtyPaths).filter(Boolean).length;
  if (dirtyCount > 0) {
    setState({
      modal: {
        kind: "confirm",
        title: "Open another folder?",
        message: `You have ${dirtyCount} file(s) with unsaved changes. Open tabs stay open; save your work first if you don't want to mix folders.`,
        confirmLabel: "Open Folder",
        onConfirm: async () => {
          await openWorkspaceFolder(picked);
        },
      },
    });
    return;
  }
  await openWorkspaceFolder(picked);
}

export async function openWorkspaceFolder(path: string, silent = false): Promise<void> {
  const info = await api.openWorkspace(path);
  localStorage.setItem(LAST_WORKSPACE_KEY, info.root);
  await stopLspService();

  // Reset file-specific state for workspace-local files while keeping explicitly opened external files.
  setState((s) => {
    const keep = s.openFiles.filter((f) => s.externalFiles.some((e) => normPath(e) === normPath(f.path)));
    for (const old of s.openFiles) {
      if (!keep.some((k) => normPath(k.path) === normPath(old.path))) {
        disposeModelForPath(old.path);
      }
    }
    return {
      workspace: info,
      tree: [],
      treeError: null,
      openFiles: keep,
      activePath: keep.length > 0 ? keep[0].path : null,
      secondaryPath: null,
      splitEnabled: false,
      activeGroup: 1,
      dirtyPaths: {},
      diagnostics: [],
      lspDiagnostics: [],
      scmStatus: null,
      scmDiff: "",
      scmLog: [],
      vpmOverview: null,
      projectIndex: null,
      outline: [],
      gitRepo: null,
    };
  });

  logIde("Workspace", `opened folder ${info.root}`);
  await Promise.all([refreshTree(), refreshScm(), refreshToolchain()]);
  void checkAllWorkspace();
  void refreshProjectIndex();

  const opened = await autoOpenInitialFiles();
  if (!opened && !silent) {
    // No source files found — leave Welcome tab with clear next steps.
  }

  await startLspService(info.root, true);
  void api
    .checkAllFiles()
    .then(() => {
      // Re-run with disk buffers after open to merge full workspace diagnostics.
    })
    .catch(() => {});
}

async function autoOpenInitialFiles(): Promise<boolean> {
  const s = getState();
  const all = flattenTree(s.tree);
  const preferred = [
    joinPath(s.workspace?.root ?? "", "src\\main.vyk"),
    joinPath(s.workspace?.root ?? "", "src/main.vyk"),
    joinPath(s.workspace?.root ?? "", "main.vyk"),
    joinPath(s.workspace?.root ?? "", "vykro.toml"),
  ].map((p) => normPath(p));
  for (const target of preferred) {
    const found = all.find((f) => normPath(f.path) === target);
    if (found) {
      await openFile(found.path);
      return true;
    }
  }
  const firstVyk = all.find((f) => f.name.endsWith(".vyk"));
  if (firstVyk) {
    await openFile(firstVyk.path);
    return true;
  }
  return false;
}

export async function closeWorkspaceFolder(): Promise<void> {
  await stopDebugSession();
  await stopLspService();
  try {
    await api.closeWorkspace();
  } catch (e) {
    logIde("Workspace", errText(e));
  }
  localStorage.removeItem(LAST_WORKSPACE_KEY);
  setState((s) => {
    for (const f of s.openFiles) {
      if (!s.externalFiles.some((e) => normPath(e) === normPath(f.path))) {
        disposeModelForPath(f.path);
      }
    }
    const keep = s.openFiles.filter((f) => s.externalFiles.some((e) => normPath(e) === normPath(f.path)));
    return {
      workspace: null,
      tree: [],
      hasManifest: false,
      gitRepo: null,
      scmStatus: null,
      scmDiff: "",
      scmLog: [],
      vpmOverview: null,
      projectIndex: null,
      diagnostics: [],
      lspDiagnostics: [],
      openFiles: keep,
      activePath: keep.length > 0 ? keep[0].path : null,
      secondaryPath: null,
      splitEnabled: false,
      outline: [],
    };
  });
}

export async function refreshTree(): Promise<void> {
  const s = getState();
  if (!s.workspace) return;
  try {
    const tree = await api.listWorkspaceTree();
    // Only apply if workspace has not changed while listing.
    if (getState().workspace?.root !== s.workspace.root) return;
    const hasManifest = tree.some((n) => !n.isDir && n.name.toLowerCase() === "vykro.toml");
    setState({ tree, treeError: null, hasManifest });
    if (hasManifest && !getState().vpmOverview) void refreshVpm();
  } catch (e) {
    setState({ treeError: errText(e) });
  }
}

export async function refreshProjectIndex(): Promise<void> {
  if (!getState().workspace) return;
  try {
    const idx = await api.projectIndex();
    setState({ projectIndex: idx });
  } catch (e) {
    logIde("Index", `project index failed: ${errText(e)}`);
  }
}

// ---- Files ----

export async function openFile(path: string): Promise<void> {
  await openInGroup(path, 1);
}

export async function openFileAtPosition(path: string, line?: number, column?: number): Promise<void> {
  await openInGroup(path, 1);
  editorBridge()?.revealPosition(path, line, column);
}

export async function openInGroup(path: string, group: 1 | 2): Promise<void> {
  const s = getState();
  const existingEntry = s.openFiles.find((f) => normPath(f.path) === normPath(path));
  if (!existingEntry) {
    let content: string;
    try {
      const res: FileContent = await api.readWorkspaceFile(path);
      content = res.content;
      path = res.path;
    } catch (e) {
      pushToast("error", errText(e));
      logIde("File", `open failed: ${errText(e)}`);
      return;
    }
    getOrCreateModel(path, content);
    checkedContents.set(normalizeKey(path), content);
    const entry = { path, name: basename(path) };
    const external = !s.workspace || !isPathInside(s.workspace.root, path);
    setState((prev) => ({
      openFiles: [...prev.openFiles, entry],
      externalFiles: external
        ? [...prev.externalFiles, path]
        : prev.externalFiles,
    }));
  } else {
    if (!getModelForPath(existingEntry.path)) {
      try {
        const res = await api.readWorkspaceFile(existingEntry.path);
        getOrCreateModel(existingEntry.path, res.content);
      } catch (e) {
        pushToast("error", errText(e));
        return;
      }
    }
    path = existingEntry.path;
  }

  const cur = getState();
  const targetGroup = cur.splitEnabled ? group : 1;
  if (targetGroup === 2) {
    setState({ secondaryPath: path, activeGroup: 2 });
  } else {
    setState({ activePath: path, activeGroup: 1 });
  }

  const model = getModelForPath(path);
  if (model) {
    if (path.toLowerCase().endsWith(".vyk")) {
      void syncLspDocument(path, model.getValue()).catch((e) => logIde("LSP", errText(e)));
      scheduleCheck(path, model.getValue());
    }
    void refreshOutline(path);
  }
}

export async function openPickedFileDialog(): Promise<void> {
  try {
    const picked = await api.pickOpenVykFileDialog();
    if (!picked) return;
    const existing = getState().openFiles.find((f) => normPath(f.path) === normPath(picked.path));
    if (existing) {
      setState({ activePath: existing.path, activeGroup: 1 });
      return;
    }
    getOrCreateModel(picked.path, picked.content);
    checkedContents.set(normalizeKey(picked.path), picked.content);
    setState((prev) => ({
      openFiles: [...prev.openFiles, { path: picked.path, name: basename(picked.path) }],
      externalFiles: [...prev.externalFiles, picked.path],
      activePath: picked.path,
      activeGroup: 1,
    }));
    if (picked.path.toLowerCase().endsWith(".vyk")) {
      void runCheckForFile(picked.path, picked.content);
      void syncLspDocument(picked.path, picked.content).catch(() => {});
    }
  } catch (e) {
    pushToast("error", errText(e));
  }
}

export async function switchActiveTab(path: string, group: 1 | 2): Promise<void> {
  if (group === 2) {
    setState({ secondaryPath: path, activeGroup: 2 });
  } else {
    setState({ activePath: path, activeGroup: 1 });
  }
  await refreshOutline(path);
}

export function markDirty(path: string, dirty: boolean, text: string): void {
  const key = normalizeKey(path);
  const isDirty = dirty ? true : text !== (checkedContents.get(key) ?? "");
  const cur = getState().dirtyPaths[path];
  if (cur !== isDirty) {
    setState((s) => ({ dirtyPaths: { ...s.dirtyPaths, [path]: isDirty } }));
  }
  if (path.toLowerCase().endsWith(".vyk")) {
    scheduleCheck(path, text);
  }
}

export async function saveFile(path: string): Promise<boolean> {
  const model = getModelForPath(path);
  if (!model) return false;
  const text = model.getValue();
  try {
    const res = await api.writeWorkspaceFile(path, text);
    checkedContents.set(normalizeKey(path), res.content);
    setState((s) => ({ dirtyPaths: { ...s.dirtyPaths, [path]: false } }));
    logIde("File", `saved ${path}`);
    if (path.toLowerCase().endsWith(".vyk")) {
      await runCheckForFile(path, text);
      void syncLspDocument(path, text).catch(() => {});
    }
    if (getState().workspace) {
      void refreshTree();
      if (getState().gitRepo) void refreshScm();
      if (path.toLowerCase().endsWith("vykro.toml")) {
        setState({ hasManifest: true });
        void refreshVpm();
      }
      void refreshProjectIndex();
    }
    return true;
  } catch (e) {
    pushToast("error", `Save failed: ${errText(e)}`);
    return false;
  }
}

export async function saveActiveFile(): Promise<void> {
  const target = activeEditorTarget();
  if (!target) return;
  const ok = await saveFile(target);
  if (ok) pushToast("success", `Saved ${basename(target)}`);
}

export async function saveAllDirtyFiles(): Promise<void> {
  const dirty = Object.entries(getState().dirtyPaths)
    .filter(([, v]) => v)
    .map(([k]) => k);
  for (const p of dirty) {
    await saveFile(p);
  }
}

export async function saveFileAsDialog(): Promise<void> {
  const target = activeEditorTarget();
  if (!target) return;
  const model = getModelForPath(target);
  if (!model) return;
  try {
    const chosen = await api.pickSaveVykDialog(basename(target));
    if (!chosen) return;
    const text = model.getValue();
    await api.writeWorkspaceFile(chosen, text);
    // Open the saved file in place (reads back canonical path and fresh model).
    disposeModelForPath(chosen);
    setState((s) => ({
      openFiles: s.openFiles.filter((f) => normPath(f.path) !== normPath(chosen)),
      activePath: s.activePath && normPath(s.activePath) === normPath(target) ? null : s.activePath,
    }));
    await openFile(chosen);
    await saveFile(chosen);
    setState((s) => ({ dirtyPaths: { ...s.dirtyPaths, [chosen]: false } }));
  } catch (e) {
    pushToast("error", errText(e));
  }
}

export function requestCloseFile(path: string): void {
  const s = getState();
  if (!s.dirtyPaths[path]) {
    closeFileNow(path);
    return;
  }
  setState({
    modal: {
      kind: "unsaved",
      path,
      onSave: async () => {
        const ok = await saveFile(path);
        if (ok) closeFileNow(path);
      },
      onDiscard: () => {
        // Dispose model so next open reads real disk content (discard semantics).
        disposeModelForPath(path);
        closeFileNow(path, true);
      },
    },
  });
}

export function closeFileNow(path: string, alreadyDisposed = false): void {
  if (!alreadyDisposed) disposeModelForPath(path);
  void closeLspDocument(path);
  const nextDirty = { ...getState().dirtyPaths };
  delete nextDirty[path];
  setState((s) => {
    const openFiles = s.openFiles.filter((f) => normPath(f.path) !== normPath(path));
    let activePath = s.activePath;
    let secondaryPath = s.secondaryPath;
    if (activePath && normPath(activePath) === normPath(path)) {
      activePath = openFiles.length > 0 ? openFiles[openFiles.length - 1].path : null;
    }
    if (secondaryPath && normPath(secondaryPath) === normPath(path)) {
      secondaryPath = activePath && normPath(activePath) !== normPath(path)
        ? activePath
        : openFiles.length > 0
          ? openFiles[0].path
          : null;
    }
    return {
      openFiles,
      activePath,
      secondaryPath,
      dirtyPaths: nextDirty,
      diagnostics: s.diagnostics.filter((d) => normPath(d.file) !== normPath(path)),
      lspDiagnostics: s.lspDiagnostics.filter((d) => normPath(d.file) !== normPath(path)),
      splitEnabled: openFiles.length === 0 ? false : s.splitEnabled,
    };
  });
  if (getState().workspace) void refreshOutline(getState().activePath);
}

export function toggleSplitEditor(): void {
  const s = getState();
  if (s.splitEnabled) {
    setState({ splitEnabled: false, secondaryPath: null, activeGroup: 1 });
    return;
  }
  if (s.openFiles.length === 0) return;
  const second =
    s.openFiles.find((f) => normPath(f.path) !== normPath(s.activePath ?? ""))?.path ??
    s.activePath;
  setState({ splitEnabled: true, secondaryPath: second, activeGroup: 2 });
}

export async function createWorkspaceEntry(parent: string, name: string, isDir: boolean): Promise<void> {
  try {
    const res = await api.createWorkspaceEntry(parent, name, isDir);
    await refreshTree();
    if (!isDir) await openFile(res.path);
    pushToast("success", `Created ${isDir ? "folder" : "file"} ${name}`);
  } catch (e) {
    pushToast("error", errText(e));
  }
}

export async function renameWorkspaceEntry(path: string, newName: string): Promise<void> {
  const model = getModelForPath(path);
  const wasDirty = Boolean(getState().dirtyPaths[path]);
  const unsavedText = model && wasDirty ? model.getValue() : null;
  try {
    const nextPath = await api.renameWorkspaceEntry(path, newName);
    closeFileNow(path);
    await refreshTree();
    await openFile(nextPath);
    if (unsavedText !== null) {
      const m = getModelForPath(nextPath);
      if (m) {
        m.setValue(unsavedText);
        markDirty(nextPath, true, unsavedText);
      }
    }
    pushToast("success", `Renamed to ${newName}`);
  } catch (e) {
    pushToast("error", errText(e));
  }
}

export async function deleteWorkspaceEntry(path: string): Promise<void> {
  try {
    await api.deleteWorkspaceEntry(path);
    if (getState().openFiles.some((f) => normPath(f.path) === normPath(path))) {
      closeFileNow(path);
    }
    await refreshTree();
    pushToast("success", `Deleted ${basename(path)}`);
  } catch (e) {
    pushToast("error", errText(e));
  }
}

export async function revealInExplorer(path: string): Promise<void> {
  try {
    await api.revealInExplorer(path);
  } catch (e) {
    pushToast("error", errText(e));
  }
}

// ---- Diagnostics ----

export function scheduleCheck(path: string, text: string): void {
  const key = normalizeKey(path);
  const existing = checkTimers.get(key);
  if (existing !== undefined) window.clearTimeout(existing);
  const handle = window.setTimeout(() => {
    checkTimers.delete(key);
    void runCheckForFile(path, text);
  }, 380);
  checkTimers.set(key, handle);
}

export async function runCheckForFile(path: string, text: string): Promise<void> {
  if (!path.toLowerCase().endsWith(".vyk")) return;
  const key = normalizeKey(path);
  try {
    const diags = await api.checkVykFile(path, text, false);
    const stillCurrent = getModelForPath(path)?.getValue() ?? text;
    if (stillCurrent !== text) return; // Buffer changed while checking; newer timer will update.
    checkedContents.set(key, checkedContents.get(key) ?? text);
    setState((s) => ({
      diagnostics: [
        ...s.diagnostics.filter((d) => normPath(d.file) !== normPath(path)),
        ...diags.map((d) => ({ ...d, file: path })),
      ],
    }));
  } catch (e) {
    logIde("Check", `check failed for ${path}: ${errText(e)}`);
  }
}

export async function checkActiveFileNow(): Promise<void> {
  const target = activeVykFile();
  if (!target) {
    pushToast("info", "No .vyk file is open to check.");
    return;
  }
  const model = getModelForPath(target);
  const text = model ? model.getValue() : (await api.readWorkspaceFile(target)).content;
  await runCheckForFile(target, text);
  setState({ bottomVisible: true, bottomTab: "problems" });
  const all = getState();
  const count = all.diagnostics.filter(
    (d) => normPath(d.file) === normPath(target) && d.severity === "error",
  ).length;
  pushToast(count === 0 ? "success" : "info", `Checked ${basename(target)}: ${count} error(s)`);
}

export async function checkAllWorkspace(): Promise<void> {
  const s = getState();
  if (!s.workspace) return;
  try {
    const diskDiags = await api.checkAllFiles();
    // Overlay unsaved open buffers so Problems reflects what the user sees.
    const overlayFiles: Array<{ path: string; text: string }> = [];
    for (const [p, dirty] of Object.entries(s.dirtyPaths)) {
      if (!dirty || !p.toLowerCase().endsWith(".vyk")) continue;
      const model = getModelForPath(p);
      if (model) overlayFiles.push({ path: p, text: model.getValue() });
    }
    const overlayDiags: typeof diskDiags = [];
    for (const f of overlayFiles) {
      const d = await api.checkVykFile(f.path, f.text, false);
      overlayDiags.push(...d.map((x) => ({ ...x, file: f.path })));
    }
    const dirtyNorms = new Set(overlayFiles.map((f) => normPath(f.path)));
    setState({
      diagnostics: [
        ...diskDiags.filter((d) => !dirtyNorms.has(normPath(d.file))),
        ...overlayDiags,
      ],
    });
  } catch (e) {
    logIde("Check", `project check failed: ${errText(e)}`);
  }
}

async function refreshOutline(path: string | null): Promise<void> {
  if (!path || !path.toLowerCase().endsWith(".vyk")) {
    setState({ outline: [] });
    return;
  }
  const model = getModelForPath(path);
  if (!model) {
    setState({ outline: [] });
    return;
  }
  const text = model.getValue();
  // Prefer real project_index AST symbol positions for the active file when saved;
  // also parse current in-memory model via LSP documentSymbol when LSP is up.
  if (getState().lspRunning) {
    try {
      await syncLspDocument(path, text);
      const { lspCall } = await import("./lspClient");
      const res = (await lspCall("textDocument/documentSymbol", {
        textDocument: { uri: (await import("./buffers")).lspUriForPath(path) },
      })) as Array<{ name: string; range: { start: { line: number; character: number } } }> | null;
      if (Array.isArray(res) && getState().activePath === path) {
        setState({
          outline: res.map((s) => ({
            name: s.name,
            kind: "symbol",
            line: s.range.start.line + 1,
            col: s.range.start.character + 1,
          })),
        });
        return;
      }
    } catch {
      // Fall back to project index below.
    }
  }
  const idx = getState().projectIndex;
  if (idx) {
    const doc = idx.documents.find(
      (d) => normPath(d.uri.replace(/^file:\/\//, "").replace(/\//g, "\\")) === normPath(path),
    );
    if (doc) {
      setState({
        outline: doc.symbols.map((s) => ({ name: s.name, kind: s.kind, line: s.line, col: s.column })),
      });
      return;
    }
  }
  setState({ outline: [] });
}

// ---- Jobs / execution ----

export async function runJobRequest(
  req: JobRequest,
  options?: { bottomTab?: "output" | "build" | "problems"; silentPanel?: boolean },
): Promise<number | null> {
  const s = getState();
  const needsWorkspace = !("kind" in req && req.kind === "new_project");
  if (needsWorkspace && !s.workspace) {
    pushToast("error", "Open a folder or create a project first.");
    return null;
  }
  // Auto-save dirty buffers before running/compiling so compiler sees current code.
  await saveAllDirtyFiles();
  if (!options?.silentPanel) {
    setState({
      bottomVisible: true,
      bottomTab: options?.bottomTab ?? "output",
      selectedOutputJobId: null,
    });
  }
  try {
    const jobId = await api.startJob(req);
    if (options?.bottomTab === "problems") setState({ bottomTab: "output" });
    return jobId;
  } catch (e) {
    pushToast("error", errText(e));
    logIde("Job", `failed to start: ${errText(e)}`);
    return null;
  }
}

export async function runCurrentFileInterpreter(): Promise<void> {
  const file = activeVykFile();
  if (!file) {
    pushToast("error", "Open a .vyk source file to run.");
    return;
  }
  await runJobRequest({ kind: "run_file", file });
}

export async function buildCurrentFile(): Promise<void> {
  const file = activeVykFile();
  if (!file) {
    pushToast("error", "Open a .vyk source file to build.");
    return;
  }
  await runJobRequest({ kind: "build_file", file, output: null });
}

export async function buildAndRunNative(): Promise<void> {
  const file = activeVykFile();
  if (!file) {
    pushToast("error", "Open a .vyk source file to build & run.");
    return;
  }
  await runJobRequest({ kind: "build_and_run", file });
}

export async function runWasmInNode(): Promise<void> {
  const file = activeVykFile();
  if (!file) {
    pushToast("error", "Open a .vyk source file to compile to WebAssembly.");
    return;
  }
  if (getState().toolchain && !getState().toolchain?.nodeBin) {
    pushToast("error", "Node.js is not installed/detected on PATH (needed to run WASM locally).");
  }
  await runJobRequest({ kind: "run_wasm", file });
}

export async function targetWasmBuild(): Promise<void> {
  const file = activeVykFile();
  if (!file) return;
  await runJobRequest({ kind: "target_wasm", file });
}

export async function targetWebBuild(): Promise<void> {
  const file = activeVykFile();
  if (!file) return;
  await runJobRequest({ kind: "target_web", file });
}

export async function runProjectTests(): Promise<void> {
  if (!getState().workspace) {
    pushToast("error", "Open a project folder to run `vykro test`.");
    return;
  }
  await runJobRequest({ kind: "test_project" }, { bottomTab: "build" });
}

export async function lintActiveFile(): Promise<void> {
  const file = activeVykFile();
  if (!file) return;
  await runJobRequest({ kind: "lint_file", file });
}

export async function formatActiveFileWithCli(): Promise<void> {
  const target = activeEditorTarget();
  if (!target || !target.toLowerCase().endsWith(".vyk")) {
    pushToast("info", "Open a .vyk file to format with vykro fmt.");
    return;
  }
  await runJobRequest({ kind: "format_file", file: target }, { silentPanel: true });
}

export async function cancelJobById(jobId: number): Promise<void> {
  try {
    await api.cancelJob(jobId);
  } catch (e) {
    pushToast("error", errText(e));
  }
}

// ---- Git ----

export async function refreshScm(): Promise<void> {
  if (!getState().workspace) {
    setState({ scmStatus: null, gitRepo: null });
    return;
  }
  try {
    const status = await api.gitStatus();
    setState({ scmStatus: status, gitRepo: status.isRepo, gitUnavailableReason: status.reason });
    if (status.isRepo) {
      try {
        const log = await api.gitLog();
        setState({ scmLog: log });
      } catch {
        setState({ scmLog: [] });
      }
    } else {
      setState({ scmLog: [], scmDiff: "", scmDiffTitle: "" });
    }
  } catch (e) {
    setState({ gitRepo: false, gitUnavailableReason: errText(e) });
  }
}

export async function openGitDiff(path: string | null, staged: boolean, label: string): Promise<void> {
  setState({ scmDiffLoading: true });
  try {
    const res = await api.gitDiff(path, staged);
    setState({ scmDiff: res.diff, scmDiffTitle: label, scmDiffLoading: false });
  } catch (e) {
    setState({ scmDiff: errText(e), scmDiffTitle: label, scmDiffLoading: false });
  }
}

export async function gitStagePaths(paths: string[]): Promise<void> {
  await runJobRequest({ kind: "git", action: "stage", paths }, { silentPanel: true });
  window.setTimeout(() => void refreshScm(), 400);
}

export async function gitUnstagePaths(paths: string[]): Promise<void> {
  await runJobRequest({ kind: "git", action: "unstage", paths }, { silentPanel: true });
  window.setTimeout(() => void refreshScm(), 400);
}

export async function gitCommitStaged(): Promise<void> {
  const msg = getState().commitMessage.trim();
  if (!msg) {
    pushToast("error", "Enter a commit message first.");
    return;
  }
  const jobId = await runJobRequest(
    { kind: "git", action: "commit", message: msg },
    { silentPanel: true },
  );
  if (jobId !== null) {
    setState({ commitMessage: "" });
    window.setTimeout(() => void refreshScm(), 600);
    window.setTimeout(() => void refreshScm(), 1800);
  }
}

// ---- VPM ----

export async function refreshVpm(): Promise<void> {
  const s = getState();
  if (!s.workspace || !s.hasManifest) {
    setState({ vpmOverview: null });
    return;
  }
  setState({ vpmLoading: true });
  try {
    const overview = await api.getVpmOverview();
    setState({ vpmOverview: overview, vpmLoading: false });
  } catch (e) {
    setState({ vpmLoading: false });
    logIde("VPM", errText(e));
  }
}

// ---- Docs ----

export async function loadDocsList(): Promise<void> {
  try {
    const docs = await api.listDocs();
    setState({ docs, docsError: null });
  } catch (e) {
    setState({ docsError: errText(e) });
  }
}

export async function openDoc(relativePath: string): Promise<void> {
  try {
    const content = await api.readDoc(relativePath);
    setState({ openDocPath: relativePath, openDocContent: content });
  } catch (e) {
    pushToast("error", errText(e));
  }
}

// ---- UI helpers ----

export function openPalette(mode: "command" | "file" | "symbol"): void {
  setState({ paletteMode: mode });
}

export function closePalette(): void {
  setState({ paletteMode: null });
}

export function openBottomTab(tab: import("./store").BottomTab): void {
  setState((s) => ({
    bottomTab: tab,
    bottomVisible: !(s.bottomTab === tab && s.bottomVisible),
  }));
}

export function selectActivity(activity: import("./store").ActivityId): void {
  const s = getState();
  if (s.activeActivity === activity && s.sidebarVisible) {
    setState({ sidebarVisible: false });
    return;
  }
  setState({ activeActivity: activity, sidebarVisible: true });
}

export function canUseActivity(activity: import("./store").ActivityId): { enabled: boolean; reason: string } {
  const s = getState();
  switch (activity) {
    case "search":
      return s.workspace
        ? { enabled: true, reason: "Search files in workspace" }
        : { enabled: false, reason: "Open a folder to search across project files" };
    case "scm":
      if (!s.workspace) return { enabled: false, reason: "Open a folder to inspect Git status" };
      if (!s.toolchain?.gitBin)
        return { enabled: false, reason: "git executable was not found on PATH" };
      if (s.gitRepo === false)
        return { enabled: false, reason: "This folder is not inside a Git repository" };
      if (s.gitRepo === null)
        return { enabled: false, reason: "Checking Git repository status..." };
      return { enabled: true, reason: `Source Control (${s.scmStatus?.branch ?? "git"})` };
    case "vpm":
      return s.workspace && s.hasManifest
        ? { enabled: true, reason: "VPM packages and lockfile" }
        : {
            enabled: false,
            reason: s.workspace
              ? "No vykro.toml manifest in the open folder"
              : "Open a Vykro project folder containing vykro.toml",
          };
    case "testing":
      return s.workspace
        ? { enabled: true, reason: "Run project tests with vykro test" }
        : { enabled: false, reason: "Open a project folder to run tests" };
    default:
      return { enabled: true, reason: activity };
  }
}

export async function searchInWorkspace(options: import("./types").SearchOptions): Promise<import("./types").SearchResult> {
  return api.searchInWorkspace(options);
}

export {
  startDebugging,
  stopDebugSession,
  debugContinue,
  debugStepOver,
  debugStepInto,
  debugStepOut,
  debugPause,
  toggleBreakpoint,
} from "./dapClient";
