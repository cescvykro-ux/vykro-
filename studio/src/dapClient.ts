import { api, errText } from "./api";
import { normPath, getState, logIde, pushToast, setState } from "./store";
import type { DapStackFrame, DapVariable } from "./types";

let debugConsoleSeq = 1;

export function pushDebugConsole(category: string, text: string): void {
  const line = { id: debugConsoleSeq++, category, text };
  setState((s) => ({ debugConsole: [...s.debugConsole.slice(-2999), line] }));
}

export function breakpointsFor(path: string): number[] {
  const key = normPath(path);
  const map = getState().breakpoints;
  for (const [k, v] of Object.entries(map)) {
    if (k.toLowerCase() === key) return [...v].sort((a, b) => a - b);
  }
  return [];
}

export async function toggleBreakpoint(path: string, line: number): Promise<void> {
  const key = normPath(path);
  const existing = breakpointsFor(path);
  const next = existing.includes(line)
    ? existing.filter((l) => l !== line)
    : [...existing, line].sort((a, b) => a - b);
  setState((s) => {
    const nextMap = { ...s.breakpoints };
    for (const k of Object.keys(nextMap)) {
      if (k.toLowerCase() === key) delete nextMap[k];
    }
    if (next.length > 0) nextMap[key] = next;
    return { breakpoints: nextMap };
  });

  const s = getState();
  if (
    (s.debugStatus === "running" || s.debugStatus === "stopped") &&
    s.debugFile &&
    normPath(s.debugFile) === key
  ) {
    try {
      await api.dapRequest("setBreakpoints", {
        source: { path: s.debugFile },
        breakpoints: next.map((l) => ({ line: l })),
      });
    } catch (e) {
      pushDebugConsole("stderr", `Could not update breakpoints in debug adapter: ${errText(e)}\n`);
    }
  }
}

export async function removeAllBreakpoints(): Promise<void> {
  setState({ breakpoints: {} });
  const s = getState();
  if ((s.debugStatus === "running" || s.debugStatus === "stopped") && s.debugFile) {
    try {
      await api.dapRequest("setBreakpoints", {
        source: { path: s.debugFile },
        breakpoints: [],
      });
    } catch {
      // Session may be ending.
    }
  }
}

export async function startDebugging(file?: string | null): Promise<void> {
  const target = file ?? resolveDebuggableFile();
  if (!target) {
    pushToast("error", "Open or select a .vyk file before starting debugging.");
    return;
  }
  const s = getState();
  if (s.debugStatus === "starting") return;

  // Auto-save target and dirty buffers before running so debuggee sees current code.
  const { saveAllDirtyFiles, saveFile } = await import("./actions");
  if (s.dirtyPaths[target]) await saveFile(target);
  await saveAllDirtyFiles();

  setState({
    debugStatus: "starting",
    debugFile: target,
    debugLine: null,
    stackFrames: [],
    variables: [],
    selectedFrameId: null,
    scopesLoadedFor: null,
    debugConsole: [],
    bottomVisible: true,
    bottomTab: "debug",
  });
  pushDebugConsole("console", `Launching Vykro interpreter debugger for ${target}\n`);

  try {
    const bps = breakpointsFor(target);
    await api.debugLaunch(target, bps);
    setState((prev) => ({
      debugStatus: prev.debugStatus === "stopped" ? "stopped" : "running",
    }));
  } catch (e) {
    const msg = errText(e);
    setState({ debugStatus: "inactive", debugLine: null });
    pushDebugConsole("stderr", `${msg}\n`);
    pushToast("error", msg);
  }
}

export function resolveDebuggableFile(): string | null {
  const s = getState();
  const candidates = [s.activePath, s.secondaryPath, ...s.openFiles.map((f) => f.path)];
  for (const c of candidates) {
    if (c && c.toLowerCase().endsWith(".vyk")) return c;
  }
  return null;
}

