# Repository Structure — Current → Target Mapping

Migration principle: **do not move every existing file at once**. Keep working paths, migrate in small,
tested steps, and update Cargo manifests, CLI paths, and docs in the same commit as each move.

## 1. Current repository tree (authoritative today)

```text
vykro/
├── Cargo.toml                  # Cargo workspace (members = ["compiler"], resolver = "3")
├── Cargo.lock                  # Single Rust lockfile
├── compiler/                   # Crate `vykro` (language + CLI + VPM lib + runtime + debugger + LSP)
│   ├── Cargo.toml
│   ├── src/
│   │   ├── lib.rs, main.rs
│   │   ├── cli.rs              # CLI commands and check --json
│   │   ├── ast/  lexer/  parser/
│   │   ├── semantic/  ownership/
│   │   ├── interpreter/
│   │   ├── ir/
│   │   ├── backend/            # cranelift.rs, wasm.rs, native.rs (opt-in Rust transpiler)
│   │   ├── debugger/           # DebugController + DAP server
│   │   ├── package_manager/    # VPM manifest, SemVer, lockfile, local registry, Ed25519 signing
│   │   ├── runtime/            # 29 non-empty modules + 5 empty unreferenced files
│   │   ├── studio/             # Project index used by `vykro studio`
│   │   └── tooling/            # formatter, linter, LSP
│   └── tests/
│       └── cli_backends.rs     # Real child-process tests of `vykro` binary
├── studio/                     # Pillar 4: Vykro Studio (created in Phase 2; does not exist before then)
│   ├── package.json            # Sole npm package manifest for frontend code
│   ├── package-lock.json       # Sole npm lockfile (vscode-extension has 0 deps, no lockfile)
│   ├── tsconfig.json           # strict TypeScript
│   ├── vite.config.ts
│   ├── index.html
│   ├── src/                    # React + TypeScript + Monaco UI
│   └── src-tauri/              # Tauri 2 Rust backend (member of root Cargo workspace)
│       ├── Cargo.toml
│       ├── tauri.conf.json
│       ├── capabilities/
│       └── src/
├── vscode-extension/           # Legacy static VS Code grammar (zero npm dependencies)
├── examples/                   # `.vyk` example programs
├── tests/                      # `.vyk` test fixtures (`core.vyk`)
├── scripts/                    # Repo maintenance scripts
└── docs/
    ├── FEATURE_STATUS.md
    └── architecture/
        ├── REPOSITORY_AUDIT.md
        ├── CURRENT_IMPLEMENTATION_STATUS.md
        ├── TARGET_ARCHITECTURE.md
        ├── REPOSITORY_STRUCTURE.md
        └── IMPLEMENTATION_ROADMAP.md
```

## 2. Target four-pillar mapping

| Pillar | Responsibility | Where it lives now | Target home | Migration step |
|---|---|---|---|---|
| **1. Vykro Language (Core)** — compiler & language tools | Lexer, parser, AST, semantic, ownership, IR, interpreter, debugger, LSP, formatter, linter, backends, CLI | `compiler/src/{ast,lexer,parser,semantic,ownership,interpreter,ir,debugger,backend,tooling}`, `cli.rs`, `lib.rs` | Keep `compiler/` crate `vykro` (stable path for Cargo/git); module boundaries inside `compiler/` remain canonical | **No path move required**; keep `compiler/` as Core's crate root |
| **1. Vykro Language (Core)** — runtime libraries | Standard/runtime library modules | `compiler/src/runtime/*.rs` | Initially stay in `compiler/src/runtime/`; later extracted to `runtime/` crate (`vykro-runtime`) re-exported by `vykro` once built-in linkage is designed | Extract only after runtime builtins binding plan is tested |
| **2. VPM (Packages)** | Manifest, SemVer, lockfile, local registry, Ed25519 signing; `lock`/`install`/`add`/`remove`/`sign-lock`/`verify-lock` commands | `compiler/src/package_manager/` and matching arms in `cli.rs` | `packages/` (`vykro-vpm` crate) OR keep module in `compiler` with a thin `packages/` facade during transition | Small step: create `packages/vykro-vpm` crate, re-export from `compiler::package_manager` to keep all callers compiling, move tests, run workspace tests |
| **3. Vykro Frameworks (Development)** | Web, server, desktop, mobile, embedded frameworks and templates | Pieces in `compiler/src/runtime/http.rs` and `vykro target web`/`serve` in `cli.rs`; mobile/desktop/embedded framework crates **not present** | `frameworks/` containing only real sub-crates/packages: `frameworks/web/`, `frameworks/server/`; create `desktop/`, `mobile/`, `embedded/` **only** when real implementations land | Start with `frameworks/web` wrapping proven HTTP/HTML shell code and point `target web` templates at it in a tested step |
| **4. Vykro Studio (IDE)** | Official Tauri 2 + React + TS + Monaco IDE and native services | `compiler/src/studio/` (JSON index library only); no desktop IDE before Phase 2 | `studio/` (frontend + `studio/src-tauri` workspace member) | Created in Phase 2; `studio/src-tauri` added to root workspace `members` (`["compiler", "studio/src-tauri"]`) |
| Cross-cutting | Examples, `.vyk` fixtures, docs, scripts, legacy VS Code grammar | `examples/`, `tests/`, `docs/`, `scripts/`, `vscode-extension/` | Same paths | Keep; link from Studio docs reader |

## 3. Workspace and package manager rules

- **Root `Cargo.toml`**: workspace members are explicit, only real crates:
  - Now: `["compiler"]`
  - With Studio `src-tauri`: `["compiler", "studio/src-tauri"]` (do **not** use `studio/src-tauri` glob that
    breaks `cargo test --workspace` when Tauri system deps are absent — Tauri tests run with the same
    Windows WebView2 host that builds Studio; keep members coherent and verify with `cargo test --workspace`).
- **Frontend**: npm inside `studio/`, producing exactly one `studio/package.json` and one
  `studio/package-lock.json`. `vscode-extension/package.json` is a static manifest with zero dependencies
  and must not gain a lockfile or `node_modules` unless real extension code is added.
- **No empty pillar scaffolding**: `frameworks/mobile/`, `frameworks/embedded/`, or `packages/registry-server/`
  are not created as empty folders pretending to be products. Each directory is created in the commit
  that adds its real code and tests.

## 4. Cleanup tracked in audit

- Five 0-byte files in `compiler/src/runtime/` (`gpu.rs`, `tls.rs`, `mobile.rs`, `ui.rs`, `profiling.rs`)
  are unreferenced by `mod.rs`. Removal (or replacement with real implementations) is a separate small
  cleanup commit so no behavior change is hidden in a refactor.
- `compiler/.git.backup-local` is ignored by git and left for the owner to delete.
