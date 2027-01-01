import { api, errText } from "./api";
import { lspUriForPath, modelUriForPath, normalizeKey, pathForLspUri, pathForModelUri } from "./buffers";
import { editorBridge } from "./editorBus";
import { monaco } from "./monacoSetup";
import { getState, logIde, setState } from "./store";
import type { CheckDiagnostic, LspDiagnostic } from "./types";

let providersRegistered = false;
const docVersions = new Map<string, number>();
const openLspDocs = new Set<string>(); // normalized keys

type LspPosition = { line: number; character: number };
type LspRange = { start: LspPosition; end: LspPosition };

function toLspPosition(p: monaco.IPosition): LspPosition {
  return { line: p.lineNumber - 1, character: p.column - 1 };
}

function fromLspRange(r: LspRange): monaco.IRange {
  return {
    startLineNumber: r.start.line + 1,
    startColumn: r.start.character + 1,
    endLineNumber: r.end.line + 1,
    endColumn: r.end.character + 1,
  };
}

export function toLspPositionFromMonaco(p: monaco.IPosition): LspPosition {
  return toLspPosition(p);
}

export async function lspCall(method: string, params: unknown): Promise<unknown> {
  const resp = (await api.lspRequest(method, params)) as {
    result?: unknown;
    error?: { code?: number; message?: string };
  };
  if (resp && typeof resp === "object" && resp.error) {
    throw new Error(resp.error.message || `LSP error in ${method}`);
  }
  return resp?.result;
}

async function ensureDidOpen(path: string, text: string): Promise<void> {
  if (!getState().lspRunning) return;
  const key = normalizeKey(path);
  const uri = lspUriForPath(path);
  if (!openLspDocs.has(key)) {
    openLspDocs.add(key);
    docVersions.set(key, 1);
    await api.lspNotify("textDocument/didOpen", {
      textDocument: { uri, languageId: "vykro", version: 1, text },
    });
  }
}

export async function syncLspDocument(path: string, text: string): Promise<void> {
  if (!getState().lspRunning || !path.toLowerCase().endsWith(".vyk")) return;
  const key = normalizeKey(path);
  const uri = lspUriForPath(path);
  if (!openLspDocs.has(key)) {
    await ensureDidOpen(path, text);
    return;
  }
  const version = (docVersions.get(key) ?? 1) + 1;
  docVersions.set(key, version);
  await api.lspNotify("textDocument/didChange", {
    textDocument: { uri, version },
    contentChanges: [{ text }],
  });
}

export async function closeLspDocument(path: string): Promise<void> {
  const key = normalizeKey(path);
  if (!openLspDocs.has(key)) return;
  openLspDocs.delete(key);
  docVersions.delete(key);
  if (getState().lspRunning) {
    try {
      await api.lspNotify("textDocument/didClose", {
        textDocument: { uri: lspUriForPath(path) },
      });
    } catch {
      // Server may already be stopping; nothing else needed.
    }
  }
  const remaining = getState().lspDiagnostics.filter((d) => normalizeKey(d.file) !== key);
  setState({ lspDiagnostics: remaining });
}

export function lspDiagnosticsToMarkers(diags: CheckDiagnostic[]): void {
  // Group by normalized file path and apply to existing models.
  const byFile = new Map<string, CheckDiagnostic[]>();
  for (const d of diags) {
    const key = normalizeKey(d.file);
    const list = byFile.get(key);
    if (list) list.push(d);
    else byFile.set(key, [d]);
  }
  for (const model of monaco.editor.getModels()) {
    const p = pathForModelUri(model.uri);
    if (!p) continue;
    const list = byFile.get(normalizeKey(p)) ?? [];
    const markers: monaco.editor.IMarkerData[] = list.map((d) => {
      const lineCount = model.getLineCount();
      const startLine = Math.max(1, Math.min(lineCount, d.line || 1));
      const endLine = Math.max(startLine, Math.min(lineCount, d.endLine || startLine));
      const maxColStart = model.getLineMaxColumn(startLine);
      const maxColEnd = model.getLineMaxColumn(endLine);
      const startColumn = Math.max(1, Math.min(maxColStart, d.column || 1));
      let endColumn = Math.max(1, Math.min(maxColEnd, d.endColumn || startColumn + 1));
      if (startLine === endLine && endColumn <= startColumn) {
        endColumn = Math.min(maxColStart, startColumn + 1);
      }
      return {
        severity:
          d.severity === "error"
            ? monaco.MarkerSeverity.Error
            : d.severity === "warning"
              ? monaco.MarkerSeverity.Warning
              : monaco.MarkerSeverity.Info,
        message: `[${d.stage}] ${d.message}`,
        source: "vykro",
        startLineNumber: startLine,
        startColumn,
        endLineNumber: endLine,
        endColumn,
      };
    });
    monaco.editor.setModelMarkers(model, "vykro", markers);
  }
}

