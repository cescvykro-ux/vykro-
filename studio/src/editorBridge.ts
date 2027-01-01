import type { monaco } from "./monacoSetup";
import { getModelForPath, modelUriForPath } from "./buffers";
import { activeEditorTarget } from "./actions";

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

export class MonacoEditorBridge implements EditorBridge {
  private onReveal: ((path: string, line?: number, column?: number) => void) | null = null;
  private onFormat: (() => Promise<void>) | null = null;
  private onFocus: (() => void) | null = null;

  setEditor(_editor: monaco.editor.IStandaloneCodeEditor | null): void {}

  setHandlers({
    onRevealPosition,
    onFormatActive,
    onFocusActive,
  }: {
    onRevealPosition: (path: string, line?: number, column?: number) => void;
    onFormatActive: () => Promise<void>;
    onFocusActive: () => void;
  }): void {
    this.onReveal = onRevealPosition;
    this.onFormat = onFormatActive;
    this.onFocus = onFocusActive;
  }

  revealPosition(path: string, line?: number, column?: number): void {
    if (this.onReveal) this.onReveal(path, line, column);
  }

  formatActive(): Promise<void> {
    if (this.onFormat) return this.onFormat();
    return Promise.resolve();
  }

  focusActive(): void {
    if (this.onFocus) this.onFocus();
  }

  getActiveEditor(): monaco.editor.IStandaloneCodeEditor | null {
    return null;
  }

  getActivePath(): string | null {
    return activeEditorTarget();
  }

  getModelForPath(path: string): monaco.editor.ITextModel | null {
    return getModelForPath(path);
  }

  getModelUriForPath(path: string): monaco.Uri {
    return modelUriForPath(path);
  }
}

export const editorBridgeInstance = new MonacoEditorBridge();