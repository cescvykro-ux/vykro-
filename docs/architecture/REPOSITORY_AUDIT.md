# Repository Audit

Audit baseline: `main` after commit `3deead3` plus the compiler backend, CLI, debugger, and LSP work
described in `CURRENT_IMPLEMENTATION_STATUS.md`.

## 1. What exists on disk today

| Path | Contents | Assessment |
|---|---|---|
| `Cargo.toml` / `Cargo.lock` | Cargo workspace with one member (`compiler`) and `resolver = "3"` | Real, single workspace lockfile |
| `compiler/Cargo.toml` | Crate `vykro` v0.1.0 (edition 2024, MSRV 1.85); lib + `vykro` binary (`src/main.rs`) | Authoritative compiler, CLI, LSP, package manager, runtime, and debugger host |
| `compiler/src/lexer/` | Tokenizer with 1-based `Span` tracking | Implemented |
| `compiler/src/parser/` | Pratt expression parser + recursive-descent item/statement parser, AST spans | Implemented (Pratt precedence bug fixed and regression-tested) |
| `compiler/src/ast/` | `Program`, `Item`, `Stmt`, `Expr`, `Function`, `Record`, `Choice`, `Use` | Implemented |
| `compiler/src/semantic/` | Type analysis, return-type checks, all-paths return checks, call arg checks, `assert` builtin typing | Implemented for current AST surface |
| `compiler/src/ownership/` | Move tracking, mutable rebinding (`with`/assignment), conservative branch joins, lexical scopes | Implemented and tested (conservative: conditional move of a `Text`/aggregate followed by later use is rejected) |
| `compiler/src/interpreter/` | Tree-walking interpreter; `Int`, `Float`, `Bool`, `Text`, `Unit`, `Record`, `Choice` values; output callback; debugger hooks | Implemented and tested; `Member` and `Await` expressions explicitly return runtime "not implemented" errors |
| `compiler/src/ir/` | Stack-based typed IR, multi-block CFG (`BasicBlock`), `__vykro_entry` entry, globals, `verify`, constant-folding `optimize` | Implemented and tested for core subset; rejects `Member`, `Await`, non-named calls |
| `compiler/src/backend/cranelift.rs` | Cranelift 0.128 → COFF `.obj` → C shim compiled by MSVC `cl.exe` → `.exe` linked via `lld-link`/`link.exe` | Implemented and tested on Windows x64 (real `.exe` execution verified). Requires MSVC Build Tools + `vcvars64.bat` |
| `compiler/src/backend/native.rs` | Rust-source transpiler backend | Opt-in via `vykro build --backend rust`; no longer the default `build` backend |
| `compiler/src/backend/wasm.rs` | General-purpose IR → WASM binary via `wasm-encoder`; multi-block CFG via dispatch loop; linear-memory strings; `env` host imports | Implemented and tested (validated with `wasmparser` and executed in Node v22 `WebAssembly`) |
| `compiler/src/debugger/` | Interpreter-hook debugger core (`DebugController`, breakpoints, step into/over/out, pause, terminate, stack/locals snapshots) + DAP server (`Content-Length` JSON-RPC) | Implemented and tested (in-process + real `vykro dap` child process). Runs on interpreter, not on native `.exe` |
| `compiler/src/tooling/` | `formatter.rs`, `linter.rs`, `language_server.rs` | Formatter/linter implemented; LSP implements sync, hover, definition, references, rename, formatting, symbols, signature help, completion, workspace symbols, publishDiagnostics |
| `compiler/src/package_manager/` | `Manifest` (`vykro.toml`), SemVer ranges (exact, caret, tilde, wildcard), `LocalRegistry` (filesystem), `Lockfile`, Ed25519 sign/verify | Implemented for local filesystem registries; no hosted public registry exists |
| `compiler/src/runtime/` | 29 non-empty Rust modules (`http`, `dataframe`, `linear_regression`, `neural`, `motion`, `graphics`, `network`, `filesystem`, `database` (SQLite via `rusqlite`), `async_runtime`, `memory`, `security`, etc.) | Library modules with unit tests; largely called from Rust tests rather than exposed as builtins in the interpreter |
| `compiler/src/runtime/gpu.rs`, `tls.rs`, `mobile.rs`, `ui.rs`, `profiling.rs` | **0-byte files** and **not declared** in `compiler/src/runtime/mod.rs` | Empty/unreferenced placeholders. `profile.rs` and `motion.rs`/`graphics.rs` contain the actual non-empty implementations for profiling/animation |
| `compiler/src/studio/` | `index_project` returning a JSON project/symbol index (`vykro studio`) | Implemented and tested; used for project indexing, not a GUI |
| `vscode-extension/` | `package.json`, `language-configuration.json`, TextMate grammar JSON | Static syntax-highlighting grammar only; zero dependencies, no language client wiring |
| `examples/` | `hello.vyk`, `function.vyk`, `native_app.vyk`, `web_app.vyk` | Language sample files |
| `tests/core.vyk` | Single `.vyk` fixture file | Not a Rust test harness (root `tests/` contains no `.rs` tests) |
| `scripts/audit.ps1` | PowerShell helper script | Repo script |
| `docs/` | Markdown docs, including this `architecture/` set and `FEATURE_STATUS.md` | Documentation |
| `compiler/.git.backup-local` | Broken nested `.git` directory moved aside during setup | Ignored by root git; harmless backup, can be removed manually |

