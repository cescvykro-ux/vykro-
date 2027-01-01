# Vykro Language Specification

Status: lexer, parser, semantic analysis, and a development interpreter are implemented for the
initial core syntax.

## Compilation units

Each `.vyk` file is a compilation unit. A unit contains imports, declarations, constants,
functions, records, and enums in source order. Name resolution and module semantics are not
implemented.

## Lexical model

Whitespace is insignificant outside text literals and comments. Comments, identifiers, keywords,
numeric literals, text literals, operators, and punctuation will be defined before lexer
implementation. Reserved words are case-sensitive and ASCII keywords will be minimized.

## Core declarations

```text
let language := "Vykro"
let version := 1
let active := true

do calculate(a: Num, b: Num) -> Num {
    give a + b
}
```

`let` declarations are immutable by default. An explicit mutability marker and constants will be
defined in Milestone 2 rather than inferred casually from the examples.
