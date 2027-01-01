# Vykro Feature Status

This file is reconciled with the five architecture documents in `docs/architecture/`:
- `REPOSITORY_AUDIT.md`
- `CURRENT_IMPLEMENTATION_STATUS.md`
- `TARGET_ARCHITECTURE.md`
- `REPOSITORY_STRUCTURE.md`
- `IMPLEMENTATION_ROADMAP.md`

Categories: **Implemented and tested**, **Incomplete**, **Experimental**, **Planned**,
**Not implemented**, and **Broken**.

## Core language, compiler, backends, tooling

| Feature | Status | Notes |
|---|---|---|
| Lexer, parser, AST | Implemented and tested | Pratt precedence regression covered by test |
| Semantic analysis (types, returns, calls, `assert`) | Implemented and tested | `semantic/mod.rs` |
| Ownership / move analysis | Implemented and tested | Move tracking with conservative branch joins; linear type/lifetime rules beyond moves are Not implemented |
| Interpreter (`vykro run`, `vykro test`) | Implemented and tested | Does not depend on IR lowering; `assert` builtin works |
| `Member` field projection / `Await` execution | Not implemented | Parse into AST, rejected with explicit errors by semantic/interpreter/IR |
| `and` / `or` binary operators | Not implemented | Not in `ast::BinaryOp`; unary `!` works |
| Typed multi-block CFG IR + `verify` | Implemented and tested | Globals, shadowed slots, loops, branches |
| Constant folding optimizer | Incomplete | Integer constant folding only |
| Native `.exe` via Cranelift (`vykro build`, `vykro target native`) | Implemented and tested (Windows x64) | Default backend; COFF `.obj` + MSVC `cl.exe` C shim + `lld-link`; requires MSVC Build Tools |
| Rust transpiler backend (`--backend rust`) | Implemented and tested | Opt-in via `--backend rust` |
| WebAssembly backend (`vykro target wasm`) | Implemented and tested | General-purpose IR→WASM; `wasmparser` validation + Node v22 execution tests |
| Web shell (`vykro target web`) | Implemented and tested | `.wasm` + `index.html` + `app.js` with real `env` host imports calling `_start` |
| Native Linux/macOS cross-compilation | Not implemented | Current Cranelift link shim is Windows MSVC-specific |
| Android / iOS targets | Not implemented | CLI returns explicit planned/unimplemented toolchain errors |
| Embedded / bare-metal | Incomplete | `runtime/freestanding.rs` memory-region model only; no cross-linked image |
| Debugger core + `vykro dap` (DAP over stdio) | Implemented and tested | Interpreter-backed: breakpoints, step into/over/out, pause, continue, terminate, stack, scopes, variables, variable-name `evaluate` |
| Native `.exe` machine-code debugging | Not implemented | Cranelift backend does not emit CodeView/DWARF source debug info |
| Language server (`vykro lsp`) | Implemented and tested | Hover, definition, references, rename, formatting, document/workspace symbols, completion, signature help, publishDiagnostics (lex/parse/semantic/ownership) |
| Formatter / linter | Implemented and tested | Core syntax formatter; linter warnings included in `check` |
| Vykro Studio project index (`vykro studio`) | Implemented and tested | JSON project/symbol index |

## VPM (packages)

| Feature | Status | Notes |
|---|---|---|
| Manifest parsing (`vykro.toml`) | Implemented and tested | `package_manager/mod.rs` |
| Dependency ranges (exact, caret, tilde, wildcard) | Implemented and tested | SemVer matching |
| Local filesystem package registry (`LocalRegistry`) | Implemented and tested | Reads local registry roots only |
| Lock resolution and `vykro.lock` | Implemented and tested | `lock`/`install`/`add`/`remove` commands |
| Ed25519 lock signing & verification | Implemented and tested | `sign-lock` reuses `.vpm/private.key` when present |
| Hosted public registry / remote publish service | Not implemented | No remote registry server exists; no simulated registry UI |

## Runtime modules (`compiler/src/runtime/`)

| Feature | Status | Notes |
|---|---|---|
| HTTP/1.1 parsing, routing, local web server | Implemented and tested | `http.rs` |
| Capability-gated file streams (`filesystem.rs`) | Implemented and tested | Rust library API |
| Capability-gated TCP networking (`network.rs`) | Implemented and tested | Rust library API |
| SQLite database (`database.rs`) | Implemented and tested | Bundled `rusqlite` |
| Task groups, cancellation, timeout primitives (`async_runtime.rs`) | Implemented and tested | Rust API; not wired to `await` syntax |
| Motion easing, keyframes, timelines, springs (`motion.rs`) | Implemented and tested | Rust library |
| 2D vectors/transforms/paths, scene graph (`graphics.rs`, `scene.rs`) | Implemented and tested | Math/geometry primitives, not a native GPU UI renderer |
| Media timeline metadata (`media.rs`) | Implemented and tested | Rust library |
| QR least-squares (`linear_regression.rs`), numeric DataFrame, arrays | Implemented and tested | Rust library; not interpreter builtins |
| CPU dense-network baseline (`neural.rs`) | Implemented and tested | Rust library |
| HTTPS client (`ureq`/`rustls`) | Experimental | HTTP client requests via `ureq`; server-side TLS (`tls.rs`) not implemented |
| Runtime profile capability validation (`profile.rs`) | Implemented and tested | `full`/`server`/`wasm`/`bare-metal` profile checks |
| Python subprocess bridge (`python.rs`) | Experimental | Requires external Python on host |
| Freestanding memory-region model (`freestanding.rs`) | Experimental | Model only |
| GPU acceleration (`gpu.rs`) | Not implemented | 0-byte file, not declared in `runtime/mod.rs` |
| TLS module (`tls.rs`) | Not implemented | 0-byte file, not declared in `runtime/mod.rs` |
| Mobile runtime (`mobile.rs`) | Not implemented | 0-byte file, not declared in `runtime/mod.rs` |
| Native UI widget toolkit (`ui.rs`) | Not implemented | 0-byte file, not declared in `runtime/mod.rs` |
| Sampling profiler (`profiling.rs`) | Not implemented | 0-byte file, not declared in `runtime/mod.rs` |
| VS Code extension (`vscode-extension/`) | Experimental | Static TextMate grammar only, no LSP client extension host code |

## Vykro Studio (`studio/`, Pillar 4)

Updated per Studio phase; Milestone 1 = open project, edit `.vyk`, real diagnostics, compile and run from IDE.

| Feature | Status | Notes |
|---|---|---|
| Tauri 2 + React + strict TS + Monaco project scaffold (`studio/`) | Implemented and tested (once Phase 2 scaffold lands; see `studio/README.md` / phase report for verification run) | Single npm lockfile in `studio/` |
| Milestone 1: open project, edit `.vyk`, real `vykro check --json` diagnostics, build (Cranelift) and run with streaming output/exit code/cancel | Tracked in `CURRENT_IMPLEMENTATION_STATUS.md` and phase reports | Authoritative `vykro` backend, no compiler logic in TS |
| LSP, DAP debug UI, PTY terminal, VPM, Git, Search, Testing panels | Planned (Phase 3) | Only enabled when real backing service passes tests |
| Project wizard, themes, keybindings, offline docs, Devices, approval-gated OpenAI-compatible AI | Planned (Phase 4) | AI stays "Not configured" until user supplies endpoint/model/key |
| Visual designer, motion timeline tools | Planned (Phase 5) | Built on top of Milestone 1+ only, and only for real renderable artifacts |
