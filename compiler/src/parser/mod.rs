use crate::ast::*;
use crate::lexer::{Keyword, Span, Token, TokenKind};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParseError {
    pub message: String,
    pub span: Span,
}

pub struct Parser {
    tokens: Vec<Token>,
    index: usize,
    errors: Vec<ParseError>,
}

impl Parser {
    pub fn new(tokens: Vec<Token>) -> Self {
        Self {
            tokens,
            index: 0,
            errors: Vec::new(),
        }
    }

    pub fn parse(mut self) -> (Program, Vec<ParseError>) {
        let mut items = Vec::new();
        while !self.check(TokenKind::Eof) {
            if let Some(item) = self.parse_item() {
                items.push(item);
            } else {
                self.synchronize();
            }
        }
        (Program { items }, self.errors)
    }

    fn parse_item(&mut self) -> Option<Item> {
        if self.check_keyword(Keyword::Let) {
            return self.parse_binding(Keyword::Let).map(Item::Let);
        }
        if self.check_keyword(Keyword::Const) {
            return self.parse_binding(Keyword::Const).map(Item::Const);
        }
        if self.check_keyword(Keyword::Mut) {
            return self.parse_binding(Keyword::Mut).map(Item::Mut);
        }
        if self.check_keyword(Keyword::Async) {
            let async_span = self.current().span;
            self.advance();
            if !self.check_keyword(Keyword::Do) {
                self.error("expected 'do' after 'async'", async_span);
                return None;
            }
            return self.parse_function(true).map(Item::Function);
        }
        if self.check_keyword(Keyword::Do) {
            return self.parse_function(false).map(Item::Function);
        }
        if self.check_keyword(Keyword::Record) {
            return self.parse_record().map(Item::Record);
        }
        if self.check_keyword(Keyword::Choice) {
            return self.parse_choice().map(Item::Choice);
        }
        if self.check_keyword(Keyword::Use) {
            return self.parse_use().map(Item::Use);
        }
        if matches!(
            self.current().kind,
            TokenKind::Keyword(Keyword::Show | Keyword::Give | Keyword::When | Keyword::Repeat)
        ) {
            return self.parse_statement().map(Item::Statement);
        }
        if matches!(self.current().kind, TokenKind::Identifier(_)) {
            return self.parse_statement().map(Item::Statement);
        }

        let span = self.current().span;
        self.error("expected a declaration", span);
        None
    }

    fn parse_binding(&mut self, _keyword: Keyword) -> Option<LetBinding> {
        let start = self.current().span;
        self.advance();
        let name = self.consume_identifier("expected a variable name")?;
        let name_span = self.previous().span;
        let type_annotation = if self.consume(TokenKind::Colon) {
            Some(self.parse_type()?)
        } else {
            None
        };
        if !self.consume(TokenKind::ColonEqual) {
            self.error("expected ':=' after variable name", name_span);
            return None;
        }
        let value = self.parse_expression(0)?;
        let value_end = value_span_end(&value);
        Some(LetBinding {
            name,
            type_annotation,
            value,
            span: Span {
                end: value_end,
                ..start
            },
        })
    }

    fn parse_function(&mut self, is_async: bool) -> Option<Function> {
        let start = self.current().span;
        self.advance();
        let name = self.consume_identifier("expected a function name")?;
        let name_span = self.previous().span;
        if !self.consume(TokenKind::LeftParen) {
            self.error("expected '(' after function name", name_span);
            return None;
        }
        let mut parameters = Vec::new();
        if !self.check(TokenKind::RightParen) {
            loop {
                let parameter_start = self.current().span;
                let parameter_name = self.consume_identifier("expected a parameter name")?;
                let type_annotation = if self.consume(TokenKind::Colon) {
                    Some(self.parse_type()?)
                } else {
                    None
                };
                parameters.push(Parameter {
                    name: parameter_name,
                    type_annotation,
                    span: parameter_start,
                });
                if !self.consume(TokenKind::Comma) {
                    break;
                }
            }
        }
        if !self.consume(TokenKind::RightParen) {
            self.error(
                "expected ')' after function parameters",
                self.current().span,
            );
            return None;
        }
        let return_type = if self.consume(TokenKind::Arrow) {
            Some(self.parse_type()?)
        } else {
            None
        };
        let body = self.parse_block()?;
        let body_end = body.span.end;
        Some(Function {
            name,
            parameters,
            return_type,
            body,
            is_async,
            span: Span {
                end: body_end,
                ..start
            },
        })
    }

