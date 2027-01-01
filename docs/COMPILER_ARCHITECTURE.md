# Vykro Compiler Architecture

## Current milestone

The compiler workspace provides a library, thin CLI, UTF-8 lexer, and parser. The `check` command
verifies a `.vyk` path, reads it as UTF-8, lexes it, and parses it into an AST. Lexical and parser
diagnostics include line and column information. Name resolution, type checking, ownership
analysis, compilation, and execution are not implemented yet.

## Planned pipeline

```text
Vykro source
  -> lexer
  -> parser
  -> AST
  -> name resolution
  -> type checking and inference
  -> ownership and safety analysis
  -> typed intermediate representation
  -> optimization
  -> native backend / WebAssembly backend
```

The front end will remain independent of backend selection. All diagnostics will be produced
through the shared diagnostic API.
