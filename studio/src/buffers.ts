import { monaco } from "./monacoSetup";

const pathToUri = new Map<string, monaco.Uri>();
const uriStringToPath = new Map<string, string>();
const lspUriToPathMap = new Map<string, string>();

export function normalizeKey(p: string): string {
  return p.replace(/\//g, "\\").replace(/^\\\\\?\\/, "").toLowerCase();
}

/** Canonical `file:///` URI identical to Rust `paths::path_to_file_uri`. */
export function pathToFileUri(path: string): string {
  const clean = path.replace(/^\\\\\?\\/, "").replace(/\\/g, "/");
  const prefixed = clean.startsWith("/") ? clean : `/${clean}`;
  const bytes = new TextEncoder().encode(prefixed);
  let out = "file://";
  for (const b of bytes) {
    const ch = String.fromCharCode(b);
    if (
      (b >= 65 && b <= 90) ||
      (b >= 97 && b <= 122) ||
      (b >= 48 && b <= 57) ||
      ch === "/" ||
      ch === ":" ||
      ch === "-" ||
      ch === "_" ||
      ch === "." ||
      ch === "~"
    ) {
      out += ch;
    } else {
      out += `%${b.toString(16).toUpperCase().padStart(2, "0")}`;
    }
  }
  return out;
}

export function fileUriToPath(uri: string): string | null {
  if (!uri.startsWith("file://")) return null;
  let rest = uri.slice("file://".length);
  const bytes: number[] = [];
  for (let i = 0; i < rest.length; i++) {
    if (rest[i] === "%" && i + 2 < rest.length) {
      bytes.push(parseInt(rest.slice(i + 1, i + 3), 16));
      i += 2;
    } else {
      const code = rest.charCodeAt(i);
      // UTF-8 encode non-ASCII raw characters safely
      if (code < 128) {
        bytes.push(code);
      } else {
        const enc = new TextEncoder().encode(rest[i]);
        for (const b of enc) bytes.push(b);
      }
    }
  }
  const decoded = new TextDecoder().decode(new Uint8Array(bytes));
  rest = decoded;
  const driveMatch = /^\/([A-Za-z]:)\//.exec(rest);
  if (driveMatch) {
    return rest.slice(1).replace(/\//g, "\\");
  }
  return rest;
}

export function modelUriForPath(path: string): monaco.Uri {
  const key = normalizeKey(path);
  const existing = pathToUri.get(key);
  if (existing) return existing;
  const uri = monaco.Uri.from({
    scheme: "vykro-model",
    authority: "local",
    path: `/${encodeURIComponent(key)}`,
  });
  // Rebuild with deterministic plain-string serialization we control:
  const custom = monaco.Uri.parse(`vykro-model://local/${encodeURIComponent(key)}`);
  const chosen = custom.toString().length > 0 ? custom : uri;
  pathToUri.set(key, chosen);
  uriStringToPath.set(chosen.toString(), path);
  return chosen;
}

export function pathForModelUri(uri: monaco.Uri): string | null {
  const mapped = uriStringToPath.get(uri.toString());
  if (mapped) return mapped;
  if (uri.scheme === "file") {
    const decoded = uri.toString(true);
    return fileUriToPath(decoded);
  }
  return null;
}

export function lspUriForPath(path: string): string {
  const u = pathToFileUri(path);
  lspUriToPathMap.set(u, path);
  return u;
}

export function pathForLspUri(uri: string): string {
  const exact = lspUriToPathMap.get(uri);
  if (exact) return exact;
  // Case-insensitive key fallback for Windows paths
  const key = uri.toLowerCase();
  for (const [k, v] of lspUriToPathMap) {
    if (k.toLowerCase() === key) return v;
  }
  const decoded = fileUriToPath(uri);
  return decoded ?? uri;
}

export function getOrCreateModel(path: string, content: string): monaco.editor.ITextModel {
  const uri = modelUriForPath(path);
  const existing = monaco.editor.getModel(uri);
  if (existing) {
    if (existing.getValue() !== content) {
      // Only overwrite if model not dirty-edited by user; caller decides via openFile cache.
    }
    return existing;
  }
  const lang = path.toLowerCase().endsWith(".vyk")
    ? "vykro"
    : path.toLowerCase().endsWith(".toml")
      ? "ini"
      : "plaintext";
  return monaco.editor.createModel(content, lang, uri);
}

export function getModelForPath(path: string): monaco.editor.ITextModel | null {
  return monaco.editor.getModel(modelUriForPath(path));
}

export function disposeModelForPath(path: string): void {
  const existing = monaco.editor.getModel(modelUriForPath(path));
  if (existing) existing.dispose();
}