    fn parse_record(&mut self) -> Option<Record> {
        let start = self.current().span;
        self.advance();
        let name = self.consume_identifier("expected a record name")?;
        if !self.consume(TokenKind::LeftBrace) {
            self.error("expected '{' after record name", self.current().span);
            return None;
        }
        let mut fields = Vec::new();
        while !self.check(TokenKind::RightBrace) && !self.check(TokenKind::Eof) {
            let field_start = self.current().span;
            let field_name = match self.consume_identifier("expected a field name") {
                Some(name) => name,
                None => {
                    self.advance();
                    continue;
                }
            };
            let type_annotation = if self.consume(TokenKind::Colon) {
                Some(self.parse_type()?)
            } else {
                None
            };
            self.consume(TokenKind::Semicolon);
            fields.push(Field {
                name: field_name,
                type_annotation,
                span: field_start,
            });
        }
        if !self.consume(TokenKind::RightBrace) {
            self.error("expected '}' after record fields", self.current().span);
            return None;
        }
        Some(Record {
            name,
            fields,
            span: Span {
                end: self.previous().span.end,
                ..start
            },
        })
    }

    fn parse_choice(&mut self) -> Option<Choice> {
        let start = self.current().span;
        self.advance();
        let name = self.consume_identifier("expected a choice name")?;
        if !self.consume(TokenKind::LeftBrace) {
            self.error("expected '{' after choice name", self.current().span);
            return None;
        }
        let mut variants = Vec::new();
        while !self.check(TokenKind::RightBrace) && !self.check(TokenKind::Eof) {
            let variant_start = self.current().span;
            let variant_name = match self.consume_identifier("expected a variant name") {
                Some(name) => name,
                None => {
                    self.advance();
                    continue;
                }
            };
            let mut payload_types = Vec::new();
            if self.consume(TokenKind::LeftParen) {
                if !self.check(TokenKind::RightParen) {
                    loop {
                        payload_types.push(self.parse_type()?);
                        if !self.consume(TokenKind::Comma) {
                            break;
                        }
                    }
                }
                if !self.consume(TokenKind::RightParen) {
                    self.error("expected ')' after variant payload", self.current().span);
                    return None;
                }
            }
            variants.push(ChoiceVariant {
                name: variant_name,
                payload_types,
                span: variant_start,
            });
        }
        if !self.consume(TokenKind::RightBrace) {
            self.error("expected '}' after choice variants", self.current().span);
            return None;
        }
        Some(Choice {
            name,
            variants,
            span: Span {
                end: self.previous().span.end,
                ..start
            },
        })
    }

    fn parse_use(&mut self) -> Option<Use> {
        let start = self.current().span;
        self.advance();
        let mut path = Vec::new();
        loop {
            path.push(self.consume_identifier("expected a module name")?);
            if !self.consume(TokenKind::Dot) {
                break;
            }
        }
        Some(Use {
            path,
            span: Span {
                end: self.previous().span.end,
                ..start
            },
        })
    }

    fn parse_block(&mut self) -> Option<Block> {
        let start = self.current().span;
        if !self.consume(TokenKind::LeftBrace) {
            self.error("expected '{' before block", start);
            return None;
        }
        let mut statements = Vec::new();
        while !self.check(TokenKind::RightBrace) && !self.check(TokenKind::Eof) {
            if let Some(statement) = self.parse_statement() {
                statements.push(statement);
            } else {
                self.synchronize_block();
            }
        }
        let end = self.current().span;
        if !self.consume(TokenKind::RightBrace) {
            self.error("expected '}' after block", end);
            return None;
        }
        Some(Block {
            span: Span {
                end: self.previous().span.end,
                ..start
            },
            statements,
        })
    }

