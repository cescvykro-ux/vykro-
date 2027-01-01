import { useStudioState } from "./store";
import {
  pickAndOpenFolder,
  closeWorkspaceFolder,
  runCurrentFileInterpreter,
  buildCurrentFile,
  buildAndRunNative,
  runWasmInNode,
  runProjectTests,
  saveActiveFile,
  toggleSplitEditor,
  startDebugging,
  stopDebugSession,
} from "./actions";

export function MenuBar() {
  const { workspace, debugStatus } = useStudioState();
  const disabled = !workspace;
  const debugDisabled = disabled || debugStatus !== "inactive";

  return (
    <div className="menubar">
      <div className="menu">
        <span className="menu-title">File</span>
        <div className="menu-items">
          <div className="menu-item" onClick={() => void pickAndOpenFolder()}>Open Folder…</div>
          <div className="menu-item" onClick={() => void closeWorkspaceFolder()}>Close Folder</div>
          <div className="menu-divider" />
          <div className="menu-item" onClick={() => void saveActiveFile()}>
            Save (Ctrl+S)
          </div>
          <div className="menu-divider" />
          <div className="menu-item danger" onClick={() => (window as any).__vykroQuitApp?.()}>
            Exit
          </div>
        </div>
      </div>
      <div className="menu">
        <span className="menu-title">Edit</span>
        <div className="menu-items">
          <div className="menu-item">Undo</div>
          <div className="menu-item">Redo</div>
          <div className="menu-divider" />
          <div className="menu-item">Cut</div>
          <div className="menu-item">Copy</div>
          <div className="menu-item">Paste</div>
        </div>
      </div>
      <div className="menu">
        <span className="menu-title">Run</span>
        <div className="menu-items">
          <div className={`menu-item${disabled ? " disabled" : ""}`} onClick={() => void runCurrentFileInterpreter()}>
            Run (Ctrl+F5)
          </div>
          <div className={`menu-item${disabled ? " disabled" : ""}`} onClick={() => void buildCurrentFile()}>
            Build Native (Ctrl+Shift+B)
          </div>
          <div className={`menu-item${disabled ? " disabled" : ""}`} onClick={() => void buildAndRunNative()}>
            Build & Run
          </div>
          <div className={`menu-item${disabled ? " disabled" : ""}`} onClick={() => void runWasmInNode()}>
            Compile & Run WASM
          </div>
          <div className={`menu-item${disabled ? " disabled" : ""}`} onClick={() => void runProjectTests()}>
            Test
          </div>
          <div className="menu-divider" />
          <div className={`menu-item${debugDisabled ? " disabled" : ""}`} onClick={() => void startDebugging()}>
            Start Debugging (F5)
          </div>
          <div className={`menu-item${debugStatus === "inactive" ? " disabled" : ""}`} onClick={() => void stopDebugSession()}>
            Stop Debugging (Shift+F5)
          </div>
        </div>
      </div>
      <div className="menu">
        <span className="menu-title">View</span>
        <div className="menu-items">
          <div className="menu-item" onClick={() => void toggleSplitEditor()}>
            Split Editor
          </div>
          <div className="menu-item">Command Palette (Ctrl+Shift+P)</div>
        </div>
      </div>
    </div>
  );
}