import { useStudioState, getState } from "./store";
import { openFile, closePalette } from "./actions";

export function CommandPalette() {
  const { paletteMode } = useStudioState();
  if (!paletteMode) return null;

  const items = paletteItems(paletteMode);

  return (
    <div className="palette-overlay" onClick={closePalette}>
      <div className="palette" onClick={(e) => e.stopPropagation()}>
        <input
          autoFocus
          className="palette-input"
          placeholder={paletteMode === "command" ? "Command…" : paletteMode === "file" ? "File…" : "Symbol…"}
        />
        <ul>
          {items.map((item, i) => (
            <li key={i} className="palette-item" onClick={() => { void item.action(); closePalette(); }}>
              {item.label}
            </li>
          ))}
        </ul>
      </div>
    </div>
  );
}

type PaletteItem = { label: string; action: () => Promise<void> | undefined };

function paletteItems(mode: "command" | "file" | "symbol"): PaletteItem[] {
  const tree = getState().tree;
  if (mode === "command") {
    return [
      { label: "Open Folder", action: () => import("./actions").then((m) => m.pickAndOpenFolder()) },
      { label: "Run Current File", action: () => import("./actions").then((m) => m.runCurrentFileInterpreter()) },
      { label: "Build Native", action: () => import("./actions").then((m) => m.buildCurrentFile()) },
      { label: "Run Tests", action: () => import("./actions").then((m) => m.runProjectTests()) },
      { label: "Format File", action: () => import("./actions").then((m) => m.formatActiveFileWithCli()) },
    ];
  }
  if (mode === "file") {
    return tree.map((f) => ({ label: f.path, action: () => void openFile(f.path) }));
  }
  if (mode === "symbol") {
    return [];
  }
  return [];
}