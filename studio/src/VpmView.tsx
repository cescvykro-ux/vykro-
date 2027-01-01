import { useEffect, useState } from "react";
import { useStudioState } from "./store";
import { refreshVpm } from "./actions";

export function VpmView() {
  const { workspace, hasManifest, vpmOverview } = useStudioState();
  const [refreshing, setRefreshing] = useState(false);

  useEffect(() => {
    void refreshVpm();
  }, []);

  if (!workspace) return <div className="view vpm empty">Open a folder to use VPM.</div>;
  if (!hasManifest)
    return (
      <div className="view vpm empty">
        No <code>vykro.toml</code> manifest in the open folder. Create one to manage packages.
      </div>
    );
  if (!vpmOverview) return <div className="view vpm empty">Loading VPM overview…</div>;

  const handleAction = async (_action: string) => {
    setRefreshing(true);
    try {
      // VPM actions run as jobs via start_job in actions.ts; here we trigger refresh after.
      await refreshVpm();
      setRefreshing(false);
    } catch (e) {
      setRefreshing(false);
      // error surfaced via toasts in actions.ts
    }
  };

  return (
    <div className="view vpm">
      <div className="overview">
        <div className="kv">
          <div><strong>Package:</strong> {vpmOverview.packageName ?? "(none)"}</div>
          <div><strong>Version:</strong> {vpmOverview.packageVersion ?? "(none)"}</div>
          <div><strong>Targets:</strong> {(vpmOverview.applicationTargets ?? []).join(", ") || "(none)"}</div>
          <div><strong>Dependencies:</strong> {vpmOverview.dependencies.length}</div>
          <div><strong>Lockfile entries:</strong> {vpmOverview.lockfileCount}</div>
          <div><strong>Registry:</strong> {vpmOverview.registryEnv ?? "(default)"}</div>
          <div><strong>Signature valid:</strong> {String(vpmOverview.signatureValid)}</div>
        </div>
        {vpmOverview.reason && <div className="reason">{vpmOverview.reason}</div>}
        {vpmOverview.manifestError && <div className="error">Manifest: {vpmOverview.manifestError}</div>}
        {vpmOverview.lockfileError && <div className="error">Lockfile: {vpmOverview.lockfileError}</div>}
      </div>

      <div className="toolbar">
        <button className="btn btn-sm" onClick={() => void handleAction("lock")} disabled={refreshing}>
          Lock
        </button>
        <button className="btn btn-sm" onClick={() => void handleAction("install")} disabled={refreshing}>
          Install
        </button>
        <button className="btn btn-sm" onClick={() => void handleAction("sign_lock")} disabled={refreshing}>
          Sign Lockfile
        </button>
        <button className="btn btn-sm" onClick={() => void handleAction("verify_lock")} disabled={refreshing}>
          Verify Lockfile
        </button>
        <button className="btn btn-sm" onClick={() => void refreshVpm()} disabled={refreshing}>
          {refreshing ? "…" : "Refresh"}
        </button>
      </div>

      <div className="deps">
        <h4>Dependencies</h4>
        {vpmOverview.dependencies.length === 0 && <p className="empty">No dependencies declared.</p>}
        <ul>
          {vpmOverview.dependencies.map((d) => (
            <li key={d.name}>
              <strong>{d.name}</strong> {d.requirement}<br />
              <span className="muted">source: {d.lockedSource ?? "(unlocked)"} &nbsp; digest: {d.lockedDigest ?? "(none)"}</span>
            </li>
          ))}
        </ul>
      </div>
    </div>
  );
}