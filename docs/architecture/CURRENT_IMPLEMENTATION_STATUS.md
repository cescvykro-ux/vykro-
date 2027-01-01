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

Studio is built in milestone phases on top of Milestone 1. The authoritative truth for Studio is:

- **Implemented and tested**: features that are wired end-to-end through real Rust Tauri commands / spawned
  `vykro` CLI / LSP / DAP and pass both Rust unit/integration tests and `tsc --noEmit` / frontend build.
- **Not implemented / disabled in UI**: any control shown in the shell whose backing service or external
  toolchain is missing. Disabled controls display the real reason and never produce simulated results.

See the Studio section of `docs/FEATURE_STATUS.md` and `studio/README.md` (once Phase 2 lands) for the
live per-feature Studio matrix and the latest verification results.
