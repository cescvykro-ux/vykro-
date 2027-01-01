import { useStudioState } from "./store";
import { EditorPane } from "./EditorPane";

export function EditorArea() {
  const {
    openFiles,
    activePath,
    secondaryPath,
    splitEnabled,
    activeGroup,
    workspace,
  } = useStudioState();

  const hasFiles = openFiles.length > 0;

  if (!hasFiles || !workspace) {
    return (
      <div className="editor-area empty">
        <div className="welcome">
          <h2>Vykro Studio</h2>
          <p>Open a folder or create a project to start editing .vyk files.</p>
          <p className="hint">Use File → Open Folder or create a new project.</p>
        </div>
      </div>
    );
  }

  return (
    <div className="editor-area split">
      <EditorPane
        group={1}
        path={activePath}
        isActive={activeGroup === 1}
      />
      {splitEnabled && secondaryPath && (
        <EditorPane
          group={2}
          path={secondaryPath}
          isActive={activeGroup === 2}
        />
      )}
    </div>
  );
}