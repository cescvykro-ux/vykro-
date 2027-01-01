import { useStudioState } from "./store";

export function StatusBar() {
  const {
    theme,
    lspRunning,
    lspError,
    diagnostics,
    lspDiagnostics,
    gitRepo,
    scmStatus,
    toolchain,
    cursorPosition,
  } = useStudioState();

  const errors = [...diagnostics, ...lspDiagnostics].filter((d) => d.severity === "error").length;
  const warnings = [...diagnostics, ...lspDiagnostics].filter((d) => d.severity === "warning").length;
  const branch = scmStatus?.branch ?? (gitRepo ? "git" : null);

  return (
    <div className="statusbar">
      <div className="status-item branch">
        {branch ? `🌿 ${branch}` : "No Git"}
      </div>
      <div className="status-item separator">|</div>
      <div className={`status-item problems ${errors > 0 ? "has-errors" : ""}`}>
        {errors} error{s(errors)} · {warnings} warning{s(warnings)}
      </div>
      <div className="status-item separator">|</div>
      <div className="status-item toolchain">
        {toolchain?.vykroReady ? "vykro ready" : "vykro not ready"}
      </div>
      <div className="status-item separator">|</div>
      <div className={`status-item lsp ${lspRunning ? "running" : "stopped"}`}>
        {lspRunning ? "LSP: running" : lspError ? `LSP: ${lspError}` : "LSP: stopped"}
      </div>
      <div className="status-item separator">|</div>
      <div className="status-item theme">
        {theme === "dark" ? "🌙" : theme === "light" ? "☀️" : "▩"}
      </div>
      <div className="status-item separator">|</div>
      <div className="status-item cursor">
        Ln {cursorPosition.line}, Col {cursorPosition.column}
      </div>
      <div className="status-item encoding">UTF-8</div>
      <div className="status-item spaces">Spaces: 4</div>
    </div>
  );
}

function s(n: number): string {
  return n === 1 ? "" : "s";
}