# Vykro Lexical Grammar

Status: implemented by the Milestone 2 lexer.

```ebnf
source = { whitespace | comment | token } ;
comment = line_comment | block_comment ;
line_comment = "//", { any_character_except_line_feed }, line_feed ;
block_comment = "/*", { block_comment | any_character_except_comment_delimiters }, "*/" ;

identifier = ( unicode_letter | "_" ), { unicode_letter | unicode_digit | "_" } ;
integer = decimal_integer | prefixed_integer ;
decimal_integer = digit, { digit | "_" } ;
prefixed_integer = "0x", hex_digit, { hex_digit | "_" }
                 | "0b", binary_digit, { binary_digit | "_" }
                 | "0o", octal_digit, { octal_digit | "_" } ;
float = decimal_integer, ".", digit, { digit | "_" },
        [ ("e" | "E"), [ "+" | "-" ], digit, { digit | "_" } ]
      | decimal_integer, ("e" | "E"), [ "+" | "-" ], digit, { digit | "_" } ;

text = '"', { text_character | escape }, '"' ;
escape = "\\n" | "\\r" | "\\t" | "\\0" | "\\\"" | "\\\\" | unicode_escape ;
unicode_escape = "\\u{", 1*hex_digit, "}" ;
```

## Reserved keywords

```text
let mut const do give show when otherwise repeat times record choice match
use attempt recover async await true false
```

Keywords are case-sensitive ASCII words. `true` and `false` are keyword literals.

## Operators and punctuation

```text
: := -> => = == != < <= > >=
+ - * / %
! ( ) { } [ ] , ; . | ? @
```

Lexical diagnostics include byte offsets and 1-based line and column positions. Unterminated
comments and text literals, invalid characters, invalid escapes, and malformed numeric exponents
are reported as lexer errors.