function mapCompletionKind(kind: number | undefined): monaco.languages.CompletionItemKind {
  switch (kind) {
    case 1: return monaco.languages.CompletionItemKind.Text;
    case 2: return monaco.languages.CompletionItemKind.Method;
    case 3: return monaco.languages.CompletionItemKind.Function;
    case 4: return monaco.languages.CompletionItemKind.Constructor;
    case 5: return monaco.languages.CompletionItemKind.Field;
    case 6: return monaco.languages.CompletionItemKind.Variable;
    case 7: return monaco.languages.CompletionItemKind.Class;
    case 8: return monaco.languages.CompletionItemKind.Interface;
    case 9: return monaco.languages.CompletionItemKind.Module;
    case 10: return monaco.languages.CompletionItemKind.Property;
    case 14: return monaco.languages.CompletionItemKind.Keyword;
    case 15: return monaco.languages.CompletionItemKind.Snippet;
    case 21: return monaco.languages.CompletionItemKind.Constant;
    default: return monaco.languages.CompletionItemKind.Variable;
  }
}

function registerProviders(): void {
  if (providersRegistered) return;
  providersRegistered = true;

  monaco.languages.registerCompletionItemProvider("vykro", {
    triggerCharacters: [".", " "],
    provideCompletionItems: async (model, position) => {
      const path = pathForModelUri(model.uri);
      if (!path || !getState().lspRunning) return { suggestions: [] };
      try {
        await syncLspDocument(path, model.getValue());
        const res = (await lspCall("textDocument/completion", {
          textDocument: { uri: lspUriForPath(path) },
          position: toLspPosition(position),
        })) as Array<Record<string, unknown>> | null;
        const items = Array.isArray(res) ? res : [];
        const word = model.getWordUntilPosition(position);
        const range = new monaco.Range(
          position.lineNumber,
          word.startColumn,
          position.lineNumber,
          word.endColumn,
        );
        return {
          suggestions: items.map((it) => {
            const label = String(it.label ?? "");
            const insertTextFormat = it.insertTextFormat === 2;
            return {
              label,
              kind: mapCompletionKind(it.kind as number | undefined),
              detail: typeof it.detail === "string" ? it.detail : undefined,
              insertText: typeof it.insertText === "string" ? it.insertText : label,
              insertTextRules: insertTextFormat
                ? monaco.languages.CompletionItemInsertTextRule.InsertAsSnippet
                : undefined,
              range,
            };
          }),
        };
      } catch (e) {
        logIde("LSP", `completion failed: ${errText(e)}`);
        return { suggestions: [] };
      }
    },
  });

  monaco.languages.registerHoverProvider("vykro", {
    provideHover: async (model, position) => {
      const path = pathForModelUri(model.uri);
      if (!path || !getState().lspRunning) return null;
      try {
        await syncLspDocument(path, model.getValue());
        const res = (await lspCall("textDocument/hover", {
          textDocument: { uri: lspUriForPath(path) },
          position: toLspPosition(position),
        })) as { contents?: { value?: string } | string | Array<{ value?: string } | string> } | null;
        if (!res || !res.contents) return null;
        const c = res.contents;
        let text = "";
        if (typeof c === "string") text = c;
        else if (Array.isArray(c)) {
          text = c.map((x) => (typeof x === "string" ? x : x.value ?? "")).join("\n\n");
        } else if (c.value) text = c.value;
        if (!text) return null;
        return { contents: [{ value: `\`\`\`text\n${text}\n\`\`\`` }] };
      } catch {
        return null;
      }
    },
  });

  monaco.languages.registerDefinitionProvider("vykro", {
    provideDefinition: async (model, position) => {
      const path = pathForModelUri(model.uri);
      if (!path || !getState().lspRunning) return [];
      try {
        await syncLspDocument(path, model.getValue());
        const res = (await lspCall("textDocument/definition", {
          textDocument: { uri: lspUriForPath(path) },
          position: toLspPosition(position),
        })) as Array<{ uri: string; range: LspRange }>;
        if (!Array.isArray(res)) return [];
        return res.map((loc) => ({
          uri: modelUriForPath(pathForLspUri(loc.uri)),
          range: fromLspRange(loc.range),
        }));
      } catch {
        return [];
      }
    },
  });

  monaco.languages.registerReferenceProvider("vykro", {
    provideReferences: async (model, position) => {
      const path = pathForModelUri(model.uri);
      if (!path || !getState().lspRunning) return [];
      try {
        await syncLspDocument(path, model.getValue());
        const res = (await lspCall("textDocument/references", {
          textDocument: { uri: lspUriForPath(path) },
          position: toLspPosition(position),
          context: { includeDeclaration: true },
        })) as Array<{ uri: string; range: LspRange }>;
        if (!Array.isArray(res)) return [];
        return res.map((loc) => ({
          uri: modelUriForPath(pathForLspUri(loc.uri)),
          range: fromLspRange(loc.range),
        }));
      } catch {
        return [];
      }
    },
  });

  monaco.languages.registerRenameProvider("vykro", {
    provideRenameEdits: async (model, position, newName) => {
      const path = pathForModelUri(model.uri);
      if (!path || !getState().lspRunning) return null;
      try {
        await syncLspDocument(path, model.getValue());
        const res = (await lspCall("textDocument/rename", {
          textDocument: { uri: lspUriForPath(path) },
          position: toLspPosition(position),
          newName,
        })) as { changes?: Record<string, Array<{ range: LspRange; newText: string }>> } | null;
        if (!res?.changes) return { edits: [] };
        const edits: monaco.languages.IWorkspaceTextEdit[] = [];
        for (const [uriStr, textEdits] of Object.entries(res.changes)) {
          const targetPath = pathForLspUri(uriStr);
          const resource = modelUriForPath(targetPath);
          const existingModel = monaco.editor.getModel(resource);
          for (const te of textEdits) {
            // Never fabricate blank models for files that are not open in the editor.
            if (!existingModel) continue;
            edits.push({
              resource,
              textEdit: { range: fromLspRange(te.range), text: te.newText },
              versionId: undefined,
            });
          }
        }
        return { edits };
      } catch (e) {
        logIde("LSP", `rename failed: ${errText(e)}`);
        return null;
      }
    },
  });

  monaco.languages.registerDocumentSymbolProvider("vykro", {
    provideDocumentSymbols: async (model) => {
      const path = pathForModelUri(model.uri);
      if (!path || !getState().lspRunning) return [];
      try {
        await syncLspDocument(path, model.getValue());
        const res = (await lspCall("textDocument/documentSymbol", {
          textDocument: { uri: lspUriForPath(path) },
        })) as Array<{
          name: string;
          kind: number;
          detail?: string;
          range: LspRange;
          selectionRange: LspRange;
          children?: unknown[];
        }> | null;
        if (!Array.isArray(res)) return [];
        return res.map((s) => ({
          name: s.name,
          detail: s.detail ?? "",
          kind: s.kind,
          range: fromLspRange(s.range),
          selectionRange: fromLspRange(s.selectionRange),
          children: [],
          tags: [],
        }));
      } catch {
        return [];
      }
    },
  });

  monaco.languages.registerSignatureHelpProvider("vykro", {
    signatureHelpTriggerCharacters: ["(", ","],
    provideSignatureHelp: async (model, position) => {
      const path = pathForModelUri(model.uri);
      if (!path || !getState().lspRunning) return null;
      try {
        await syncLspDocument(path, model.getValue());
        const res = (await lspCall("textDocument/signatureHelp", {
          textDocument: { uri: lspUriForPath(path) },
          position: toLspPosition(position),
        })) as monaco.languages.SignatureHelp | null;
        if (!res || !res.signatures) return null;
        return {
          value: res,
          dispose: () => {},
        };
      } catch {
        return null;
      }
    },
  });

  monaco.languages.registerDocumentFormattingEditProvider("vykro", {
    provideDocumentFormattingEdits: async (model) => {
      const path = pathForModelUri(model.uri);
      if (!path || !getState().lspRunning) return [];
      try {
        await syncLspDocument(path, model.getValue());
        const res = (await lspCall("textDocument/formatting", {
          textDocument: { uri: lspUriForPath(path) },
          options: { tabSize: model.getOptions().tabSize, insertSpaces: true },
        })) as Array<{ range: LspRange; newText: string }> | null;
        if (!Array.isArray(res) || res.length === 0) return [];
        return res.map((e) => {
          // Guard u32::MAX end line from compiler formatter.
          const range = fromLspRange(e.range);
          if (range.endLineNumber > model.getLineCount()) {
            return {
              range: {
                startLineNumber: range.startLineNumber,
                startColumn: range.startColumn,
                endLineNumber: model.getLineCount(),
                endColumn: model.getLineMaxColumn(model.getLineCount()),
              },
              text: e.newText,
            };
          }
          return { range, text: e.newText };
        });
      } catch (err) {
        logIde("LSP", `formatting unavailable: ${errText(err)}`);
        return [];
      }
    },
  });

  // Editor opener routes LSP navigation URIs to our guarded openFile action via the editor bridge.
  monaco.editor.registerEditorOpener({
    openCodeEditor: async (_source, resource, selectionOrPosition) => {
      const path = pathForModelUri(resource);
      if (!path) return false;
      const bridge = editorBridge();
      if (bridge) {
        let line: number | undefined;
        let column: number | undefined;
        if (selectionOrPosition) {
          if ("startLineNumber" in selectionOrPosition) {
            line = selectionOrPosition.startLineNumber;
            column = selectionOrPosition.startColumn;
          } else {
            line = selectionOrPosition.lineNumber;
            column = selectionOrPosition.column;
          }
        }
        bridge.revealPosition(path, line, column);
        return true;
      }
      return false;
    },
  });
}

