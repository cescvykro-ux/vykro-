export interface WorkspaceInfo {
  root: string;
  name: string;
}

export interface FileNode {
  name: string;
  path: string;
  relativePath: string;
  isDir: boolean;
  children: FileNode[] | null;
}

export interface FileContent {
  path: string;
  content: string;
}

export interface ShellInfo {
  id: string;
  label: string;
  program: string;
  args: string[];
}

export interface ToolchainReport {
  vykroBin: string | null;
  vykroVersion: string | null;
  vykroReady: boolean;
  vcvars: string | null;
  linker: string | null;
  nativeReady: boolean;
  nativeError: string | null;
  nodeBin: string | null;
  nodeVersion: string | null;
  gitBin: string | null;
  gitVersion: string | null;
  pythonBin: string | null;
  adbBin: string | null;
  androidSdk: string | null;
  webview2Present: boolean;
  shells: ShellInfo[];
}

export interface AndroidDeviceProbe {
  adbPath: string | null;
  ranAdb: boolean;
  devices: string[];
  message: string;
}

export interface CheckDiagnostic {
  file: string;
  line: number;
  column: number;
  endLine: number;
  endColumn: number;
  severity: string;
  stage: string;
  message: string;
}

export type VpmAction = "lock" | "install" | "add" | "remove" | "sign_lock" | "verify_lock";
export type GitAction = "stage" | "unstage" | "commit";

export type JobRequest =
  | { kind: "run_file"; file: string }
  | { kind: "build_file"; file: string; output?: string | null }
  | { kind: "build_and_run"; file: string }
  | { kind: "target_wasm"; file: string }
  | { kind: "target_web"; file: string }
  | { kind: "run_wasm"; file: string }
  | { kind: "test_project" }
  | { kind: "lint_file"; file: string }
  | { kind: "format_file"; file: string }
  | { kind: "new_project"; parent_dir: string; name: string }
  | { kind: "vpm"; action: VpmAction; name?: string | null; version?: string | null }
  | { kind: "git"; action: GitAction; message?: string | null; paths?: string[] | null };

export interface ProcessStartedPayload {
  jobId: number;
  label: string;
  kind: string;
  command: string;
}

export interface ProcessStepPayload {
  jobId: number;
  stepIndex: number;
  totalSteps: number;
  command: string;
}

export interface ProcessOutputPayload {
  jobId: number;
  stream: "stdout" | "stderr" | "system";
  text: string;
}

export interface ProcessExitPayload {
  jobId: number;
  label: string;
  kind: string;
  exitCode: number | null;
  success: boolean;
  cancelled: boolean;
  durationMs: number;
  artifact: string | null;
}

export interface RunningJobInfo {
  jobId: number;
  label: string;
  kind: string;
}

export interface GitFileStatus {
  code: string;
  path: string;
  fullPath: string;
  staged: boolean;
}

export interface GitStatusResult {
  gitAvailable: boolean;
  isRepo: boolean;
  branch: string | null;
  repoRoot: string | null;
  files: GitFileStatus[];
  clean: boolean;
  reason: string | null;
}

export interface GitDiffResult {
  diff: string;
  isBinary: boolean;
}

export interface GitCommitInfo {
  hash: string;
  subject: string;
}

export interface VpmDependencyInfo {
  name: string;
  requirement: string;
  kind: string;
  lockedSource: string | null;
  lockedDigest: string | null;
}

export interface VpmOverview {
  hasManifest: boolean;
  packageName: string | null;
  packageVersion: string | null;
  applicationTargets: string[] | null;
  manifestError: string | null;
  dependencies: VpmDependencyInfo[];
  hasLockfile: boolean;
  lockfileCount: number;
  lockfileError: string | null;
  signaturePresent: boolean;
  publicKeyPresent: boolean;
  signatureValid: boolean | null;
  signatureMessage: string | null;
  registryEnv: string | null;
  cachedPackages: string[];
  reason: string | null;
}

export interface SearchOptions {
  query: string;
  caseSensitive?: boolean;
  regex?: boolean;
  wholeWord?: boolean;
  includeGlob?: string;
}

export interface SearchMatch {
  file: string;
  relativePath: string;
  line: number;
  column: number;
  lineText: string;
  previewStart: number;
}

export interface SearchResult {
  matches: SearchMatch[];
  filesSearched: number;
  truncated: boolean;
  error: string | null;
}

export interface AiConfigPublic {
  configured: boolean;
  baseUrl: string;
  model: string;
  hasApiKey: boolean;
  apiKeySource: string;
}

export interface AiChatMessage {
  role: "system" | "user" | "assistant";
  content: string;
}

export interface AiChatResult {
  content: string;
  model: string;
  promptTokens: number | null;
  completionTokens: number | null;
}

export interface ProposedEdit {
  path: string;
  newContent: string;
  expectedOriginal?: string | null;
}

export interface EditPreview {
  path: string;
  original: string;
  proposed: string;
  unifiedDiff: string;
  changed: boolean;
}

export interface EditApplyResult {
  path: string;
  applied: boolean;
  message: string;
}

export interface DocEntry {
  relativePath: string;
  title: string;
  sizeBytes: number;
}

export interface PtyOpened {
  ptyId: number;
  program: string;
  label: string;
}

export interface ProjectSymbol {
  name: string;
  kind: string;
  line: number;
  column: number;
}

export interface ProjectDocument {
  uri: string;
  symbols: ProjectSymbol[];
  diagnostics: number;
}

export interface ProjectIndex {
  name: string;
  root: string;
  targets: string[];
  documents: ProjectDocument[];
}

// DAP structures from vykro dap
export interface DapStackFrame {
  id: number;
  name: string;
  line: number;
  column: number;
  source?: { path?: string; name?: string };
}

export interface DapVariable {
  name: string;
  value: string;
  type: string;
  variablesReference: number;
}

export interface DapScope {
  name: string;
  variablesReference: number;
  expensive: boolean;
}

export interface LspDiagnostic {
  range: {
    start: { line: number; character: number };
    end: { line: number; character: number };
  };
  severity?: number;
  message: string;
  source?: string;
}