    fn parse_statement(&mut self) -> Option<Stmt> {
        if self.check_keyword(Keyword::Let) {
            return self.parse_binding(Keyword::Let).map(Stmt::Let);
        }
        if self.check_keyword(Keyword::Const) {
            return self.parse_binding(Keyword::Const).map(Stmt::Const);
        }
        if self.check_keyword(Keyword::Mut) {
            return self.parse_binding(Keyword::Mut).map(Stmt::Mut);
        }
        if self.check_keyword(Keyword::Show) {
            let span = self.current().span;
            self.advance();
            return self
                .parse_expression(0)
                .map(|expression| Stmt::Show(expression, span));
        }
        if self.check_keyword(Keyword::Give) {
            let span = self.current().span;
            self.advance();
            return self
                .parse_expression(0)
                .map(|expression| Stmt::Give(expression, span));
        }
        if self.check_keyword(Keyword::When) {
            let span = self.current().span;
            self.advance();
            let condition = self.parse_expression(0)?;
            let then_block = self.parse_block()?;
            let otherwise = if self.consume_keyword(Keyword::Otherwise) {
                Some(self.parse_block()?)
            } else {
                None
            };
            return Some(Stmt::When(
                When {
                    condition,
                    then_block,
                    otherwise,
                },
                span,
            ));
        }
        if self.check_keyword(Keyword::Repeat) {
            self.advance();
            let count = self.parse_expression(0)?;
            if !self.consume_keyword(Keyword::Times) {
                self.error("expected 'times' after repeat count", self.current().span);
                return None;
            }
            let body = self.parse_block()?;
            return Some(Stmt::Repeat(Repeat { count, body }));
        }
        if matches!(self.current().kind, TokenKind::Identifier(_))
            && matches!(
                self.tokens.get(self.index + 1).map(|token| &token.kind),
                Some(TokenKind::Equal)
            )
        {
            let name = self.consume_identifier("expected an assignment name")?;
            let span = self.previous().span;
            self.consume(TokenKind::Equal);
            let value = self.parse_expression(0)?;
            return Some(Stmt::Assignment(name, value, span));
        }

        self.parse_expression(0).map(Stmt::Expression)
    }

    fn parse_expression(&mut self, minimum_precedence: u8) -> Option<Expr> {
        let mut left = self.parse_prefix()?;

        loop {
            // Postfix calls and member access bind tighter than any binary or prefix operator.
            match self.current().kind {
                TokenKind::LeftParen => {
                    let start = self.current().span;
                    self.advance();
                    let mut arguments = Vec::new();
                    if !self.check(TokenKind::RightParen) {
                        loop {
                            arguments.push(self.parse_expression(0)?);
                            if !self.consume(TokenKind::Comma) {
                                break;
                            }
                        }
                    }
                    if !self.consume(TokenKind::RightParen) {
                        self.error("expected ')' after arguments", self.current().span);
                        return None;
                    }
                    left = Expr::Call(Box::new(left), arguments, start);
                    continue;
                }
                TokenKind::Dot => {
                    let start = self.current().span;
                    self.advance();
                    let member = self.consume_identifier("expected a member name")?;
                    left = Expr::Member(Box::new(left), member, start);
                    continue;
                }
                _ => {}
            }

            let Some((operator, precedence)) = self.binary_operator() else {
                break;
            };
            if precedence < minimum_precedence {
                break;
            }
            self.advance();
            let right = self.parse_expression(precedence + 1)?;
            let span = expr_span(&left);
            left = Expr::Binary(Box::new(left), operator, Box::new(right), span);
        }

        Some(left)
    }