export function handleDapEvent(msg: Record<string, unknown>): void {
  if (msg.type !== "event") return;
  const event = String(msg.event ?? "");
  const body = (msg.body ?? {}) as Record<string, unknown>;

  switch (event) {
    case "initialized":
      break;
    case "stopped": {
      const threadId = typeof body.threadId === "number" ? body.threadId : 1;
      const reason = typeof body.reason === "string" ? body.reason : "breakpoint";
      pushDebugConsole("console", `Stopped (${reason})\n`);
      setState({
        debugStatus: "stopped",
        debugLine: null,
        selectedFrameId: null,
        variables: [],
        scopesLoadedFor: null,
      });
      void (async () => {
        try {
          const st = await api.dapRequest("stackTrace", { threadId });
          if (getState().debugStatus !== "stopped") return;
          const bodyObj = (st.body ?? {}) as { stackFrames?: DapStackFrame[] };
          const frames = bodyObj.stackFrames ?? [];
          const first = frames[0];
          setState({
            stackFrames: frames,
            selectedFrameId: first?.id ?? null,
            debugLine: first?.line ?? null,
          });
          if (first) await loadFrameVariables(first.id, first.line);
        } catch (e) {
          pushDebugConsole("stderr", `stackTrace failed: ${errText(e)}\n`);
        }
      })();
      break;
    }
    case "continued":
      setState({ debugStatus: "running", debugLine: null });
      break;
    case "output": {
      const category = typeof body.category === "string" ? body.category : "stdout";
      const output = typeof body.output === "string" ? body.output : String(body.output ?? "");
      pushDebugConsole(category, output);
      break;
    }
    case "exited": {
      const code = typeof body.exitCode === "number" ? body.exitCode : -1;
      pushDebugConsole("console", `\nProgram exited with code ${code}.\n`);
      setState({
        debugStatus: "inactive",
        debugLine: null,
        stackFrames: [],
        variables: [],
        selectedFrameId: null,
        scopesLoadedFor: null,
      });
      break;
    }
    case "terminated":
      pushDebugConsole("console", "Debug session terminated.\n");
      void stopDebugSession();
      break;
    default:
      logIde("DAP", `event: ${event}`);
      break;
  }
}

export async function loadFrameVariables(frameId: number, line?: number): Promise<void> {
  try {
    const scopesResp = await api.dapRequest("scopes", { frameId });
    const scopesBody = (scopesResp.body ?? {}) as {
      scopes?: Array<{ name: string; variablesReference: number }>;
    };
    const scopes = scopesBody.scopes ?? [];
    const allVars: DapVariable[] = [];
    for (const scope of scopes) {
      if (scope.variablesReference > 0) {
        const varsResp = await api.dapRequest("variables", {
          variablesReference: scope.variablesReference,
        });
        const vb = (varsResp.body ?? {}) as { variables?: DapVariable[] };
        if (Array.isArray(vb.variables)) allVars.push(...vb.variables);
      }
    }
    setState((s) => ({
      variables: allVars,
      scopesLoadedFor: frameId,
      selectedFrameId: frameId,
      debugLine: s.debugStatus === "stopped" && line !== undefined ? line : s.debugLine,
    }));
  } catch (e) {
    logIde("DAP", `scopes/variables failed: ${errText(e)}`);
  }
}

export async function selectStackFrame(frameId: number): Promise<void> {
  const frame = getState().stackFrames.find((f) => f.id === frameId);
  setState({ selectedFrameId: frameId });
  await loadFrameVariables(frameId, frame?.line);
}

async function sendDapCommand(command: string, args: Record<string, unknown>): Promise<void> {
  try {
    await api.dapRequest(command, args);
  } catch (e) {
    pushDebugConsole("stderr", `${command} failed: ${errText(e)}\n`);
    pushToast("error", errText(e));
  }
}

export async function debugContinue(): Promise<void> {
  setState({ debugStatus: "running", debugLine: null });
  await sendDapCommand("continue", { threadId: 1 });
}

export async function debugStepOver(): Promise<void> {
  await sendDapCommand("next", { threadId: 1 });
}

export async function debugStepInto(): Promise<void> {
  await sendDapCommand("stepIn", { threadId: 1 });
}

export async function debugStepOut(): Promise<void> {
  await sendDapCommand("stepOut", { threadId: 1 });
}

export async function debugPause(): Promise<void> {
  await sendDapCommand("pause", { threadId: 1 });
}

export async function stopDebugSession(): Promise<void> {
  try {
    await api.dapStop();
  } catch (e) {
    logIde("DAP", `dap_stop warning: ${errText(e)}`);
  }
  setState({
    debugStatus: "inactive",
    debugLine: null,
    stackFrames: [],
    variables: [],
    selectedFrameId: null,
    scopesLoadedFor: null,
  });
}

export async function evaluateExpression(
  expression: string,
): Promise<{ ok: boolean; result: string; type?: string }> {
  const trimmed = expression.trim();
  if (!trimmed) return { ok: false, result: "Enter a variable name" };
  try {
    const frameId = getState().selectedFrameId ?? 1;
    const resp = await api.dapRequest("evaluate", {
      expression: trimmed,
      frameId,
      context: "repl",
    });
    if (resp.success === true && resp.body) {
      const b = resp.body as { result?: string; type?: string };
      return { ok: true, result: b.result ?? "", type: b.type };
    }
    return {
      ok: false,
      result: String(resp.message ?? "Evaluation failed (only variable names are supported while paused)"),
    };
  } catch (e) {
    return { ok: false, result: errText(e) };
  }
}
