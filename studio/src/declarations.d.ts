declare module "xterm" {
  export class Terminal {
    constructor(opts?: any);
    loadAddon(addon: any): void;
    open(element: HTMLElement): void;
    write(data: string | Uint8Array): void;
    onData(cb: (data: string) => void): void;
    clear(): void;
    resize(cols?: number, rows?: number): void;
    focus(): void;
  }
}
declare module "@xterm/addon-fit" {
  export class FitAddon {
    constructor();
    fit(): void;
  }
}
declare module "monaco-editor/esm/vs/editor/edcore.main.js" {
  export const monaco: any;
}
declare module "monaco-editor/esm/vs/editor/editor.worker?worker" {
  class EditorWorker extends Worker {
    constructor();
  }
  export default EditorWorker;
}