## 2. Architectural findings

1. **One Cargo crate carries four concerns today.** `compiler` currently mixes the language compiler, the
   package manager (`package_manager`), runtime libraries (`runtime`), web server (`serve`), and project
   indexing (`studio`). The target architecture separates responsibilities by pillar while keeping files
   in place until tested migration steps are ready.
2. **Two native backends exist and are now clearly separated.**
   - Default `vykro build` and `vykro target native`: real Cranelift machine code (`cranelift.rs`).
   - Opt-in `vykro build --backend rust`: legacy Rust transpiler (`native.rs`). It is not used by default.
3. **`run` and `check` execute front-end passes appropriate to their purpose.**
   - `vykro run` and `vykro test`: lex → parse → semantic → ownership → interpreter. They no longer fail
     on constructs that typed IR lowering does not yet support.
   - `vykro check <file>` and `vykro check --json <file>`: lex → parse → semantic → ownership (+ linter
     warnings). `--ir` optionally adds IR lowering + verification diagnostics.
4. **The debugger debugs interpreter execution, not native machine code.** `vykro dap` is a real DAP server
   backed by interpreter statement hooks. There is no native DWARF/CodeView debug-info emission from the
   Cranelift backend, and no claim is made that native `.exe` binaries are source-level debuggable.
5. **Language gaps to state plainly.**
   - Logical `and`/`or` keywords are not binary operators in `ast::BinaryOp` (`!` unary `Not` and
     comparisons exist).
   - `Member` (`.field` access) and `Await` parse, but interpreter and IR lowering reject them with real
     errors; `Record` values exist in interpreter (`Value::Record`) but field projection is not wired.
   - Ownership is conservative on conditional moves.
   - Cross-platform native executables are only verified on the Windows x64 host. Cranelift + C shim
     linking is Windows/MSVC-specific in its current shell (`cl.exe` + `vcvars64.bat`) implementation.
6. **Repository hygiene notes.**
   - Broken nested `compiler/.git` was moved to `compiler/.git.backup-local` so root git tracks compiler
     files normally (and `.gitignore` covers it).
   - The five 0-byte files in `compiler/src/runtime/` are not compiled (absent from `mod.rs`). They are
     recorded as **Not implemented**, not deleted blindly, and should either be removed in a cleanup step
     or filled with real implementations when their owning pillar is built.

## 3. Toolchain reality on the reference Windows host

- Rust `1.101.0` (MSVC toolchain `stable-x86_64-pc-windows-msvc`).
- Node.js `v22.22.0` and npm at `C:\Program Files\nodejs` (note: another `node` v16 may appear earlier in
  default PATH — scripts must put `C:\Program Files\nodejs` first).
- MSVC Build Tools (`14.52.37025`) with `vcvars64.bat` at
  `C:\Program Files\Microsoft Visual Studio\18\Community\VC\Auxiliary\Build\vcvars64.bat`.
- `lld-link.exe` shipped with the Rust toolchain (`rustlib\x86_64-pc-windows-msvc\bin\gcc-ld\lld-link.exe`).
- WebView2 runtime installed (required by Tauri 2 on Windows).
- Android SDK, Xcode, embedded cross toolchains: **not** assumed and not reported as available without
  detection.
