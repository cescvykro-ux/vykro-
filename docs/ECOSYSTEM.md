# Vykro Ecosystem Status

## Available foundations

- CLI project creation and execution.
- Native and WebAssembly build commands.
- Numeric arrays and DataFrames.
- Linear regression and model serialization.
- Optional Python subprocess interoperability.
- VS Code syntax metadata.
- Runtime capability primitives.

## Not available

VPM registry resolution, lockfiles, language server, debugger, formatter/linter, GPU tensors,
neural training, real HTTP/database frameworks, graphics engines, UI frameworks, mobile packaging,
and embedded toolchains are not implemented as complete ecosystems.

## Phase 4 local VPM foundation

- Manifest add/remove serialization.
- Exact and wildcard SemVer parsing.
- Local dependency manifest validation.
- Local directory digest lock entries.
- Lockfile generation and stale-lock detection.
- CLI `lock`, `install`, `add`, and `remove`.

Registry resolution, package downloads, Git checkout, cryptographic package signing, publishing,
dependency conflict solving, and remote integrity verification are not implemented.
