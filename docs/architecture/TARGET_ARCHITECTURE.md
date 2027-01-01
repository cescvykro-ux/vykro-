# Target Architecture — Four Pillars

Vykro is organized into four product pillars inside one repository. The repository root is both a Cargo
workspace and the home of the single npm package/lockfile for frontend code.

1. **Vykro Language (Core)** — language, compiler front end, type system, ownership, IR, interpreter,
   debugger/DAP, backends (Cranelift native, WebAssembly, opt-in Rust transpiler), and runtime library.
2. **VPM (Packages)** — manifest (`vykro.toml`), SemVer resolution, lockfiles, signing/verification,
   local/remote registries, publishing, reproducible builds.
3. **Vykro Frameworks (Development)** — web, mobile, desktop, server, and embedded frameworks built on
   Core and VPM. Only real, toolchain-verified framework targets are enabled; cross-platform targets are
   never claimed without building on/for that target.
4. **Vykro Studio (IDE)** — official desktop IDE: Tauri 2 (Rust native services) + React + strict
   TypeScript + Monaco Editor. Visual designer, motion tools, and AI assistant are layered on top of a
   working code editor loop.

## 1. Dependency direction

```
            +-------------------------------------+
            |      Pillar 4: Vykro Studio (IDE)    |
            |  React UI -> Tauri IPC -> Rust svc  |
            +-------------------+-----------------+
                                | invokes (no compiler logic in TS)
                                v
+-------------------------------------------------------------------+
|                   `vykro` compiler / CLI (authoritative)          |
|  lex -> parse -> semantic -> ownership -> [interpreter | IR]      |
|                                            IR -> Cranelift / Wasm |
+------------+----------------------+-----------------------------+
             |                      |
             v                      v
+------------------------+   +-------------------------------+
| Pillar 2: VPM          |   | Pillar 1: Runtime libraries   |
| manifest, lock, reg,   |   | fs/net/http/sqlite/motion/... |
| signatures, reproducer |   +-------------------------------+
+------------+-----------+
             |
             v
+-------------------------------------------------------------------+
| Pillar 3: Vykro Frameworks (web, server, desktop, mobile, embedded)|
+-------------------------------------------------------------------+
```

Rules:

- `compiler/` (the `vykro` library and CLI) is authoritative for lexing, parsing, semantic analysis,
  ownership, diagnostics, compilation, testing, LSP, and DAP. TypeScript never re-implements type
  checking or syntax errors.
- Pillar 2 (VPM) depends on no IDE code. Pillar 3 frameworks depend on Core and declare dependencies via
  VPM. Pillar 4 Studio depends on Core and VPM through `vykro` APIs and CLI processes.

## 2. Vykro Studio internal architecture

### Frontend (`studio/src/`, React + strict TypeScript + Monaco)

- **Editor layer**: Monaco models per open file, multi-tab groups/splits, `.vyk` language registration
  (Monarch grammar for highlighting only), markers driven by `check --json` and/or LSP
  `publishDiagnostics`, hover/completion/definition/rename/formatting delegated to the LSP client.
- **Shell layer**: menu bar (only wired commands enabled), command palette, activity bar (Explorer,
  Search, Source Control, Run/Debug, Extensions, VPM, Testing, AI, Devices — each enabled only when its
  service is real and available), resizable sidebars, bottom panel (Terminal, Problems, Output, Debug
  Console, Build/Test Results, Logs), status bar with toolchain/doctor state, dark/light/high-contrast
  themes, persisted layout (`localStorage`), keyboard shortcuts.
- **State**: a small typed store (React context or Zustand) with explicit unions for async operation
  states (`idle | running | succeeded | failed | cancelled`) — never fabricated progress.

### Native services (`studio/src-tauri/src/`, Rust + Tauri 2)

