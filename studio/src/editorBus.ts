import type { monaco } from "./monacoSetup";

export interface EditorBridge {
  revealPosition: (path: string, line?: number, column?: number) => void;
  formatActive: () => Promise<void>;
  focusActive: () => void;
  getActiveEditor: () => monaco.editor.IStandaloneCodeEditor | null;
}

let bridge: EditorBridge | null = null;

export function registerEditorBridge(b: EditorBridge | null): void {
  bridge = b;
}

export function editorBridge(): EditorBridge | null {
  return bridge;
}
