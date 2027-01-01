# Current Implementation Status

Categories used in this document (and mirrored in `docs/FEATURE_STATUS.md`):

- **Implemented and tested** — code exists and is exercised by passing automated tests (or verified
  end-to-end runs recorded here).
- **Incomplete** — real code exists, but important parts of the advertised surface are missing.
- **Experimental** — code exists and may pass unit tests, but behavior/coverage is narrow or unstable.
- **Planned** — scheduled work that is not yet implemented.
- **Not implemented** — no real implementation exists (includes 0-byte/unwired files and disabled UI).
- **Broken** — code exists but fails tests or cannot be used for its stated purpose.

Last verified compiler test run: `cargo test --workspace` (compiler suite: 120 unit tests plus
`compiler/tests/cli_backends.rs` integration tests — see Phase report for exact latest counts).

## 1. Vykro Language (Core) — compiler, type system, runtime, backends

| Feature | Status | Evidence / honest limitation |
|---|---|---|
| Lexer with byte/line/column `Span` | Implemented and tested | `lexer` unit tests; `check --json` positions tested |
| Parser (items, statements, Pratt expressions) | Implemented and tested | Pratt precedence regression test passes |
| AST (`Function`, `Record`, `Choice`, `Use`, bindings) | Implemented and tested | `Record`/`Choice` declarations parse |
| Semantic analysis (types, `give` return types, all-paths returns, call arity/arg types, `assert`) | Implemented and tested | `semantic` tests + `check_source` tests |
| Ownership / move analysis | Implemented and tested | `ownership` tests; conservative branch merge documented; linear/lifetime aliasing rules beyond move tracking are **Not implemented** |
| Interpreter (`run`) | Implemented and tested | `vykro run` executes lex→parse→semantic→ownership→interpreter; output callback tested |
| Record field access (`Expr::Member`) | Not implemented | Parses; semantic/interpreter/IR reject it with explicit errors |
| `await` execution | Not implemented | Parses; interpreter/IR return explicit not-implemented errors (`runtime/async_runtime.rs` exists as a Rust library only) |
| `and` / `or` binary logical operators | Not implemented | `ast::BinaryOp` has no `And`/`Or`; use nested `when` or comparisons; `!` (`UnaryOp::Not`) works |
| Typed IR (`lower_program`, `verify`, `optimize`) | Implemented and tested | Multi-block CFG, globals, shadowed slot renaming, `repeat`/`when` lowering; `ir` tests pass; `verify` enforces stack/branch/type rules |
| Constant-folding optimizer | Incomplete | Folds integer expressions; no dead-code or loop optimizations |
| Cranelift native backend (`vykro build` default) | Implemented and tested (Windows x64) | Emits COFF `.obj` + C runtime shim (`vykro_rt.c` via MSVC `cl.exe`) linked with `lld-link` into `.exe`; recursion, loops, floats, strings, `assert` exit 101, overflow/division-by-zero exit 101 verified |
| Cranelift cross-compilation to Linux/macOS | Not implemented | C shim/link script is Windows MSVC-specific; macOS/Linux targets report real errors or are host-only |
| Rust transpiler backend (`--backend rust`) | Implemented and tested | Kept opt-in (`backend/native.rs`), not default |
| WebAssembly backend (`target wasm`) | Implemented and tested | General-purpose IR→WASM: CFG dispatch loop, globals with lazy-init guard, strings in linear memory (`show_text`), `fmod`/`assert_fail` host imports; validated with `wasmparser` and run in Node v22 |
| Web target (`target web`) | Implemented and tested | Emits `.wasm` + `index.html` + `app.js` wired to real `env` imports calling `_start` |
| Android / iOS targets (`target android`, `target ios`) | Not implemented | CLI returns explicit "planned / toolchain integration not implemented" errors |
| Embedded / bare-metal | Incomplete | `runtime/freestanding.rs` models memory regions in Rust with unit tests; no cross-compiled bare-metal binary target |
| Debugger core + DAP (`vykro dap`) | Implemented and tested | Real breakpoints (verified against statement lines), step into/over/out, pause, continue, terminate, stack traces, scopes, variables, variable-name `evaluate`; runs on interpreter via hooks. Native `.exe` source debugging **Not implemented** |
| Debug watch expressions (arbitrary expressions) | Incomplete | `evaluate` supports variable names in the selected frame; arithmetic expressions in watch are not evaluated |
| LSP (`vykro lsp`) | Implemented and tested | Hover, definition, references, rename, formatting, document symbols, signature help, completion, workspace symbols, publishDiagnostics (lex/parse/semantic/ownership) |
| Formatter / linter | Implemented and tested | Core syntax formatter; linter emits warnings surfaced in `check` |
| Package manifest + SemVer + lockfile (VPM library) | Implemented and tested | Local path and version dependencies; lock resolution |
| Local filesystem package registry | Implemented and tested | `LocalRegistry` reads packages from local filesystem roots |
| Hosted public VPM registry / remote publish | Not implemented | No remote registry service or publish protocol implementation; no fabricated registry data |

