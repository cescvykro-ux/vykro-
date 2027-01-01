# Vykro Syntax

Status: proposed. The grammar below is descriptive and is not yet accepted by the compiler.

## Core grammar

```ebnf
compilation_unit = { declaration } ;
declaration      = let_declaration | function_declaration | record_declaration ;

let_declaration      = "let", identifier, ":=", expression ;
function_declaration = "do", identifier, "(", [ parameter_list ], ")",
                       [ "->", type ], block ;
parameter_list       = parameter, { ",", parameter } ;
parameter            = identifier, ":", type ;

block        = "{", { statement }, "}" ;
statement    = let_declaration | expression_statement ;
expression_statement = expression ;

record_declaration = "record", identifier, "{", { field }, "}" ;
field              = identifier, ":", type ;

expression = addition ;
addition   = primary, { ("+" | "-" | "*" | "/" | ">=" | "<=" | "==" | "!="), primary } ;
primary    = identifier | number | text | boolean | "(", expression, ")" ;

identifier = letter, { letter | digit | "_" } ;
number     = digit, { digit } ;
text       = '"', { any_character_except_unescaped_quote }, '"' ;
type       = identifier ;
letter     = "A" | ... | "Z" | "a" | ... | "z" | "_" ;
digit      = "0" | ... | "9" ;
boolean    = "true" | "false" ;
```

Comments (`//` and nested `/* ... */`), text escapes, Unicode text escapes, numeric prefixes,
and source spans are defined by the lexer. Expression precedence, semicolon behavior, mutation
semantics, Unicode identifier normalization, and the remaining declarations must be resolved
before parser implementation.
