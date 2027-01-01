import { useStudioState } from "./store";
import {
  runCurrentFileInterpreter,
  buildCurrentFile,
  buildAndRunNative,
  runWasmInNode,
  runProjectTests,
  lintActiveFile,
  formatActiveFileWithCli,
  startDebugging,
  stopDebugSession,
  debugContinue,
  debugStepOver,
  debugStepInto,
  debugStepOut,
  debugPause,
} from "./actions";

export function RunView() {
  const {
    debugStatus,
    debugFile,
    debugLine,
    stackFrames,
    selectedFrameId,
    variables,
    jobResults,
    outputLog,
  } = useStudioState();

  const isRunning = debugStatus === "running" || debugStatus === "starting";
  const isStopped = debugStatus === "stopped";

  return (
    <div className="view run">
      <div className="toolbar">
        <button className="btn btn-sm run-btn" onClick={() => void runCurrentFileInterpreter()} title="Run current .vyk file (Ctrl+F5)">
          ▶ Run
        </button>
        <button className="btn btn-sm build-btn" onClick={() => void buildCurrentFile()} title="Build native .exe (Ctrl+Shift+B)">
          🛠 Build
        </button>
        <button className="btn btn-sm" onClick={() => void buildAndRunNative()} title="Build & Run">
          Build & Run
        </button>
        <button className="btn btn-sm" onClick={() => void runWasmInNode()} title="Compile to WASM & run in Node">
          WASM
        </button>
        <button className="btn btn-sm" onClick={() => void runProjectTests()} title="Run project tests">
          Test
        </button>
        <button className="btn btn-sm" onClick={() => void lintActiveFile()} title="Lint current file">
          Lint
        </button>
        <button className="btn btn-sm" onClick={() => void formatActiveFileWithCli()} title="Format current file">
          Format
        </button>
      </div>

      <div className="divider">Debug</div>
      <div className="debug-toolbar">
        <button className="btn btn-sm debug-btn" onClick={() => void startDebugging()} disabled={isRunning} title="Start Debugging (F5)">
          {debugStatus === "starting" ? "Starting…" : "Start Debug"}
        </button>
        <button className="btn btn-sm debug-btn" onClick={() => void debugContinue()} disabled={!isStopped} title="Continue (F5)">
          ▶ Continue
        </button>
        <button className="btn btn-sm debug-btn" onClick={() => void debugPause()} disabled={!isRunning} title="Pause">
          ⏸ Pause
        </button>
        <button className="btn btn-sm debug-btn" onClick={() => void debugStepOver()} disabled={!isStopped} title="Step Over (F10)">
          ⏭ Step Over
        </button>
        <button className="btn btn-sm debug-btn" onClick={() => void debugStepInto()} disabled={!isStopped} title="Step Into (F11)">
          ⏬ Step Into
        </button>
        <button className="btn btn-sm debug-btn" onClick={() => void debugStepOut()} disabled={!isStopped} title="Step Out (Shift+F11)">
          ⏫ Step Out
        </button>
        <button className="btn btn-sm danger" onClick={() => void stopDebugSession()} disabled={debugStatus === "inactive"} title="Stop (Shift+F5)">
          ⏹ Stop
        </button>
      </div>

      <div className="debug-status">
        <span className={`status-dot ${debugStatus}`}></span>
        <span>{debugFile ? debugFile.split(/[\\/]/).pop() ?? debugFile : "No file"}</span>
        {debugLine !== null && <span className="line">Line {debugLine}</span>}
      </div>

      {stackFrames.length > 0 && (
        <div className="stack">
          <h4>Call Stack</h4>
          <ul>
            {stackFrames.map((f) => (
              <li key={f.id} className={f.id === selectedFrameId ? "active" : ""} onClick={() => {
                // handled by dapClient selectStackFrame
              }}>
                {f.name} ({f.source?.path?.split(/[\\/]/).pop() ?? f.source?.name ?? "?"}:{f.line})
              </li>
            ))}
          </ul>
        </div>
      )}

      {variables.length > 0 && (
        <div className="variables">
          <h4>Variables</h4>
          <ul>
            {variables.map((v) => (
              <li key={v.name}>
                <strong>{v.name}</strong>: {v.value}
              </li>
            ))}
          </ul>
        </div>
      )}

      <div className="jobs">
        <h4>Recent Jobs</h4>
        <ul>
          {jobResults.slice(0, 20).map((job) => (
            <li key={job.jobId} className={job.success ? "success" : "failure"}>
              {job.label} — {job.cancelled ? "cancelled" : `exit ${job.exitCode}`} ({job.durationMs} ms)
              {job.artifact && <span className="artifact">→ {job.artifact.split(/[\\/]/).pop()}</span>}
            </li>
          ))}
        </ul>
      </div>

      <div className="jobs">
        <h4>Output</h4>
        <div className="output-log">
          {outputLog.slice(-50).map((line, i) => (
            <div key={i} className={`output-line ${line.stream}`}>{line.text}</div>
          ))}
        </div>
      </div>
    </div>
  );
}