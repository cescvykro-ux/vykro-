import { useState, useEffect, useCallback } from "react";
import { useStudioState } from "./store";
import { selectActivity, canUseActivity } from "./actions";
import { ExplorerView } from "./ExplorerView";
import { SearchView } from "./SearchView";
import { ScmView } from "./ScmView";
import { RunView } from "./RunView";
import { ExtensionsView } from "./ExtensionsView";
import { VpmView } from "./VpmView";
import { TestingView } from "./TestingView";
import { AIView } from "./AIView";
import { DevicesView } from "./DevicesView";

type ActivityId = Parameters<typeof selectActivity>[0];

const ACTIVITIES: Array<{ id: ActivityId; label: string; title: string }> = [
  { id: "explorer", label: "Explorer", title: "File Explorer" },
  { id: "search", label: "Search", title: "Search in Files" },
  { id: "scm", label: "Source Control", title: "Source Control (Git)" },
  { id: "run", label: "Run/Debug", title: "Run and Debug" },
  { id: "extensions", label: "Extensions", title: "Extensions" },
  { id: "vpm", label: "VPM", title: "Vykro Package Manager" },
  { id: "testing", label: "Testing", title: "Testing" },
  { id: "ai", label: "AI", title: "AI Assistant" },
  { id: "devices", label: "Devices", title: "Devices" },
];

const VIEW_COMPONENTS: Record<ActivityId, React.FC> = {
  explorer: ExplorerView,
  search: SearchView,
  scm: ScmView,
  run: RunView,
  extensions: ExtensionsView,
  vpm: VpmView,
  testing: TestingView,
  ai: AIView,
  devices: DevicesView,
};

export function SideBar() {
  const {
    sidebarVisible,
    sidebarWidth,
    activeActivity,
  } = useStudioState();
  const [width, setWidth] = useState(sidebarWidth);
  const [isResizing, setIsResizing] = useState(false);

  useEffect(() => {
    setWidth(sidebarWidth);
  }, [sidebarWidth]);

  if (!sidebarVisible) {
    return (
      <div className="sidebar collapsed" style={{ width: `${width}px` }}>
        <div className="activity-bar collapsed" />
      </div>
    );
  }

  const handleMouseDown = useCallback(
    (e: React.MouseEvent) => {
      e.preventDefault();
      setIsResizing(true);
    },
    []
  );

  useEffect(() => {
    if (!isResizing) return;
    const move = (ev: MouseEvent) => {
      const x = ev.clientX;
      const clamped = Math.min(640, Math.max(190, x));
      setWidth(clamped);
    };
    const up = () => setIsResizing(false);
    window.addEventListener("mousemove", move);
    window.addEventListener("mouseup", up);
    return () => {
      window.removeEventListener("mousemove", move);
      window.removeEventListener("mouseup", up);
    };
  }, [isResizing]);

  return (
    <div className="sidebar" style={{ width: `${width}px` }}>
      <div
        className="activity-bar"
        onMouseDown={handleMouseDown}
        style={{ cursor: isResizing ? "col-resize" : "default" }}
      >
        {ACTIVITIES.map((a) => {
          const enabled = canUseActivity(a.id);
          const active = activeActivity === a.id;
          return (
            <button
              key={a.id}
              className={`activity-item ${active ? "active" : ""} ${!enabled.enabled ? "disabled" : ""}`}
              title={!enabled.enabled ? `${a.title} — ${enabled.reason}` : a.title}
              onClick={() => {
                if (enabled.enabled) selectActivity(a.id);
              }}
            >
              <span className="activity-icon">{activityIcon(a.id)}</span>
              <span className="activity-label">{a.label}</span>
            </button>
          );
        })}
      </div>
      <div className="sidebar-content">
        <ViewHeader activity={activeActivity} />
        <ViewBody activity={activeActivity} enabled={canUseActivity(activeActivity).enabled} />
      </div>
    </div>
  );
}

function ViewHeader({ activity }: { activity: ActivityId }) {
  const a = ACTIVITIES.find((x) => x.id === activity)!;
  return <div className="view-header"><span>{a.title}</span></div>;
}

function ViewBody({
  activity,
  enabled,
}: {
  activity: ActivityId;
  enabled: boolean;
}) {
  const Comp = VIEW_COMPONENTS[activity];
  if (!enabled) {
    return (
      <div className="view-disabled">
        <p>{disabledReason(activity)}</p>
      </div>
    );
  }
  return <Comp />;
}

function disabledReason(activity: ActivityId): string {
  switch (activity) {
    case "search": return "Open a folder to search across project files.";
    case "scm": return "Open a folder inside a Git repository to use Source Control.";
    case "vpm": return "Open a folder containing a vykro.toml manifest to use VPM.";
    case "testing": return "Open a project folder to run tests.";
    default: return "";
  }
}

function activityIcon(id: ActivityId): string {
  const icons: Record<ActivityId, string> = {
    explorer: "📂",
    search: "🔍",
    scm: "🌿",
    run: "▶",
    extensions: "🧩",
    vpm: "📦",
    testing: "✅",
    ai: "✨",
    devices: "📱",
  };
  return icons[id];
}