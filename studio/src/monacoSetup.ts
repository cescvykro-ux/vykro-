import * as monaco from "monaco-editor";
import EditorWorker from "monaco-editor/esm/vs/editor/editor.worker?worker";

(typeof window !== "undefined" ? window : globalThis as any).MonacoEnvironment = {
  getWorker: () => new EditorWorker(),
};

// Exact keyword list from compiler/src/lexer/mod.rs
export const VYKRO_KEYWORDS = [
  "let",
  "mut",
  "const",
  "do",
  "give",
  "show",
  "when",
  "otherwise",
  "repeat",
  "times",
  "record",
  "choice",
  "match",
  "use",
  "attempt",
  "recover",
  "async",
  "await",
  "true",
  "false",
] as const;

monaco.languages.register({
  id: "vykro",
  extensions: [".vyk"],
  aliases: ["Vykro", "vykro"],
});

monaco.languages.setLanguageConfiguration("vykro", {
  comments: {
    lineComment: "//",
    blockComment: ["/*", "*/"],
  },
  brackets: [
    ["{", "}"],
    ["[", "]"],
    ["(", ")"],
  ],
  autoClosingPairs: [
    { open: "{", close: "}" },
    { open: "[", close: "]" },
    { open: "(", close: ")" },
    { open: '"', close: '"' },
  ],
  surroundingPairs: [
    { open: "{", close: "}" },
    { open: "[", close: "]" },
    { open: "(", close: ")" },
    { open: '"', close: '"' },
  ],
});

monaco.languages.setMonarchTokensProvider("vykro", {
  keywords: [...VYKRO_KEYWORDS],
  builtins: ["assert"],
  tokenizer: {
    root: [
      [/[a-zA-Z_][\w]*/, {
        cases: {
          "@keywords": "keyword",
          "@builtins": "predefined",
          "@default": "identifier",
        },
      }],
      { include: "@whitespace" },
      [/"(?:[^"\\]|\\.)*"/, "string"],
      [/"/, { token: "string", next: "@string" }],
      [/\b0[xX][0-9a-fA-F_]+\b/, "number.hex"],
      [/\b0[bB][01_]+\b/, "number.binary"],
      [/\b0[oO][0-7_]+\b/, "number.octal"],
      [/\d[\d_]*\.[\d_]+(?:[eE][+-]?\d+)?\b/, "number.float"],
      [/\d[\d_]*/, "number"],
      [/[{}()[\]]/, "@brackets"],
      [/->|:=|==|!=|<=|>=|&&|\|\|[+\-*/%=&<>!:|,;.]/, "delimiter.operator"],
    ],
    whitespace: [
      [/\s+/, "white"],
      [/\/\/.*$/, "comment"],
      [/\/\*/, { token: "comment", next: "@comment" }],
    ],
    comment: [
      [/\/\*/, { token: "comment", next: "@comment" }],
      [/\*\//, { token: "comment", next: "@pop" }],
      [/[^/*]+/, "comment"],
      [/[\/*]/, "comment"],
    ],
    string: [
      [/[^\\"]+/, "string"],
      [/\\./, "string.escape"],
      [/"/, { token: "string", next: "@pop" }],
    ],
  },
});

monaco.editor.defineTheme("vykro-dark", {
  base: "vs-dark",
  inherit: true,
  rules: [
    { token: "keyword", foreground: "c792ea", fontStyle: "bold" },
    { token: "predefined", foreground: "82aaff" },
    { token: "string", foreground: "c3e88d" },
    { token: "number", foreground: "f78c6c" },
    { token: "comment", foreground: "697098", fontStyle: "italic" },
    { token: "delimiter.operator", foreground: "89ddff" },
  ],
  colors: {
    "editor.background": "#161822",
    "editor.foreground": "#d6deeb",
    "editorLineNumber.foreground": "#5b647e",
    "editorLineNumber.activeForeground": "#c8d3f5",
    "editor.selectionBackground": "#2d3b55",
    "editor.lineHighlightBackground": "#1f2433",
    "editorCursor.foreground": "#82aaff",
    "editorIndentGuide.background1": "#242a3a",
    "editorIndentGuide.activeBackground1": "#3b4660",
    "editorWidget.background": "#1e2230",
    "editorWidget.border": "#363d52",
    "editorSuggestWidget.selectedBackground": "#2f3b56",
    "list.activeSelectionBackground": "#2f3b56",
    "list.hoverBackground": "#262c3d",
  },
});

monaco.editor.defineTheme("vykro-light", {
  base: "vs",
  inherit: true,
  rules: [
    { token: "keyword", foreground: "7c3aed", fontStyle: "bold" },
    { token: "predefined", foreground: "0369a1" },
    { token: "string", foreground: "15803d" },
    { token: "number", foreground: "c2410c" },
    { token: "comment", foreground: "6b7280", fontStyle: "italic" },
    { token: "delimiter.operator", foreground: "0e7490" },
  ],
  colors: {
    "editor.background": "#ffffff",
    "editor.foreground": "#1f2937",
    "editorLineNumber.foreground": "#9ca3af",
    "editorLineNumber.activeForeground": "#374151",
    "editor.selectionBackground": "#d7e3fc",
    "editor.lineHighlightBackground": "#f3f6fc",
    "editorCursor.foreground": "#2563eb",
    "editorWidget.background": "#f8fafc",
    "editorWidget.border": "#cbd5e1",
  },
});

monaco.editor.defineTheme("vykro-hc", {
  base: "hc-black",
  inherit: true,
  rules: [
    { token: "keyword", foreground: "ffff00", fontStyle: "bold" },
    { token: "string", foreground: "00ff80" },
    { token: "number", foreground: "ff8000" },
    { token: "comment", foreground: "9cdcfe" },
  ],
  colors: {
    "editor.background": "#000000",
    "editor.foreground": "#ffffff",
    "editorLineNumber.foreground": "#ffffff",
    "editorCursor.foreground": "#ffff00",
    "editor.selectionBackground": "#0033aa",
  },
});

export { monaco };

export function monacoThemeFor(theme: "dark" | "light" | "hc"): string {
  if (theme === "light") return "vykro-light";
  if (theme === "hc") return "vykro-hc";
  return "vykro-dark";
}