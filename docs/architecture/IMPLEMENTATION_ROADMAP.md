# Implementation Roadmap

Phases are deliberately incremental. Each phase ends with passing tests, clean clippy, updated status
docs, a phase report (files changed, decisions, features, test/build results, known issues, remaining
dependencies, next phase), and a git commit.

## Phase 0 — Repository baseline & compiler correctness (completed)

- Root git repository initialized (`baa79de` baseline); broken nested `compiler/.git` moved aside.
- Semantic checks: `give` return types, all-paths return, call argument types, `assert` typing.
- Pratt parser precedence fix with regression test.
- Ownership pass (`analyze`): move tracking, conservative branch merges, lexical scopes.
- Interpreter output callback and `assert` runtime builtin.

**Exit criteria (met)**: 108 tests passing at commit `3deead3`, clippy `-D warnings` clean.

## Phase 1 — Real backends, IR, CLI authority, debugger, architecture docs (in progress → complete before Studio)

- Stack-based typed multi-block CFG IR (`__vykro_entry` entry, globals, loops/branches, verification,
  constant folding).
- Cranelift → COFF `.obj` + MSVC-compiled C shim + `lld-link` → real `.exe` backend; made default for
  `vykro build` / `vykro target native`; `--backend rust` opt-in preserved.
- General-purpose IR → WebAssembly backend (`wasm-encoder`, host `env` imports, linear memory strings,
  dispatch-loop CFG) verified with `wasmparser` and executed in Node v22 `WebAssembly`.
- `vykro check --json` structured diagnostics (`file`, 1-based `line`/`column`, `end_line`/`end_column`,
  `severity`, `stage`, `message`); `run`/`test` decoupled from IR lowering; `target web` JS host imports
  updated to `env` contract; `sign-lock` reuses persistent `.vpm/private.key`.
- Interpreter debugger hooks + `DebugController` + `vykro dap` (breakpoints, step into/over/out, pause,
  continue, terminate, stack, scopes, variables, variable evaluate).
- LSP completions, workspace symbols, ownership diagnostics.
- Architecture docs (`docs/architecture/*`) and reconciled `docs/FEATURE_STATUS.md`.

**Exit criteria**: `cargo test --workspace` and `cargo clippy --workspace --all-targets -- -D warnings` pass.

## Phase 2 — Vykro Studio Milestone 1 (open project → edit `.vyk` → real diagnostics → compile → run)

Priority order matches the user requirement: **build the repository organisation and IDE foundation
first; make the Milestone 1 loop real before visual/advanced tools.**

1. Scaffold `studio/` (Tauri 2, React, strict TypeScript, Vite, Monaco Editor). Single npm lockfile in
   `studio/`. Add `studio/src-tauri` to root Cargo workspace `members`.
2. Rust native services:
   - Workspace open/close (native directory dialog), guarded tree read/write within workspace root.
   - `vykro` binary resolution (bundled/sibling `target/release/vykro.exe` / dev path / `VYKRO_BIN` env),
     verified by running `vykro --version`.
   - Diagnostics bridge: `vykro check --json` on open, edit (debounced), and save → Monaco markers and
     Problems panel with real line/column/message/severity.
   - Compile & run: `vykro build` (Cranelift `.exe`) and run produced executable, or `vykro run`; stream
     real stdout/stderr via Tauri events to Output/Terminal and Build Results; report real exit codes;
     Cancel kills the tracked child process.
   - Process execution guard: fixed Rust command allowlist (`check`, `run`, `build`, `test`, `target`,
     `lsp`, `dap`, `fmt`, `lint`), no arbitrary command strings from frontend.
3. Minimal honest IDE chrome around Milestone 1:
   - Menu bar, command palette (real commands only), activity bar with enabled Explorer / Run / VPM /
     Problems-capable items and explicitly disabled items carrying real reasons, resizable sidebar and
     bottom panel (Problems, Output, Build/Test Results, Debug Console shell, Terminal), tabs, dark/light
     themes, keyboard shortcuts, persisted layout.
4. Toolchain doctor surfaced in status bar (shows real `vykro`, MSVC/`vcvars64`, `lld-link` availability).

**Exit criteria (Milestone 1)**:
- Open Vykro Studio, open a real Vykro folder (or create via wizard using `vykro new` / real template files),
  edit a `.vyk` file with Monaco, see real `vykro check --json` errors and their clearing when fixed,
  click Build (produces real `.exe` via Cranelift) and Run (streams real program output and exit code into
  the IDE, with working Stop).
- `cargo test --workspace`, `cargo clippy --workspace --all-targets -- -D warnings`, `npm run build` and
  `npx tsc --noEmit` in `studio/` pass, plus Rust `src-tauri` unit tests for path guards and diagnostics.

## Phase 3 — Studio code intelligence, debugger, terminal, VPM, Git, testing

- LSP client (`lsp_client.rs` spawning `vykro lsp`) → Monaco hover, completion, definition, references,
  rename, formatting, signature help, live `publishDiagnostics` merged with `check --json` (or LSP-primary
  when LSP running). Deduplicate markers by source so users never see duplicate squiggles.
