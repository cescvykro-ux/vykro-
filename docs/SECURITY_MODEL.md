# Vykro Security Model

## Capability API

Runtime code exposes capability sets for process, network, filesystem, and future privileged
operations. A capability is denied unless explicitly granted.

## Filesystem policy

`AllowedRoot` is intended to confine reads and writes beneath an authorized directory. Symlinks
and nonexistent destinations must be resolved relative to an existing ancestor and checked.

## Web server policy

The local web server must serve only canonical files beneath `target/web`. Traversal, absolute
paths, malformed URLs, drive prefixes, and symlink escapes are rejected.

## Unsafe capabilities

No memory-unsafe Vykro escape hatch is implemented. Native Rust source generation must never
introduce undeclared identifiers or bypass compiler validation.

## Integer semantics

Vykro `Int` is signed 64-bit two's-complement. Checked addition, subtraction, multiplication,
division, remainder, and unary negation reject overflow or invalid division as a runtime error.
Integer literals outside the signed 64-bit range are rejected. Float behavior is documented per
backend and remains experimental.

## Dependency audit workflow

Run `scripts/audit.ps1` after dependency changes. The script performs `cargo check --workspace`
and, when available, `cargo audit`. A missing `cargo-audit` executable is a documented blocked
check; it must not be reported as a successful security audit.