export function handleLspNotification(msg: Record<string, unknown>): void {
  const method = msg.method;
  if (method === "textDocument/publishDiagnostics") {
    const params = msg.params as { uri?: string; diagnostics?: LspDiagnostic[] } | undefined;
    if (!params?.uri) return;
    const filePath = pathForLspUri(params.uri);
    const key = normalizeKey(filePath);
    const mapped: CheckDiagnostic[] = (params.diagnostics ?? []).map((d) => ({
      file: filePath,
      line: d.range.start.line + 1,
      column: d.range.start.character + 1,
      endLine: d.range.end.line + 1,
      endColumn: d.range.end.character + 1,
      severity: d.severity === 1 ? "error" : d.severity === 2 ? "warning" : "info",
      stage: "lsp",
      message: d.message,
    }));
    setState((s) => ({
      lspDiagnostics: [
        ...s.lspDiagnostics.filter((d) => normalizeKey(d.file) !== key),
        ...mapped,
      ],
    }));
  }
}

export async function startLspService(root: string, force = false): Promise<boolean> {
  try {
    setState({ lspError: null });
    await api.lspStart(force);
    openLspDocs.clear();
    docVersions.clear();
    setState({ lspRunning: true });
    registerProviders();
    logIde("LSP", `vykro lsp initialized for ${root}`);
    for (const f of getState().openFiles) {
      if (!f.path.toLowerCase().endsWith(".vyk")) continue;
      const model = monaco.editor.getModel(modelUriForPath(f.path));
      if (model) {
        try {
          await ensureDidOpen(f.path, model.getValue());
        } catch (e) {
          logIde("LSP", `didOpen failed for ${f.path}: ${errText(e)}`);
        }
      }
    }
    return true;
  } catch (e) {
    const msg = errText(e);
    setState({ lspRunning: false, lspError: msg });
    logIde("LSP", `failed to start vykro lsp: ${msg}`);
    return false;
  }
}

export async function stopLspService(): Promise<void> {
  openLspDocs.clear();
  docVersions.clear();
  try {
    await api.lspStop();
  } catch (e) {
    logIde("LSP", `stop warning: ${errText(e)}`);
  }
  setState({ lspRunning: false, lspDiagnostics: [] });
}