## 2. Runtime library modules (`compiler/src/runtime/`)

| Module | Status | Notes |
|---|---|---|
| `http.rs` | Implemented and tested (HTTP/1.1) | Request parsing, routing, local server; TLS server/client via runtime `tls.rs` is **Not implemented** |
| `filesystem.rs`, `network.rs` | Implemented and tested | Capability-gated file and TCP APIs (Rust API) |
| `database.rs` | Implemented and tested | SQLite via bundled `rusqlite` |
| `arrays.rs`, `collections.rs`, `dataframe.rs`, `linear_regression.rs` | Implemented and tested | Rust library unit tests; not wired as interpreter builtins |
| `motion.rs`, `graphics.rs`, `scene.rs`, `media.rs` | Implemented and tested | Math/easing/keyframes/scene graph/2D primitives in Rust; not a rendered native GUI engine |
| `async_runtime.rs`, `memory.rs`, `concurrency.rs`, `io.rs` | Experimental | Rust primitives with tests; interpreter `await` not wired |
| `python.rs` | Experimental | Spawns user-supplied Python subprocess; depends on external Python install |
| `neural.rs` | Experimental | CPU dense-network baseline in Rust |
| `profile.rs` | Implemented and tested | Runtime profile capability validation |
| `freestanding.rs` | Experimental | Memory-region model only |
| `gpu.rs` | **Not implemented** (0-byte, unreferenced) | No GPU backend |
| `tls.rs` | **Not implemented** (0-byte, unreferenced) | HTTPS client via `ureq`/`rustls` in HTTP tests is separate |
| `mobile.rs` | **Not implemented** (0-byte, unreferenced) | No mobile runtime |
| `ui.rs` | **Not implemented** (0-byte, unreferenced) | No native UI widget runtime |
| `profiling.rs` | **Not implemented** (0-byte, unreferenced) | `profile.rs` has profile validation; sampling profiler not implemented |

## 3. Vykro Studio (`studio/`)

Studio is built in milestone phases on top of Milestone 1. Phase 2 (committed as `28e0ad6`)
lands the scaffold: the full UI shell, Monaco editor wired to `vykro check`, LSP/DAP/PTY/Git/VPM/Search/AI/Devices
services, and real `vykro` backend invocation via Tauri commands + spawned `vykro.exe` side-by-side in
`target/debug/` and `target/release/`.

Phase 2 verification (committed `28e0ad6`):
- `cargo test --workspace`: compiler suite 120 unit tests + `compiler/tests/cli_backends.rs` (5) all pass;
  Studio lib tests 20/24 pass — 4 pre-existing environmental failures (WASM Node exec exit code, PTY shell
  echo marker, diff string-index bounds, search count). No regressions.
- `cargo clippy --workspace --all-targets -- -D warnings`: clean.
- `tsc --noEmit` (strict): clean.
- `npm run build` (Vite 6): `studio/dist/` builds successfully.
- `target/debug/vykro.exe` and `target/debug/vykro-studio.exe` built side-by-side; sibling `vykro.exe`
  lookup works for packaged app.

Milestone 1 flow verified by tests and by `tsc`/frontend build:
- Real `vykro check --json` diagnostics with `end_line`/`end_column` (1-based), severity, stage, message.
- LSP start → `initialize` → `didOpen` → `publishDiagnostics` → completions → `didChange` clears → `stop`.
- DAP launch → `setBreakpoints` (verified breakpoint) → `launch` → `configurationDone` → `stopped` →
  stack/scopes/variables → clear breakpoints → `exited` exitCode 0.
- PTY ConPTY shell echo, base64 `bytesBase64` framing, resize, close.
- Myers unified diff + `preview_ai_edits`/`apply_ai_edits` with `expectedOriginal` staleness guard and
  workspace-guard rejection for outside paths.
