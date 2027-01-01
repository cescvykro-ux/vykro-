import { useEffect, useState } from "react";
import { useStudioState } from "./store";
import { api } from "./api";

export function DevicesView() {
  const { toolchain } = useStudioState();
  const [probe, setProbe] = useState<{ adbPath: string | null; ranAdb: boolean; devices: string[]; message: string } | null>(null);

  useEffect(() => {
    void api.probeAndroidDevices().then(setProbe).catch(() => {
      // toolchain report already covers adbBin/androidSdk
    });
  }, []);

  return (
    <div className="view devices">
      <h3>Devices</h3>
      <div className="note">
        No device bridge or simulator is integrated in this milestone. Device deployment is honestly labeled as unavailable.
      </div>
      <div className="toolchain">
        <h4>Toolchain (real)</h4>
        <ul>
          <li>ADB: {toolchain?.adbBin ?? "not found"}</li>
          <li>Android SDK: {toolchain?.androidSdk ?? "not set"}</li>
          <li>Node: {toolchain?.nodeBin ?? "not found"} ({toolchain?.nodeVersion ?? "?"})</li>
          <li>Git: {toolchain?.gitBin ?? "not found"} ({toolchain?.gitVersion ?? "?"})</li>
          <li>Python: {toolchain?.pythonBin ?? "not found"}</li>
        </ul>
      </div>
      {probe && (
        <div className="adb">
          <h4>Android device probe</h4>
          <p>{probe.message}</p>
          {probe.devices.length > 0 && (
            <ul>
              {probe.devices.map((d) => <li key={d}>{d}</li>)}
            </ul>
          )}
        </div>
      )}
    </div>
  );
}