| Service | Responsibility | Mechanism |
|---|---|---|
| `workspace.rs` | Guarded file operations | Every path canonicalized and verified inside the opened workspace root (except explicit user-opened single files via native dialog); rejects path traversal |
| `compiler_svc.rs` | Diagnostics, run, build, test | `vykro` lib (`check_source`, `index_project`) and spawned `vykro` CLI (`check --json`, `run`, `build`, `target wasm`, `test`) |
| `process_mgr.rs` | Controlled child execution | Owns child handles by job ID; streams stdout/stderr via Tauri events (`process-output`); supports cancel (`kill`); reports real exit codes and signal status. Frontend can never pass arbitrary shell strings to this service: executable and argument lists are fixed by Rust command kind |
| `lsp_client.rs` | LSP bridge | Spawns `vykro lsp` (stdio), frames `Content-Length` JSON-RPC, forwards server messages to frontend events, correlates request IDs |
| `dap_client.rs` | Debug adapter bridge | Spawns `vykro dap` (stdio), speaks DAP, forwards `stopped`/`output`/`exited`/`terminated` events and serves stack/scopes/variables/step/continue/pause requests |
| `terminal.rs` | Integrated terminal (PTY) | Real ConPTY via `portable-pty` (Windows) / Unix PTY when implemented; if PTY crate unavailable, explicitly labeled fallback/limited shell rather than fake terminal |
| `vpm_svc.rs` | Package management | Calls `vykro` package_manager library and CLI (`add`, `remove`, `lock`, `install`, `sign-lock`, `verify-lock`); reads real `vykro.toml` and `vykro.lock` only |
| `git_svc.rs` | Source Control view | Invokes real `git` binary (`status --porcelain=v2`, `diff`, `log`) in the workspace root; disabled with reason when workspace is not a git repo or `git` is missing |
| `search_svc.rs` | Search in workspace | Real directory walk + literal/regex text search bounded by ignore rules and result caps |
| `test_svc.rs` | Testing panel | Runs real `vykro test` / `.vyk` test discovery and parses real exit codes |
| `ai_svc.rs` | AI assistant | Only connects to a user-configured OpenAI-compatible endpoint (URL + model + API key stored via OS credential store or explicit config); returns "not configured" error state until configured; proposed edits are presented as unified diffs and applied **only** after explicit user approval |
| `toolchain.rs` | Capability & toolchain doctor | Probes `vykro` binary, MSVC `vcvars64.bat`/`cl.exe`, `lld-link`/`link.exe`, Node.js, WebView2, `git`, Android SDK, etc., and reports real found/not-found status used to enable/disable features |

### Authority and security model

- Tauri capabilities grant only core window/event permissions needed (`core:default`), plus dialog/opener
  only where actually used. No shell plugin (`tauri-plugin-shell`) with broad scope is exposed to JS.
- Every compiler diagnostic comes from `vykro` (via library call in `src-tauri` or `vykro check --json` /
  `vykro lsp` subprocess). No TypeScript linter or type checker is invented.

## 3. Backend and execution contracts

### Native (`vykro build`)

1. Front-end passes produce typed/ownership-checked `Program`.
2. IR lowering → `verify` → `optimize`.
3. Cranelift `ObjectModule` emits user functions (C ABI) and global slots into a COFF `.obj` and a small
   string table.
4. A small C runtime shim (`vykro_rt.c`) provides `show` printing, string equality/comparison, `assert`
   failure reporting, checked division/remainder, and `main()` calling `__vykro_entry`.
5. Shim compiled with MSVC `cl.exe /MD /c` under `vcvars64.bat`, linked with `lld-link` (fallback
   `link.exe`) into a PE `.exe`.

### WebAssembly (`vykro target wasm`, `vykro target web`)

- Single module, linear memory with data segments for NUL-terminated UTF-8 string literals.
- Exports `memory`, `_start`, `__vykro_top`, and each user function by name.
- Imports from `env`: `show_i64`, `show_f64`, `show_bool`, `show_text(ptr, len)`, `fmod`, `assert_fail`.
- Arbitrary control flow (loops, branches, multi-block joins) encoded with a block-state dispatch loop so
  structured Wasm validation is guaranteed.

### Debug (`vykro dap`)

- Interpreter executes in a worker thread with `DebugController` consulted before each statement.
- Standard DAP framing (`Content-Length: N\r\n\r\n{json}`) over stdio; requests `initialize`,
  `setBreakpoints`, `launch`, `configurationDone`, `threads`, `stackTrace`, `scopes`, `variables`,
  `evaluate` (variable lookup), `continue`, `next`, `stepIn`, `stepOut`, `pause`, `terminate`,
  `disconnect`. Events: `initialized`, `stopped`, `output`, `exited`, `terminated`.