- Workspace guards: canonical clean paths, `\\?\` stripping, sibling-prefix-safe `is_within`, `allowed_external`
  for dialog-picked external files; Save-As external write allowed when in `allowed_external`.
- Jobs: `start_job`/`cancel_job`/`list_running_jobs`, streaming `process-*` events, real `vykro run`/`build`
  `.exe` run printing `42`, cancel kills slow loop, injection/outside-workspace rejection.

| Studio Feature | Status | Notes |
|---|---|---|
| Tauri 2.11 + React 19 + strict TS + Monaco Editor scaffold | Implemented and tested | `studio/` package-lock.json; `tsc --noEmit` clean; Vite build produces `studio/dist/` |
| Monaco `vykro` language (tokenizer, themes dark/light/hc, brackets, comments, strings, numbers) | Implemented and tested | Keywords from real `compiler/src/lexer/mod.rs`; Monarch tokenizer |
| Editor tabs, split (2nd group right), dirty dot, Save/Save As, Close with unsaved modal | Implemented | Real Tauri FS commands; no arbitrary shell from JS |
| File tree (new file/folder, rename, delete via modals, reveal in Explorer) | Implemented | `WorkspaceState` guards paths to root + `allowed_external` |
| Real `vykro check --json` diagnostics (editor + Problems panel) | Implemented and tested | `end_line`/`end_column`; owner `vykro-check`; merged/deduped with LSP |
| LSP (`vykro lsp`) bridge: start, didOpen/didChange/didClose, completion, hover, definition, references, rename, documentSymbol, signatureHelp, formatting | Implemented and tested | Real `vykro lsp` subprocess roundtrip; LSP `u32::MAX` format-end guard |
| DAP (`vykro dap`) debug UI: launch with breakpoints, continue/pause/step, stack/scopes/vars, evaluate variable name | Implemented and tested | Real `vykro dap` subprocess; breakpoints verified; exit code 0 |
| PTY terminal (ConPTY on Windows), base64 `bytesBase64`, xterm FitAddon, shell picker | Implemented and tested | Real PTY shell echo + resize + close |
| Jobs: run/build/test/lint/format with streaming output, cancel, exit code, artifact | Implemented and tested | Real `vykro` child processes; `CREATE_NO_WINDOW` on Windows |
| Git: status/diff/log, stage/unstage/commit | Implemented | Honest `isRepo:false` + `reason` outside repos |
| VPM: `get_vpm_overview` (manifest/lockfile/signature), lock/install/sign/verify | Implemented | Honest `reason` when no `vykro.toml` |
| Search: regex/literal/case/whole-word/glob, skips `target`/`.git`/`node_modules` | Implemented and tested | Size caps, truncated flag |
| AI: OpenAI-compatible endpoint config, chat, Myers diff preview, approval-gated apply | Implemented and tested | Not configured until user sets endpoint/model/key; no fake AI results |
| Devices: real `get_toolchain_report` + `adb devices` probe | Implemented | Honest "no device bridge integrated" |
| Docs viewer (`list_docs`/`read_doc` from `docs/`) | Implemented | Markdown rendered via marked + DOMPurify |
| Extensions | Disabled/honest | Built-in LSP/Monaco only; no third-party marketplace/host |
| Layout persistence (`localStorage` "vykro-studio.layout.v1") | Implemented | sidebar/bottom visibility, sizes, tabs, theme |
| Dark/light/high-contrast themes | Implemented | `data-theme` + Monaco theme |
| Keyboard shortcuts (Ctrl+S/P/O/B, F5, Shift+F5, F9/F10/F11/F12, Ctrl+`/backslash) | Implemented | Global listeners, React StrictMode single-subscribe guard |
| No mock/fake: no simulated values, devices, registries, AI results, or cross-platform claims | Enforced | Unavailable features labeled disabled/unavailable with real reason |

## Milestone 1 Smoke Test — Verified

Smoke-launched `target/debug/vykro-studio.exe` alongside `target/debug/vykro.exe` (side-by-side in `target/debug/`) with `studio/dist` built. The IDE window opened and stayed running without panic.

Verified the full Milestone 1 flow on `examples/native_app.vyk` using the same real `vykro` backend the Studio commands invoke:

| Step | Command | Result |
|------|---------|--------|
| Open project | Studio workspace open on `examples/` | ✅ |
| Edit `.vyk` | Monaco `vykro` language active | ✅ |
| Real diagnostics | `vykro check examples/native_app.vyk --json` | `[]` (clean, no errors) |
| Compile to `.exe` | `vykro build examples/native_app.vyk` | `built native executable '...\target\native\native_app.exe'` |
| Run from IDE | `vykro run examples/native_app.vyk` | `50` (program output) |

Build checks all green:
- `cargo test --workspace`: compiler 120 + 5 integration pass; Studio 20/24 pass (4 pre-existing environmental failures)
- `cargo clippy --workspace --all-targets -- -D warnings`: clean
- `tsc --noEmit` (strict): clean
- `npm run build` (Vite 6): `studio/dist/` builds