    fn parse_prefix(&mut self) -> Option<Expr> {
        let token = self.current().clone();
        match &token.kind {
            TokenKind::Integer(value) => {
                self.advance();
                Some(Expr::Integer(value.clone(), token.span))
            }
            TokenKind::Float(value) => {
                self.advance();
                Some(Expr::Float(value.clone(), token.span))
            }
            TokenKind::Text(value) => {
                self.advance();
                Some(Expr::Text(value.clone(), token.span))
            }
            TokenKind::Keyword(Keyword::True) => {
                self.advance();
                Some(Expr::Bool(true, token.span))
            }
            TokenKind::Keyword(Keyword::False) => {
                self.advance();
                Some(Expr::Bool(false, token.span))
            }
            TokenKind::Identifier(name) => {
                self.advance();
                Some(Expr::Identifier(name.clone(), token.span))
            }
            TokenKind::LeftParen => {
                self.advance();
                let expression = self.parse_expression(0)?;
                if !self.consume(TokenKind::RightParen) {
                    self.error("expected ')' after expression", self.current().span);
                    return None;
                }
                Some(Expr::Group(Box::new(expression), token.span))
            }
            TokenKind::Minus => {
                self.advance();
                let expression = self.parse_expression(7)?;
                Some(Expr::Unary(
                    UnaryOp::Negate,
                    Box::new(expression),
                    token.span,
                ))
            }
            TokenKind::Not => {
                self.advance();
                let expression = self.parse_expression(7)?;
                Some(Expr::Unary(UnaryOp::Not, Box::new(expression), token.span))
            }
            TokenKind::Keyword(Keyword::Await) => {
                self.advance();
                let expression = self.parse_expression(7)?;
                Some(Expr::Await(Box::new(expression), token.span))
            }
            _ => {
                self.error("expected an expression", token.span);
                None
            }
        }
    }

    fn binary_operator(&self) -> Option<(BinaryOp, u8)> {
        let operator = match self.current().kind {
            TokenKind::Plus => (BinaryOp::Add, 3),
            TokenKind::Minus => (BinaryOp::Subtract, 3),
            TokenKind::Star => (BinaryOp::Multiply, 4),
            TokenKind::Slash => (BinaryOp::Divide, 4),
            TokenKind::Percent => (BinaryOp::Remainder, 4),
            TokenKind::EqualEqual => (BinaryOp::Equal, 2),
            TokenKind::NotEqual => (BinaryOp::NotEqual, 2),
            TokenKind::Less => (BinaryOp::Less, 2),
            TokenKind::LessEqual => (BinaryOp::LessEqual, 2),
            TokenKind::Greater => (BinaryOp::Greater, 2),
            TokenKind::GreaterEqual => (BinaryOp::GreaterEqual, 2),
            _ => return None,
        };
        Some(operator)
    }

    fn parse_type(&mut self) -> Option<TypeExpr> {
        let name = self.consume_identifier("expected a type name")?;
        let start = self.previous().span;
        let mut generics = Vec::new();
        if self.consume(TokenKind::Less) {
            loop {
                generics.push(self.parse_type()?);
                if !self.consume(TokenKind::Comma) {
                    break;
                }
            }
            if !self.consume(TokenKind::Greater) {
                self.error(
                    "expected '>' after generic type arguments",
                    self.current().span,
                );
                return None;
            }
        }
        Some(TypeExpr {
            name,
            generics,
            span: start,
        })
    }

    fn synchronize(&mut self) {
        while !self.check(TokenKind::Eof) {
            if matches!(
                self.current().kind,
                TokenKind::Keyword(
                    Keyword::Let
                        | Keyword::Const
                        | Keyword::Mut
                        | Keyword::Do
                        | Keyword::Async
                        | Keyword::Record
                        | Keyword::Choice
                        | Keyword::Use
                )
            ) {
                return;
            }
            self.advance();
        }
    }

    fn synchronize_block(&mut self) {
        while !self.check(TokenKind::Eof) && !self.check(TokenKind::RightBrace) {
            if matches!(
                self.current().kind,
                TokenKind::Keyword(
                    Keyword::Let
                        | Keyword::Const
                        | Keyword::Mut
                        | Keyword::Show
                        | Keyword::Give
                        | Keyword::When
                        | Keyword::Repeat
                )
            ) {
                return;
            }
            self.advance();
        }
    }

    fn consume_identifier(&mut self, message: &str) -> Option<String> {
        match &self.current().kind {
            TokenKind::Identifier(name) => {
                let name = name.clone();
                self.advance();
                Some(name)
            }
            _ => {
                self.error(message, self.current().span);
                None
            }
        }
    }

    fn consume_keyword(&mut self, keyword: Keyword) -> bool {
        if self.check_keyword(keyword) {
            self.advance();
            true
        } else {
            false
        }
    }

    fn consume(&mut self, kind: TokenKind) -> bool {
        if self.check(kind) {
            self.advance();
            true
        } else {
            false
        }
    }

