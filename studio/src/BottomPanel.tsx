import { useEffect, useRef, useCallback } from "react";
import { useStudioState, setState } from "./store";
import { Terminal } from "@xterm/xterm";
import { FitAddon } from "@xterm/addon-fit";
import "@xterm/xterm/css/xterm.css";
import { terminalBus } from "./terminalBus";
import { api } from "./api";

export function BottomPanel() {
  const {
    bottomVisible,
    bottomHeight,
    bottomTab,
    diagnostics,
    lspDiagnostics,
    outputLog,
    jobResults,
    debugConsole,
    shells,
  } = useStudioState();

  const allDiagnostics = [...lspDiagnostics, ...diagnostics];

  const containerRef = useRef<HTMLDivElement>(null);
  const termRef = useRef<Terminal | null>(null);
  const ptyIdRef = useRef<number | null>(null);
  const dataUnsubRef = useRef<(() => void) | null>(null);
  const exitUnsubRef = useRef<(() => void) | null>(null);

  const openTerminal = useCallback(async () => {
    if (ptyIdRef.current !== null) return;
    const shellId = shells.find((s) => s.id === "powershell" || s.id === "bash" || s.id === "cmd")?.id ?? null;
    try {
      const opened = await api.ptyOpen(shellId, null, 80, 24);
      ptyIdRef.current = opened.ptyId;
      dataUnsubRef.current = terminalBus.onData(opened.ptyId, (bytes) => {
        termRef.current?.write(bytes);
      });
      exitUnsubRef.current = terminalBus.onExit(opened.ptyId, (_code) => {
        ptyIdRef.current = null;
        dataUnsubRef.current?.();
        exitUnsubRef.current?.();
      });
    } catch {
      // terminal start failed
    }
  }, [shells]);

  useEffect(() => {
    if (!bottomVisible || bottomTab !== "terminal" || !containerRef.current) return;
    if (!termRef.current && containerRef.current) {
      const term = new Terminal({
        cursorBlink: true,
        fontSize: 13,
        fontFamily: "'Consolas', 'Monaco', monospace",
        theme: { background: "#0b0e14" },
      });
      const fit = new FitAddon();
      term.loadAddon(fit);
      term.open(containerRef.current);
      fit.fit();
      termRef.current = term;

      term.onData((text: string) => {
        if (ptyIdRef.current !== null) void api.ptyWrite(ptyIdRef.current, text);
      });

      void openTerminal();
      window.addEventListener("resize", () => fit.fit());
    }
  }, [bottomVisible, bottomTab, openTerminal]);

  const allDiagnosticsSorted = allDiagnostics.slice().sort((a, b) =>
    a.file.localeCompare(b.file) || a.line - b.line || a.column - b.column
  );

  return (
    <div className={`bottom-panel ${bottomVisible ? "visible" : "collapsed"}`} style={{ height: `${bottomHeight}px` }}>
      <div className="bottom-tabs">
        {["problems", "output", "terminal", "debug", "build", "logs"].map((tab) => (
          <button
            key={tab}
            className={`bottom-tab ${bottomTab === tab ? "active" : ""}`}
            onClick={() => setState({ bottomTab: tab as "problems" | "output" | "terminal" | "debug" | "build" | "logs" })}
          >
            {tab}
          </button>
        ))}
      </div>
      <div className="bottom-content">
        {bottomTab === "problems" && (
          <div className="panel problems">
            <h4>Problems ({allDiagnostics.length})</h4>
            <ul>
              {allDiagnosticsSorted.slice(0, 200).map((d, i) => (
                <li key={i} className={`problem ${d.severity}`}>
                  <span className="loc">{d.file.split(/[\\/]/).pop()}:{d.line}:{d.column}</span>
                  <span className="sev">[{d.severity}]</span>
                  <span className="stage">[{d.stage}]</span>
                  <span className="msg">{d.message}</span>
                </li>
              ))}
            </ul>
          </div>
        )}
        {bottomTab === "output" && (
          <div className="panel output">
            <pre>{outputLog.slice(-300).map((l) => `[${l.stream}] ${l.text}`).join("")}</pre>
          </div>
        )}
        {bottomTab === "terminal" && (
          <div className="panel terminal">
            <div className="terminal-toolbar">
              <button className="btn btn-sm" onClick={openTerminal} disabled={ptyIdRef.current !== null}>
                New Terminal
              </button>
              <button
                className="btn btn-sm"
                onClick={() => void (ptyIdRef.current !== null ? api.ptyClose(ptyIdRef.current) : Promise.resolve())}
                disabled={ptyIdRef.current === null}
              >
                Kill
              </button>
            </div>
            <div className="terminal-view" ref={containerRef} />
          </div>
        )}
        {bottomTab === "debug" && (
          <div className="panel debug">
            <h4>Debug Console</h4>
            <pre>{debugConsole.slice(-150).map((l) => `[${l.category}] ${l.text}`).join("")}</pre>
          </div>
        )}
        {bottomTab === "build" && (
          <div className="panel build">
            <h4>Build / Test Results</h4>
            <ul>
              {jobResults.slice(0, 50).map((j) => (
                <li key={j.jobId} className={j.success ? "pass" : "fail"}>
                  {j.label} — {j.cancelled ? "cancelled" : `exit ${j.exitCode}`} ({j.durationMs} ms){j.artifact ? ` → ${j.artifact.split(/[\\/]/).pop() ?? j.artifact}` : ""}
                </li>
              ))}
            </ul>
          </div>
        )}
        {bottomTab === "logs" && (
          <div className="panel logs">
            <h4>IDE Logs</h4>
            <pre>{[]}</pre>
          </div>
        )}
      </div>
    </div>
  );
}