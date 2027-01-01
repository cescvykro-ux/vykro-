import { useEffect, useState } from "react";
import { MenuBar } from "./MenuBar";
import { SideBar } from "./SideBar";
import { EditorArea } from "./EditorArea";
import { BottomPanel } from "./BottomPanel";
import { StatusBar } from "./StatusBar";
import { CommandPalette } from "./CommandPalette";
import { Modals } from "./Modals";
import { setState } from "./store";
import { initStudio, openPalette } from "./actions";

export function App() {
  const [initialized, setInitialized] = useState(false);

  useEffect(() => {
    let mounted = true;
    (async () => {
      await initStudio();
      if (mounted) setInitialized(true);
    })();
    return () => {
      mounted = false;
    };
  }, []);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.ctrlKey && e.shiftKey && e.key === "P") {
        e.preventDefault();
        openPalette("command");
      }
      if (e.ctrlKey && e.shiftKey && e.key === "O") {
        e.preventDefault();
        void import("./actions").then((m) => m.pickAndOpenFolder());
      }
      if (e.ctrlKey && e.key === "s") {
        e.preventDefault();
        void import("./actions").then((m) => m.saveActiveFile());
      }
      if (e.ctrlKey && e.key === "b") {
        e.preventDefault();
        void import("./actions").then((m) => m.buildCurrentFile());
      }
      if (e.key === "F5" && !e.shiftKey) {
        e.preventDefault();
        void import("./actions").then((m) => m.startDebugging());
      }
      if (e.shiftKey && e.key === "F5") {
        e.preventDefault();
        void import("./actions").then((m) => m.stopDebugSession());
      }
      if (e.key === "F9") {
        e.preventDefault();
      }
      if (e.ctrlKey && e.key === "`") {
        e.preventDefault();
        setState({ bottomTab: "terminal", bottomVisible: true });
      }
      if (e.ctrlKey && e.key === "\\") {
        e.preventDefault();
        void import("./actions").then((m) => m.toggleSplitEditor());
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);

  if (!initialized) {
    return <div className="app loading">Loading Vykro Studio…</div>;
  }

  return (
    <div className="app">
      <MenuBar />
      <div className="workspace">
        <SideBar />
        <div className="editor-wrap">
          <EditorArea />
        </div>
      </div>
      <BottomPanel />
      <StatusBar />
      <CommandPalette />
      <Modals />
    </div>
  );
}