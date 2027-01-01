use std::iter::Peekable;
use std::str::Chars;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Position {
    pub byte: usize,
    pub line: usize,
    pub column: usize,
}

impl Position {
    fn new() -> Self {
        Self {
            byte: 0,
            line: 1,
            column: 1,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Span {
    pub start: usize,
    pub end: usize,
    pub start_line: usize,
    pub start_column: usize,
    pub end_line: usize,
    pub end_column: usize,
}

impl Span {
    fn from_positions(start: Position, end: Position) -> Self {
        Self {
            start: start.byte,
            end: end.byte,
            start_line: start.line,
            start_column: start.column,
            end_line: end.line,
            end_column: end.column,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Keyword {
    Let,
    Mut,
    Const,
    Do,
    Give,
    Show,
    When,
    Otherwise,
    Repeat,
    Times,
    Record,
    Choice,
    Match,
    Use,
    Attempt,
    Recover,
    Async,
    Await,
    True,
    False,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TokenKind {
    Keyword(Keyword),
    Identifier(String),
    Integer(String),
    Float(String),
    Text(String),
    Invalid(char),
    Colon,
    ColonEqual,
    Arrow,
    MatchArrow,
    Equal,
    EqualEqual,
    NotEqual,
    Less,
    LessEqual,
    Greater,
    GreaterEqual,
    Plus,
    Minus,
    Star,
    Slash,
    Percent,
    Not,
    LeftParen,
    RightParen,
    LeftBrace,
    RightBrace,
    LeftBracket,
    RightBracket,
    Comma,
    Semicolon,
    Dot,
    Pipe,
    Question,
    At,
    Eof,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Token {
    pub kind: TokenKind,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LexError {
    pub message: String,
    pub span: Span,
}

pub struct Lexer<'source> {
    chars: Peekable<Chars<'source>>,
    position: Position,
    errors: Vec<LexError>,
}

impl<'source> Lexer<'source> {
    pub fn new(source: &'source str) -> Self {
        Self {
            chars: source.chars().peekable(),
            position: Position::new(),
            errors: Vec::new(),
        }
    }

    pub fn lex(&mut self) -> Vec<Token> {
        let mut tokens = Vec::new();
        loop {
            self.skip_ignored();
            if self.peek().is_none() {
                let position = self.position;
                tokens.push(Token {
                    kind: TokenKind::Eof,
                    span: Span::from_positions(position, position),
                });
                break;
            }

            let token = self.next_token();
            let is_eof = token.kind == TokenKind::Eof;
            tokens.push(token);
            if is_eof {
                break;
            }
        }
        tokens
    }

    pub fn errors(&self) -> &[LexError] {
        &self.errors
    }

    fn peek(&mut self) -> Option<char> {
        self.chars.peek().copied()
    }

    fn advance(&mut self) -> Option<char> {
        let character = self.chars.next()?;
        self.position.byte += character.len_utf8();
        if character == '\n' {
            self.position.line += 1;
            self.position.column = 1;
        } else {
            self.position.column += 1;
        }
        Some(character)
    }

    fn skip_ignored(&mut self) {
        loop {
            while matches!(self.peek(), Some(character) if character.is_whitespace()) {
                self.advance();
            }

            if self.peek() == Some('/') && self.chars.clone().nth(1) == Some('/') {
                self.advance();
                self.advance();
                while let Some(character) = self.peek() {
                    if character == '\n' {
                        break;
                    }
                    self.advance();
                }
                continue;
            }

            if self.peek() == Some('/') && self.chars.clone().nth(1) == Some('*') {
                let start = self.position;
                self.advance();
                self.advance();
                let mut depth = 1usize;
                while depth > 0 {
                    match self.peek() {
                        None => {
                            self.errors.push(LexError {
                                message: "unterminated block comment".to_string(),
                                span: Span::from_positions(start, self.position),
                            });
                            break;
                        }
                        Some('/') if self.chars.clone().nth(1) == Some('*') => {
                            self.advance();
                            self.advance();
                            depth += 1;
                        }
                        Some('*') if self.chars.clone().nth(1) == Some('/') => {
                            self.advance();
                            self.advance();
                            depth -= 1;
                        }
                        Some(_) => {
                            self.advance();
                        }
                    }
                }
                continue;
            }

            break;
        }
    }

    fn next_token(&mut self) -> Token {
        let start = self.position;
        let character = match self.advance() {
            Some(character) => character,
            None => {
                return Token {
                    kind: TokenKind::Eof,
                    span: Span::from_positions(start, start),
                };
            }
        };

        let kind = match character {
            '"' => return self.lex_text(start),
            character if character.is_ascii_digit() => return self.lex_number(start, character),
            character if character == '_' || character.is_alphabetic() => {
                return self.lex_identifier(start, character);
            }
            ':' => {
                if self.peek() == Some('=') {
                    self.advance();
                    TokenKind::ColonEqual
                } else {
                    TokenKind::Colon
                }
            }
            '-' => {
                if self.peek() == Some('>') {
                    self.advance();
                    TokenKind::Arrow
                } else {
                    TokenKind::Minus
                }
            }
            '=' => match self.peek() {
                Some('=') => {
                    self.advance();
                    TokenKind::EqualEqual
                }
                Some('>') => {
                    self.advance();
                    TokenKind::MatchArrow
                }
                _ => TokenKind::Equal,
            },
            '!' => {
                if self.peek() == Some('=') {
                    self.advance();
                    TokenKind::NotEqual
                } else {
                    TokenKind::Not
                }
            }
            '<' => {
                if self.peek() == Some('=') {
                    self.advance();
                    TokenKind::LessEqual
                } else {
                    TokenKind::Less
                }
            }
            '>' => {
                if self.peek() == Some('=') {
                    self.advance();
                    TokenKind::GreaterEqual
                } else {
                    TokenKind::Greater
                }
            }
            '+' => TokenKind::Plus,
            '*' => TokenKind::Star,
            '/' => TokenKind::Slash,
            '%' => TokenKind::Percent,
            '(' => TokenKind::LeftParen,
            ')' => TokenKind::RightParen,
            '{' => TokenKind::LeftBrace,
            '}' => TokenKind::RightBrace,
            '[' => TokenKind::LeftBracket,
            ']' => TokenKind::RightBracket,
            ',' => TokenKind::Comma,
            ';' => TokenKind::Semicolon,
            '.' => TokenKind::Dot,
            '|' => TokenKind::Pipe,
            '?' => TokenKind::Question,
            '@' => TokenKind::At,
            _ => {
                self.errors.push(LexError {
                    message: format!("invalid character '{character}'"),
                    span: Span::from_positions(start, self.position),
                });
                TokenKind::Invalid(character)
            }
        };

        Token {
            kind,
            span: Span::from_positions(start, self.position),
        }
    }

    fn lex_identifier(&mut self, start: Position, first: char) -> Token {
        let mut text = String::from(first);
        while let Some(character) = self.peek() {
            if character == '_' || character.is_alphanumeric() {
                text.push(character);
                self.advance();
            } else {
                break;
            }
        }

        let kind = match text.as_str() {
            "let" => TokenKind::Keyword(Keyword::Let),
            "mut" => TokenKind::Keyword(Keyword::Mut),
            "const" => TokenKind::Keyword(Keyword::Const),
            "do" => TokenKind::Keyword(Keyword::Do),
            "give" => TokenKind::Keyword(Keyword::Give),
            "show" => TokenKind::Keyword(Keyword::Show),
            "when" => TokenKind::Keyword(Keyword::When),
            "otherwise" => TokenKind::Keyword(Keyword::Otherwise),
            "repeat" => TokenKind::Keyword(Keyword::Repeat),
            "times" => TokenKind::Keyword(Keyword::Times),
            "record" => TokenKind::Keyword(Keyword::Record),
            "choice" => TokenKind::Keyword(Keyword::Choice),
            "match" => TokenKind::Keyword(Keyword::Match),
            "use" => TokenKind::Keyword(Keyword::Use),
            "attempt" => TokenKind::Keyword(Keyword::Attempt),
            "recover" => TokenKind::Keyword(Keyword::Recover),
            "async" => TokenKind::Keyword(Keyword::Async),
            "await" => TokenKind::Keyword(Keyword::Await),
            "true" => TokenKind::Keyword(Keyword::True),
            "false" => TokenKind::Keyword(Keyword::False),
            _ => TokenKind::Identifier(text),
        };

        Token {
            kind,
            span: Span::from_positions(start, self.position),
        }
    }

    fn lex_number(&mut self, start: Position, first: char) -> Token {
        let mut text = String::from(first);

        if first == '0' && matches!(self.peek(), Some('x' | 'X' | 'b' | 'B' | 'o' | 'O')) {
            let prefix = self.advance().expect("checked prefix");
            text.push(prefix);
            while let Some(character) = self.peek() {
                let valid = match prefix {
                    'x' | 'X' => character.is_ascii_hexdigit(),
                    'b' | 'B' => matches!(character, '0' | '1'),
                    'o' | 'O' => matches!(character, '0'..='7'),
                    _ => false,
                };
                if valid || character == '_' {
                    text.push(character);
                    self.advance();
                } else {
                    break;
                }
            }
            return Token {
                kind: TokenKind::Integer(text),
                span: Span::from_positions(start, self.position),
            };
        }

        while let Some(character) = self.peek() {
            if character.is_ascii_digit() || character == '_' {
                text.push(character);
                self.advance();
            } else {
                break;
            }
        }

        let mut is_float = false;
        if self.peek() == Some('.')
            && self
                .chars
                .clone()
                .nth(1)
                .is_some_and(|character| character.is_ascii_digit())
        {
            is_float = true;
            text.push('.');
            self.advance();
            while let Some(character) = self.peek() {
                if character.is_ascii_digit() || character == '_' {
                    text.push(character);
                    self.advance();
                } else {
                    break;
                }
            }
        }

        if matches!(self.peek(), Some('e' | 'E')) {
            is_float = true;
            text.push(self.advance().expect("checked exponent"));
            if matches!(self.peek(), Some('+' | '-')) {
                text.push(self.advance().expect("checked exponent sign"));
            }
            let mut exponent_digit_count = 0usize;
            while let Some(character) = self.peek() {
                if character.is_ascii_digit() || character == '_' {
                    text.push(character);
                    self.advance();
                    if character.is_ascii_digit() {
                        exponent_digit_count += 1;
                    }
                } else {
                    break;
                }
            }
            if exponent_digit_count == 0 {
                self.errors.push(LexError {
                    message: "numeric exponent requires at least one digit".to_string(),
                    span: Span::from_positions(start, self.position),
                });
            }
        }

        Token {
            kind: if is_float {
                TokenKind::Float(text)
            } else {
                TokenKind::Integer(text)
            },
            span: Span::from_positions(start, self.position),
        }
    }

    fn lex_text(&mut self, start: Position) -> Token {
        let mut text = String::new();

        while let Some(character) = self.peek() {
            if character == '"' {
                self.advance();
                return Token {
                    kind: TokenKind::Text(text),
                    span: Span::from_positions(start, self.position),
                };
            }
            if character == '\n' || character == '\r' {
                self.errors.push(LexError {
                    message: "unterminated text literal".to_string(),
                    span: Span::from_positions(start, self.position),
                });
                return Token {
                    kind: TokenKind::Text(text),
                    span: Span::from_positions(start, self.position),
                };
            }
            if character == '\\' {
                self.advance();
                match self.advance() {
                    Some('n') => text.push('\n'),
                    Some('r') => text.push('\r'),
                    Some('t') => text.push('\t'),
                    Some('0') => text.push('\0'),
                    Some('"') => text.push('"'),
                    Some('\\') => text.push('\\'),
                    Some('u') => {
                        if self.peek() == Some('{') {
                            self.advance();
                            let mut hex = String::new();
                            while let Some(digit) = self.peek() {
                                if digit == '}' {
                                    self.advance();
                                    break;
                                }
                                hex.push(digit);
                                self.advance();
                            }
                            match u32::from_str_radix(&hex, 16).ok().and_then(char::from_u32) {
                                Some(character) => text.push(character),
                                None => self.errors.push(LexError {
                                    message: format!("invalid Unicode escape '\\u{{{hex}}}'"),
                                    span: Span::from_positions(start, self.position),
                                }),
                            }
                        } else {
                            self.errors.push(LexError {
                                message: "Unicode escape must use '\\u{...}' syntax".to_string(),
                                span: Span::from_positions(start, self.position),
                            });
                        }
                    }
                    Some(unknown) => self.errors.push(LexError {
                        message: format!("invalid escape '\\{unknown}'"),
                        span: Span::from_positions(start, self.position),
                    }),
                    None => self.errors.push(LexError {
                        message: "unterminated escape sequence".to_string(),
                        span: Span::from_positions(start, self.position),
                    }),
                }
            } else {
                text.push(character);
                self.advance();
            }
        }

        self.errors.push(LexError {
            message: "unterminated text literal".to_string(),
            span: Span::from_positions(start, self.position),
        });
        Token {
            kind: TokenKind::Text(text),
            span: Span::from_positions(start, self.position),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(source: &str) -> (Vec<TokenKind>, Vec<LexError>) {
        let mut lexer = Lexer::new(source);
        let tokens = lexer.lex();
        let kinds = tokens.into_iter().map(|token| token.kind).collect();
        (kinds, lexer.errors().to_vec())
    }

    #[test]
    fn lexes_complete_language_sample() {
        let (kinds, errors) = kinds(
            r#"let name := "Vykro"
mut counter := 0
counter = counter + 1
do calculate(a: Int, b: Int) -> Int { give a + b }
show "Hello"
when true { show 1 } otherwise { show 0 }"#,
        );
        assert!(errors.is_empty());
        assert!(kinds.contains(&TokenKind::Keyword(Keyword::Let)));
        assert!(kinds.contains(&TokenKind::ColonEqual));
        assert!(kinds.contains(&TokenKind::Keyword(Keyword::Mut)));
        assert!(kinds.contains(&TokenKind::Arrow));
        assert!(kinds.contains(&TokenKind::Text("Vykro".to_string())));
    }

    #[test]
    fn lexes_numbers_strings_and_comments() {
        let (kinds, errors) =
            kinds("1 42.5 6.02e23 0xff 0b1010 // comment\n/* outer /* nested */ end */ Text");
        assert!(errors.is_empty());
        assert!(kinds.contains(&TokenKind::Integer("0xff".to_string())));
        assert!(kinds.contains(&TokenKind::Integer("0b1010".to_string())));
        assert!(kinds.contains(&TokenKind::Float("42.5".to_string())));
        assert!(kinds.contains(&TokenKind::Identifier("Text".to_string())));
    }

    #[test]
    fn reports_invalid_character() {
        let (_, errors) = kinds("let $ := 1");
        assert_eq!(errors.len(), 1);
        assert!(errors[0].message.contains("invalid character"));
        assert_eq!(errors[0].span.start_line, 1);
    }

    #[test]
    fn reports_unterminated_text_and_comment() {
        let (_, text_errors) = kinds("\"unterminated");
        assert!(
            text_errors
                .iter()
                .any(|error| error.message.contains("text literal"))
        );

        let (_, comment_errors) = kinds("/* unterminated");
        assert!(
            comment_errors
                .iter()
                .any(|error| error.message.contains("block comment"))
        );
    }

    #[test]
    fn tracks_line_and_column_spans() {
        let mut lexer = Lexer::new("let\n  name");
        let tokens = lexer.lex();
        let name = tokens
            .iter()
            .find(|token| token.kind == TokenKind::Identifier("name".to_string()))
            .expect("name token");
        assert_eq!(name.span.start_line, 2);
        assert_eq!(name.span.start_column, 3);
        assert_eq!(name.span.end_line, 2);
        assert_eq!(name.span.end_column, 7);
        assert_eq!(name.span.end_column, 7);
        assert_eq!(name.span.end_column, 7);
    }

    #[test]
    fn validates_unicode_and_escape_sequences() {
        let (kinds, errors) = kinds(r#""line\n\u{1F680}""#);
        assert!(errors.is_empty());
        assert_eq!(
            kinds.first(),
            Some(&TokenKind::Text("line\n🚀".to_string()))
        );
    }
}
