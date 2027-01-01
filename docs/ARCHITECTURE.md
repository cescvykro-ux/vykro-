# Vykro Architecture

## Implemented pipeline

```text
.vyk source
  -> UTF-8 lexer
  -> parser
  -> AST
  -> semantic analysis
  -> development interpreter
  -> limited native source generation / limited WebAssembly generation
```

## Rust runtime modules

The compiler crate also contains arrays, DataFrames, linear regression, collections, text,
math, controlled filesystem, tasks/channels, security capabilities, and optional Python process
interop.

## Target policy

Native and WebAssembly builds share syntax, parsing, and semantic analysis. Execution and backend
semantics are not yet complete enough to claim full cross-backend equivalence.

## Phase 3 runtime

The runtime now includes a basic arena, deterministic resource guard, capability-gated file
streams, TCP endpoints/server acceptors, and OS-thread task primitives with cancellation and
timeouts. HTTP, database, async futures, structured cancellation propagation, and system process
APIs remain partial or planned.