- DAP client (`dap_client.rs` spawning `vykro dap`) → Run/Debug panel: breakpoint gutter toggling,
  Continue, Step Over, Step Into, Step Out, Pause, Stop/Restart, call stack view, variables/locals view,
  variable watch (variable-name evaluate honestly labeled), Debug Console showing real debugger `output`
  events and runtime errors. Status note that debugging uses the interpreter backend.
- Integrated Terminal: real PTY (`portable-pty` ConPTY on Windows) running user shell inside workspace
  directory; resize and kill supported. If PTY creation fails, surface real error — never fake echo.
- VPM panel: read real `vykro.toml` and `vykro.lock`, `add`/`remove`/`install`/`lock`/`sign-lock`/`verify-lock`
  through controlled Rust commands with real output and exit codes; offline/local registry errors shown
  verbatim.
- Source Control panel: real `git status`/`diff`/`log` via `git` binary; disabled with reason outside git
  repos; staging/commit wired only to real `git` invocations.
- Search panel: real workspace text search with result caps and file navigation to line/column.
- Testing panel: real `vykro test` execution and `.vyk` file discovery, pass/fail from real exit codes.
- Extensions view: honestly limited to installed/built-in integrations (Vykro LSP/DAP info, `vscode-extension`
  grammar info) — no fake marketplace downloads.

**Exit criteria**: integration tests exercising LSP round-trip, DAP session, PTY echo (real shell command),
path guards, VPM lock verification, and Git status parsing pass on Windows host.

## Phase 4 — Project wizard, themes/keybindings, high-contrast, docs, devices, approval-gated AI

- Project wizard calling `vykro new` or real templates (CLI app, Web/WASM app via `vykro target web` shell).
- Light, dark, and high-contrast themes for both UI and Monaco; full customizable/keybinding table for
  menu and palette commands; split editor tabs.
- Offline documentation reader rendering real files from `docs/` (bundled or read from workspace).
- Devices panel: lists real detected local toolchains/devices from toolchain doctor (host Windows target,
  WASM/web target via browser path, Android SDK only if actually detected with `adb`/`sdkmanager` paths).
  Shows honest "not detected" cards otherwise; never simulates a phone/emulator.
- AI assistant panel:
  - Explicit configuration form: OpenAI-compatible base URL, model name, API key (stored locally, never
    committed), or environment variable reference. Until configured, panel displays "Not configured" and
    no fake suggestions are produced.
  - Real HTTP request to `${baseUrl}/chat/completions` (or Responses API matching config) via Rust `ureq`/
    `reqwest` blocking call off the UI thread; real error messages surfaced on HTTP/network failure.
  - Assistant responses proposing file changes must provide structured edits; Studio renders a real diff
    preview and writes to disk **only** on explicit "Apply" approval (with backup/guarded workspace path
    checks).
- Build/Test Results and Logs panels fed exclusively by real build/test/process logs.

## Phase 5 — Visual designer and motion tools (built on working IDE)

Only attempted after Phases 2–4 are green. Scope must remain honest to what Vykro can actually render:

- Vykro's runtime today has 2D math/scene-graph/motion primitives in Rust (`motion.rs`, `graphics.rs`,
  `scene.rs`) and web target HTML/WASM shells — it does **not** yet have a general native declarative UI
  widget toolkit (`runtime/ui.rs` is empty). Therefore:
  - Any visual designer is limited to **real supported artifact types** (e.g. declarative web/HTML scene
    manifest or motion timeline/scene graph JSON that real runtime code executes), with live preview
    driven by real generated output (WASM module or local preview server), never a static screenshot.
  - Motion timeline tools bind to real keyframe/spring/easing model (`runtime/motion.rs`) and export real
    executable data/code.
  - If a native widget designer's backing framework is not implemented, the entry stays disabled with
    reason ("Vykro native UI framework not implemented yet") rather than pretending.

## Phase 6 — Four-pillar repository migrations (small, tested steps after Studio works)

1. **VPM extraction**: introduce `packages/` (`vykro-vpm` crate) or promote `compiler/src/package_manager/`
   into a workspace crate `vykro-vpm` while re-exporting it from `vykro::package_manager` so CLI/tests do
   not break. Verify `cargo test --workspace`.
2. **Frameworks**: create `frameworks/web` (and `frameworks/server` if separable) from proven `http.rs` /
   web shell code only when real callers migrate in the same commit. Do not create `frameworks/mobile` or
   `frameworks/embedded` until real framework code and tests exist.
3. **Runtime crate split** (optional, later): extract `runtime/` into a standalone runtime crate once
   compiler runtime linkage strategy is settled.
4. **Release packaging**: produce `target/release/vykro.exe` and Vykro Studio `.exe` (plus NSIS/MSI installer
   bundle from `npx tauri build`) and verify both by launching real binaries and running Milestone 1 smoke
   checks against them.

## Cross-platform honesty policy

- Windows x64 MSVC is the reference host and the only native target claimed as tested.
- Linux and macOS host builds may work for the pure compiler and WASM backend, but native `.exe`/Mach-O/ELF
  linking scripts, ConPTY terminal, and packaging are not claimed tested on other OSes until CI runs there.
- Android/iOS/mobile/embedded cross compilation remains explicitly **Not implemented / disabled** with
  toolchain-probe reasons until SDK integrations and real on-device/emulator or cross-linked builds exist.
