import { useEffect, useRef, useCallback } from "react";
import { useStudioState } from "./store";
import { monaco } from "./monacoSetup";
import {
  markDirty,
  saveFile,
  saveFileAsDialog,
  formatActiveFileWithCli,
  requestCloseFile,
  scheduleCheck,
} from "./actions";
import { syncLspDocument } from "./lspClient";
import { getOrCreateModel, getModelForPath } from "./buffers";

export interface EditorPaneProps {
  group: 1 | 2;
  path: string | null;
  isActive: boolean;
}

export function EditorPane({ group, path, isActive }: EditorPaneProps) {
  const { dirtyPaths } = useStudioState();
  const editorRef = useRef<monaco.editor.IStandaloneCodeEditor | null>(null);

  useEffect(() => {
    return () => {};
  }, []);

  const handleMount = useCallback((el: HTMLDivElement) => {
    if (!el || !path) return;
    if (editorRef.current) return;

    const existing = getModelForPath(path);
    if (!existing) {
      getOrCreateModel(path, "");
    }

    const editor = monaco.editor.create(el, {
      value: "",
      language: path.toLowerCase().endsWith(".vyk") ? "vykro" : "plaintext",
      theme: monacoThemeForStore(),
      minimap: { enabled: true },
      lineNumbers: "on",
      glyphMargin: true,
      roundedSelection: false,
      scrollBeyondLastLine: false,
      readOnly: false,
      cursorBlinking: "smooth",
      fontSize: 14,
      fontFamily: "'Consolas', 'Monaco', monospace",
      automaticLayout: true,
    } as monaco.editor.IStandaloneEditorConstructionOptions);

    const model = getModelForPath(path);
    if (model) editor.setModel(model);
    editorRef.current = editor;

    const editorModel = editor.getModel();
    if (editorModel) {
      const onChange = editorModel.onDidChangeContent(() => {
        const text = editorModel.getValue();
        markDirty(path, true, text);
        scheduleCheck(path, text);
        void syncLspDocument(path, text).catch(() => {});
      });
      const onCursor = editor.onDidChangeCursorPosition(() => {
        // Cursor position could be pushed to store here.
      });

      return () => {
        onChange.dispose();
        onCursor.dispose();
        editor.dispose();
        editorRef.current = null;
      };
    }
  }, [path]);

  useEffect(() => {
    if (!editorRef.current || !path) return;
    const editor = editorRef.current;
    const model = getModelForPath(path);
    if (model && editor.getModel() !== model) {
      editor.setModel(model);
    }
    monaco.editor.setTheme(monacoThemeForStore());
    editor.layout();
  }, [path, isActive]);

  if (!path) return null;

  const isDirty = Boolean(dirtyPaths[path]);
  const name = path.split(/[\\/]/).pop() ?? path;

  return (
    <div className={`editor-pane group-${group} ${isDirty ? "dirty" : ""}`}>
      <div className="editor-toolbar">
        <span className="editor-title" title={path}>
          {isDirty ? "● " : ""}{name}
        </span>
        <div className="editor-actions">
          <button className="btn btn-sm" onClick={() => void saveFile(path)} title="Save">
            Save
          </button>
          <button className="btn btn-sm" onClick={saveFileAsDialog} title="Save As…">
            Save As…
          </button>
          <button className="btn btn-sm" onClick={() => void formatActiveFileWithCli()} title="Format (vykro fmt)">
            Format
          </button>
          <button className="btn btn-sm danger" onClick={() => requestCloseFile(path)} title="Close file">
            ✕
          </button>
        </div>
      </div>
      <div className="editor-container" ref={handleMount} />
    </div>
  );
}

function monacoThemeForStore(): string {
  const t = document.documentElement.dataset.theme;
  if (t === "light") return "vykro-light";
  if (t === "hc") return "vykro-hc";
  return "vykro-dark";
}