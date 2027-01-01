use crate::ast::*;
use crate::lexer::Span;
use std::collections::{HashMap, HashSet};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LintDiagnostic {
    pub message: String,
    pub span: Span,
}

pub fn lint(program: &Program) -> Vec<LintDiagnostic> {
    let mut diagnostics = Vec::new();
    let mut declared = HashSet::new();
    let mut used = HashMap::<String, Vec<Span>>::new();
    let mut bindings = Vec::new();

    for item in &program.items {
        match item {
            Item::Let(binding) | Item::Const(binding) | Item::Mut(binding) => {
                bindings.push(binding);
                if !declared.insert(binding.name.clone()) {
                    diagnostics.push(LintDiagnostic {
                        message: format!("binding '{}' is declared more than once", binding.name),
                        span: binding.span,
                    });
                }
                collect_expression_uses(&binding.value, &mut used);
            }
            Item::Function(function) => {
                if declared.insert(function.name.clone()) {
                    for parameter in &function.parameters {
                        used.entry(parameter.name.clone())
                            .or_default()
                            .push(parameter.span);
                    }
                    lint_block(&function.body, &mut used, &mut diagnostics);
                }
            }
            Item::Record(record) => {
                declared.insert(record.name.clone());
            }
            Item::Choice(choice) => {
                declared.insert(choice.name.clone());
            }
            Item::Use(_) => {}
            Item::Statement(statement) => lint_statement(statement, &mut used, &mut diagnostics),
        }
    }

    for binding in bindings {
        if !used.contains_key(&binding.name) {
            diagnostics.push(LintDiagnostic {
                message: format!("binding '{}' is never used", binding.name),
                span: binding.span,
            });
        }
    }
    diagnostics
}

fn lint_block(
    block: &Block,
    used: &mut HashMap<String, Vec<Span>>,
    diagnostics: &mut Vec<LintDiagnostic>,
) {
    for statement in &block.statements {
        lint_statement(statement, used, diagnostics);
    }
}

fn lint_statement(
    statement: &Stmt,
    used: &mut HashMap<String, Vec<Span>>,
    diagnostics: &mut Vec<LintDiagnostic>,
) {
    match statement {
        Stmt::Let(binding) | Stmt::Const(binding) | Stmt::Mut(binding) => {
            collect_expression_uses(&binding.value, used);
        }
        Stmt::Assignment(_, expression, _) | Stmt::Expression(expression) => {
            collect_expression_uses(expression, used);
        }
        Stmt::Show(expression, _) | Stmt::Give(expression, _) => {
            collect_expression_uses(expression, used);
        }
        Stmt::When(when, _) => {
            collect_expression_uses(&when.condition, used);
            lint_block(&when.then_block, used, diagnostics);
            if let Some(otherwise) = &when.otherwise {
                lint_block(otherwise, used, diagnostics);
            }
        }
        Stmt::Repeat(repeat) => {
            collect_expression_uses(&repeat.count, used);
            lint_block(&repeat.body, used, diagnostics);
        }
    }
}

fn collect_expression_uses(expression: &Expr, used: &mut HashMap<String, Vec<Span>>) {
    match expression {
        Expr::Identifier(name, span) => {
            used.entry(name.clone()).or_default().push(*span);
        }
        Expr::Unary(_, expression, _) | Expr::Group(expression, _) | Expr::Await(expression, _) => {
            collect_expression_uses(expression, used);
        }
        Expr::Binary(left, _, right, _) => {
            collect_expression_uses(left, used);
            collect_expression_uses(right, used);
        }
        Expr::Call(function, arguments, _) => {
            collect_expression_uses(function, used);
            for argument in arguments {
                collect_expression_uses(argument, used);
            }
        }
        Expr::Member(expression, _, _) => collect_expression_uses(expression, used),
        Expr::Integer(_, _) | Expr::Float(_, _) | Expr::Text(_, _) | Expr::Bool(_, _) => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lexer::Lexer;
    use crate::parser::Parser;

    fn lint(source: &str) -> Vec<LintDiagnostic> {
        let mut lexer = Lexer::new(source);
        let tokens = lexer.lex();
        assert!(lexer.errors().is_empty());
        let (program, errors) = Parser::new(tokens).parse();
        assert!(errors.is_empty());
        super::lint(&program)
    }

    #[test]
    fn reports_unused_binding() {
        let diagnostics = lint("let unused := 42");
        assert!(
            diagnostics
                .iter()
                .any(|diagnostic| diagnostic.message.contains("unused"))
        );
    }

    #[test]
    fn accepts_binding_used_in_show() {
        let diagnostics = lint("let answer := 42\nshow answer");
        assert!(diagnostics.is_empty());
    }
}