    fn check_keyword(&self, keyword: Keyword) -> bool {
        matches!(&self.current().kind, TokenKind::Keyword(actual) if *actual == keyword)
    }

    fn check(&self, kind: TokenKind) -> bool {
        self.current().kind == kind
    }

    fn current(&self) -> &Token {
        self.tokens
            .get(self.index)
            .unwrap_or(self.tokens.last().unwrap())
    }

    fn previous(&self) -> &Token {
        self.tokens
            .get(self.index.saturating_sub(1))
            .unwrap_or(self.tokens.first().unwrap())
    }

    fn advance(&mut self) -> &Token {
        if !self.check(TokenKind::Eof) {
            self.index += 1;
        }
        self.previous()
    }

    fn error(&mut self, message: impl Into<String>, span: Span) {
        self.errors.push(ParseError {
            message: message.into(),
            span,
        });
    }
}

fn expr_span(expression: &Expr) -> Span {
    match expression {
        Expr::Integer(_, span)
        | Expr::Float(_, span)
        | Expr::Text(_, span)
        | Expr::Bool(_, span)
        | Expr::Identifier(_, span)
        | Expr::Unary(_, _, span)
        | Expr::Binary(_, _, _, span)
        | Expr::Call(_, _, span)
        | Expr::Group(_, span)
        | Expr::Member(_, _, span)
        | Expr::Await(_, span) => *span,
    }
}

fn value_span_end(expression: &Expr) -> usize {
    expr_span(expression).end
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lexer::Lexer;

    fn parse(source: &str) -> (Program, Vec<ParseError>) {
        let mut lexer = Lexer::new(source);
        let tokens = lexer.lex();
        assert!(lexer.errors().is_empty());
        Parser::new(tokens).parse()
    }

    #[test]
    fn parses_variables_and_expression() {
        let (program, errors) = parse("let answer := 20 + 30\nshow answer");
        assert!(errors.is_empty());
        assert_eq!(program.items.len(), 2);
        assert!(matches!(program.items[0], Item::Let(_)));
    }

    #[test]
    fn parses_function_record_choice_and_use() {
        let source = r#"
use std.math
record Person { name: Text age: Int }
choice Status { Ready Running Failed(Text) }
do calculate(a: Int, b: Int) -> Int { give a + b }
"#;
        let (program, errors) = parse(source);
        assert!(errors.is_empty());
        assert_eq!(program.items.len(), 4);
    }

    #[test]
    fn parses_condition_loop_and_async_function() {
        let source = r#"
async do fetch_data() -> Result<Data, Error> { give await network.get("/data") }
when answer > 40 { show "Large" } otherwise { show "Small" }
repeat 10 times { show "Vykro" }
"#;
        let (program, errors) = parse(source);
        assert!(errors.is_empty());
        assert_eq!(program.items.len(), 3);
    }

    #[test]
    fn reports_missing_function_name() {
        let (program, errors) = parse("do () {}");
        assert!(program.items.is_empty());
        assert!(
            errors
                .iter()
                .any(|error| error.message.contains("function name"))
        );
    }

    #[test]
    fn recovers_at_the_next_declaration() {
        let (program, errors) = parse("do () {} let answer := 42");
        assert_eq!(program.items.len(), 1);
        assert!(!errors.is_empty());
    }
    #[test]
    fn postfix_calls_and_members_bind_tighter_than_infix_operators() {
        let (program, errors) = parse(
            "do inc(n: Int) -> Int { give n + 1 }
show inc(2) + inc(3) * 2
show -inc(4) + 10",
        );
        assert!(errors.is_empty(), "unexpected parse errors: {errors:?}");
        let Item::Statement(Stmt::Show(Expr::Binary(left, BinaryOp::Add, right, _), _)) =
            &program.items[1]
        else {
            panic!("expected top-level binary show, got {:?}", program.items[1]);
        };
        assert!(matches!(left.as_ref(), Expr::Call(_, _, _)));
        assert!(matches!(
            right.as_ref(),
            Expr::Binary(inner, BinaryOp::Multiply, _, _) if matches!(inner.as_ref(), Expr::Call(_, _, _))
        ));
        assert!(matches!(program.items[2], Item::Statement(Stmt::Show(Expr::Binary(_, BinaryOp::Add, _, _), _))));
    }

}
