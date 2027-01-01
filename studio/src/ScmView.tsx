import { useEffect, useState } from "react";
import { useStudioState, getState } from "./store";
import {
  refreshScm,
  gitStagePaths,
  gitUnstagePaths,
  gitCommitStaged,
  openGitDiff,
} from "./actions";

export function ScmView() {
  const { workspace, scmStatus, scmDiff, scmDiffLoading, scmLog } = useStudioState();
  const [commitMessage, setCommitMessage] = useState(getState().commitMessage);

  useEffect(() => {
    void refreshScm();
    setCommitMessage(getState().commitMessage);
  }, []);

  if (!workspace) return <div className="view scm empty">Open a folder to inspect Git status.</div>;
  if (scmStatus && !scmStatus.gitAvailable) {
    return <div className="view scm empty">Git executable not found on PATH.</div>;
  }
  if (!scmStatus) return <div className="view scm empty">Checking Git status…</div>;
  if (!scmStatus.isRepo) return <div className="view scm empty">This folder is not inside a Git repository.</div>;

  const changed = scmStatus.files.filter((f) => f.code !== " ");
  const staged = scmStatus.files.filter((f) => f.staged);

  const handleCommit = async () => {
    // Sync local message into store via a direct commit call that reads store state
    (getState as any).commitMessage = commitMessage;
    await gitCommitStaged();
    setCommitMessage("");
  };

  return (
    <div className="view scm">
      <div className="header">
        <span className="branch">🌿 {scmStatus.branch}</span>
        <span className="count">{changed.length} changed</span>
      </div>
      <div className="toolbar">
        <button className="btn btn-sm" onClick={() => void refreshScm()} title="Refresh">↻</button>
      </div>
      <ul className="file-list">
        {changed.map((f) => (
          <li key={f.path} className="file-item">
            <span className={`status ${f.staged ? "staged" : "unstaged"}`}>{f.staged ? "●" : "○"}</span>
            <span className="path" title={f.path} onClick={() => void openGitDiff(f.path, f.staged, f.path)}>{f.path}</span>
            <button className="btn btn-sm" onClick={() => f.staged ? void gitUnstagePaths([f.path]) : void gitStagePaths([f.path])}>
              {f.staged ? "Unstage" : "Stage"}
            </button>
          </li>
        ))}
      </ul>
      <div className="commit">
        <textarea
          className="commit-input"
          placeholder="Commit message…"
          value={commitMessage}
          onChange={(e) => setCommitMessage(e.currentTarget.value)}
        />
        <button className="btn btn-sm commit-btn" onClick={handleCommit} disabled={!commitMessage.trim() || staged.length === 0}>
          Commit ({staged.length})
        </button>
      </div>
      {scmDiff && !scmDiffLoading && (
        <div className="diff-preview">
          <div className="diff-title">{scmDiff}</div>
        </div>
      )}
      <div className="log">
        <h4>Recent commits</h4>
        <ul>{scmLog.map((c) => <li key={c.hash}>{c.hash.slice(0, 7)} — {c.subject}</li>)}</ul>
      </div>
    </div>
  );
}