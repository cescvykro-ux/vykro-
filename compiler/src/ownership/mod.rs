use crate::ast::*;
use crate::lexer::Span;
use std::collections::HashMap;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OwnershipError {
    pub message: String,
    pub span: Span,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BindingState {
    Available,
    Moved,
}

pub fn analyze(program: &Program) -> Vec<OwnershipError> {
    let mut errors = Vec::new();
    let mut top_level = HashMap::<String, BindingState>::new();
    for item in &program.items {
        match item {
            Item::Let(binding) | Item::Const(binding) | Item::Mut(binding) => {
                top_level.insert(binding.name.clone(), BindingState::Available);
                analyze_expression(&binding.value, &top_level, &mut errors);
            }
            Item::Function(function) => analyze_block(&function.body, &mut top_level, &mut errors),
            Item::Statement(statement) => analyze_statement(statement, &mut top_level, &mut errors),
            Item::Use(_) | Item::Record(_) | Item::Choice(_) => {}
        }
    }
    errors
}

fn analyze_block(
    block: &Block,
    bindings: &mut HashMap<String, BindingState>,
    errors: &mut Vec<OwnershipError>,
) {
    let outer = bindings.clone();
    for statement in &block.statements {
        analyze_statement(statement, bindings, errors);
    }
    let _ = outer;
}

fn analyze_statement(
    statement: &Stmt,
    bindings: &mut HashMap<String, BindingState>,
    errors: &mut Vec<OwnershipError>,
) {
    match statement {
        Stmt::Let(binding) | Stmt::Const(binding) | Stmt::Mut(binding) => {
            analyze_expression(&binding.value, bindings, errors);
            bindings.insert(binding.name.clone(), BindingState::Available);
        }
        Stmt::Assignment(name, expression, span) => {
            analyze_expression(expression, bindings, errors);
            if matches!(bindings.get(name), Some(BindingState::Moved)) {
                errors.push(OwnershipError {
                    message: format!("cannot assign moved binding '{name}'"),
                    span: *span,
                });
            }
        }
        Stmt::Expression(expression) | Stmt::Show(expression, _) | Stmt::Give(expression, _) => {
            analyze_expression(expression, bindings, errors);
        }
        Stmt::When(when, _) => {
            analyze_expression(&when.condition, bindings, errors);
            analyze_block(&when.then_block, bindings, errors);
            if let Some(otherwise) = &when.otherwise {
                analyze_block(otherwise, bindings, errors);
            }
        }
        Stmt::Repeat(repeat) => {
            analyze_expression(&repeat.count, bindings, errors);
            analyze_block(&repeat.body, bindings, errors);
        }
    }
}

fn analyze_expression(
    expression: &Expr,
    bindings: &HashMap<String, BindingState>,
    errors: &mut Vec<OwnershipError>,
) {
    match expression {
        Expr::Identifier(name, span) => {
            if matches!(bindings.get(name), Some(BindingState::Moved)) {
                errors.push(OwnershipError {
                    message: format!("use of moved binding '{name}'"),
                    span: *span,
                });
            }
        }
        Expr::Unary(_, expression, _) | Expr::Group(expression, _) | Expr::Await(expression, _) => {
            analyze_expression(expression, bindings, errors);
        }
        Expr::Binary(left, _, right, _) => {
            analyze_expression(left, bindings, errors);
            analyze_expression(right, bindings, errors);
        }
        Expr::Call(function, arguments, _) => {
            analyze_expression(function, bindings, errors);
            for argument in arguments {
                analyze_expression(argument, bindings, errors);
            }
        }
        Expr::Member(expression, _, _) => analyze_expression(expression, bindings, errors),
        Expr::Integer(_, _) | Expr::Float(_, _) | Expr::Text(_, _) | Expr::Bool(_, _) => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lexer::Lexer;
    use crate::parser::Parser;

    #[test]
    fn accepts_available_bindings() {
        let mut lexer = Lexer::new("let value := 42\nshow value");
        let tokens = lexer.lex();
        let (program, errors) = Parser::new(tokens).parse();
        assert!(errors.is_empty());
        assert!(analyze(&program).is_empty());
    }

    #[test]
    fn tracks_block_binding_names() {
        let mut lexer = Lexer::new("do run() { let temporary := 1 show temporary }");
        let tokens = lexer.lex();
        let (program, errors) = Parser::new(tokens).parse();
        assert!(errors.is_empty());
        assert!(analyze(&program).is_empty());
    }
}
