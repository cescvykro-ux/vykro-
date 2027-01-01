# Vykro Compiler Design

## Frontend

The lexer provides UTF-8 tokens and source spans. The parser builds a concrete Rust AST for
initial declarations and expressions. Semantic analysis performs symbol, mutability, condition,
repeat-count, and basic function/argument checking.

## Current backend limitation

Native compilation currently generates Rust source and invokes `rustc`; it is not a typed IR
native backend. WebAssembly compilation currently emits an integer-expression module. These
components are functional prototypes and must not be described as general-purpose compilation.

## Planned backend architecture

The eventual implementation will lower all validated programs into a verified typed IR shared by
native and WebAssembly optimizers and backends.

## Phase 2 implementation

The compiler now lowers core functions and expressions to an in-memory typed IR, verifies basic
function/block invariants, and runs integer constant folding before backend execution paths.
The native and WebAssembly backends still consume source/AST directly; IR lowering is a shared
validation and optimization foundation, not yet their only lowering path.
