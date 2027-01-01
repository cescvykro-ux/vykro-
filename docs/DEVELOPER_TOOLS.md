# Vykro Developer Tools

## Formatter

`vykro fmt <file.vyk>` formats declarations, functions, records, choices, statements, expressions,
and blocks using the existing AST. Comments are currently discarded from AST formatting and are
not yet preserved by the formatter.

## Linter

`vykro lint <file.vyk>` reports unused top-level bindings and duplicate binding declarations.
Semantic and syntax diagnostics are reported before lint warnings.

## Language server

`vykro lsp` starts a JSON-RPC/JSON-lines server over stdin/stdout using `Content-Length` framing.

Implemented protocol surfaces:

- `initialize`
- `shutdown`
- `textDocument/didOpen`
- `textDocument/didChange`
- `textDocument/publishDiagnostics`
- `textDocument/formatting`
- `textDocument/documentSymbol`
- `textDocument/hover`

Advanced capabilities such as autocomplete, references, rename, signature help, semantic
highlighting, go-to-definition, workspace symbols, and debugger integration remain planned.
