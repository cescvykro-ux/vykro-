import { useState } from "react";
import { useStudioState } from "./store";
import { runProjectTests } from "./actions";

export function TestingView() {
  const { workspace, jobResults } = useStudioState();
  const [running, setRunning] = useState(false);

  if (!workspace) return <div className="view testing empty">Open a project folder to run tests.</div>;

  const handleRunTests = async () => {
    setRunning(true);
    try {
      await runProjectTests();
    } finally {
      setRunning(false);
    }
  };

  return (
    <div className="view testing">
      <div className="toolbar">
        <button className="btn btn-sm run-btn" onClick={handleRunTests} disabled={running}>
          {running ? "Running tests…" : "Run Project Tests"}
        </button>
        <span className="note">Runs `vykro test` and streams real output.</span>
      </div>
      <div className="results">
        <h4>Recent test runs</h4>
        <ul>
          {jobResults
            .filter((j) => j.kind === "test")
            .slice(0, 20)
            .map((j) => (
              <li key={j.jobId} className={j.success ? "pass" : "fail"}>
                {j.label} — {j.cancelled ? "cancelled" : `exit ${j.exitCode}`} ({j.durationMs} ms)
              </li>
            ))}
        </ul>
        {jobResults.filter((j) => j.kind === "test").length === 0 && <p className="empty">No test runs yet.</p>}
      </div>
    </div>
  );
}