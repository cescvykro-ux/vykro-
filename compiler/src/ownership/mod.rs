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

#[derive(Debug, Clone, Copy)]
struct TrackedBinding {
    state: BindingState,
    is_copy: bool,
}

/// Performs lexical ownership tracking.
///
/// Scalar values (`Int`, `UInt`, `Float`, `Bool`) are implicitly copied. Non-copy bindings
/// (`Text` and aggregate values) transfer ownership when bound to a new binding, assigned
/// to another variable, or passed as function arguments. `show`, conditions, and arithmetic
/// only read (borrow) bindings and never move them.
pub fn analyze(program: &Program) -> Vec<OwnershipError> {
    let mut analyzer = OwnershipAnalyzer {
        scopes: vec![HashMap::new()],
        ..OwnershipAnalyzer::default()
    };
    analyzer.function_names = program
        .items
        .iter()
        .filter_map(|item| match item {
            Item::Function(function) => Some(function.name.clone()),
            _ => None,
        })
        .collect();
    for item in &program.items {
        match item {
            Item::Let(binding) => analyzer.analyze_binding(binding, false),
            Item::Const(binding) => analyzer.analyze_binding(binding, false),
            Item::Mut(binding) => analyzer.analyze_binding(binding, true),
            Item::Statement(statement) => analyzer.analyze_statement(statement),
            Item::Function(function) => analyzer.analyze_function(function),
            Item::Record(_) | Item::Choice(_) | Item::Use(_) => {}
        }
    }
    analyzer.errors
}

#[derive(Default)]
struct OwnershipAnalyzer {
    scopes: Vec<HashMap<String, TrackedBinding>>,
    function_names: std::collections::HashSet<String>,
    errors: Vec<OwnershipError>,
}

impl OwnershipAnalyzer {
    fn analyze_function(&mut self, function: &Function) {
        // Keep scope 0 (top-level bindings) visible inside function bodies.
        let globals = self.scopes.first().cloned().unwrap_or_default();
        self.scopes = vec![globals, HashMap::new()];
        for parameter in &function.parameters {
            let is_copy = parameter
                .type_annotation
                .as_ref()
                .map(type_expr_is_copy)
                .unwrap_or(true);
            self.define_binding(
                &parameter.name,
                TrackedBinding {
                    state: BindingState::Available,
                    is_copy,
                },
            );
        }
        self.analyze_block(&function.body);
        let globals = self.scopes.first().cloned().unwrap_or_default();
        self.scopes = vec![globals];
    }

    fn push_scope(&mut self) {
        self.scopes.push(HashMap::new());
    }

    fn pop_scope(&mut self) {
        self.scopes.pop();
    }

    fn lookup(&self, name: &str) -> Option<TrackedBinding> {
        self.scopes.iter().rev().find_map(|scope| scope.get(name)).copied()
    }

    fn define_binding(&mut self, name: &str, binding: TrackedBinding) {
        if let Some(scope) = self.scopes.last_mut() {
            scope.insert(name.to_string(), binding);
        }
    }

    fn set_state(&mut self, name: &str, state: BindingState) {
        for scope in self.scopes.iter_mut().rev() {
            if let Some(binding) = scope.get_mut(name) {
                binding.state = state;
                return;
            }
        }
    }

    fn move_if_non_copy(&mut self, expression: &Expr) {
        if let Expr::Identifier(name, span) = strip_group(expression) {
            if let Some(binding) = self.lookup(name) {
                if !binding.is_copy {
                    if binding.state == BindingState::Moved {
                        self.errors.push(OwnershipError {
                            message: format!("use of moved binding '{name}'"),
                            span: *span,
                        });
                    } else {
                        self.set_state(name, BindingState::Moved);
                    }
                }
            }
        }
        // Still validate nested expressions inside non-identifier positions.
        if !matches!(expression, Expr::Identifier(_, _)) {
            self.analyze_expression(expression);
        }
    }

    fn analyze_block(&mut self, block: &Block) {
        self.push_scope();
        for statement in &block.statements {
            self.analyze_statement(statement);
        }
        self.pop_scope();
    }

    fn analyze_binding(&mut self, binding: &LetBinding, _mutable: bool) {
        self.analyze_expression(&binding.value);
        self.move_if_non_copy(&binding.value);
        let is_copy = binding
            .type_annotation
            .as_ref()
            .map(type_expr_is_copy)
            .unwrap_or_else(|| expr_is_copy(&binding.value, self));
        self.define_binding(
            &binding.name,
            TrackedBinding {
                state: BindingState::Available,
                is_copy,
            },
        );
    }

    fn analyze_statement(&mut self, statement: &Stmt) {
        match statement {
            Stmt::Let(binding) | Stmt::Const(binding) | Stmt::Mut(binding) => {
                self.analyze_binding(binding, matches!(statement, Stmt::Mut(_)));
            }
            Stmt::Assignment(name, expression, _span) => {
                self.analyze_expression(expression);
                self.move_if_non_copy(expression);
                if let Some(binding) = self.lookup(name) {
                    let new_is_copy = expr_is_copy(expression, self);
                    let updated_copy_flag = binding.is_copy || new_is_copy;
                    self.set_state(name, BindingState::Available);
                    if !updated_copy_flag {
                        for scope in self.scopes.iter_mut().rev() {
                            if let Some(slot) = scope.get_mut(name) {
                                slot.is_copy = new_is_copy;
                                break;
                            }
                        }
                    }
                }
            }
            Stmt::Expression(expression) => {
                self.analyze_expression(expression);
            }
            Stmt::Show(expression, _) => {
                // show borrows its operand; reading a Text value for output never moves it.
                self.analyze_expression(expression);
            }
            Stmt::Give(expression, _) => {
                self.analyze_expression(expression);
                self.move_if_non_copy(expression);
            }
            Stmt::When(when, _) => {
                self.analyze_expression(&when.condition);
                let before = self.scopes.clone();
                self.analyze_block(&when.then_block);
                let after_then = self.scopes.clone();
                self.scopes = before.clone();
                let after_otherwise = if let Some(otherwise) = &when.otherwise {
                    self.analyze_block(otherwise);
                    self.scopes.clone()
                } else {
                    before.clone()
                };
                self.scopes = before;
                self.merge_branch_states(&after_then, &after_otherwise);
            }
            Stmt::Repeat(repeat) => {
                self.analyze_expression(&repeat.count);
                let before = self.scopes.clone();
                self.analyze_block(&repeat.body);
                self.scopes = before;
            }
        }
    }

    fn merge_branch_states(
        &mut self,
        then_scopes: &[HashMap<String, TrackedBinding>],
        else_scopes: &[HashMap<String, TrackedBinding>],
    ) {
        for (level, scope) in self.scopes.iter_mut().enumerate() {
            let names: Vec<String> = scope.keys().cloned().collect();
            for name in names {
                let then_state = then_scopes
                    .get(level)
                    .and_then(|s| s.get(&name))
                    .map(|b| b.state);
                let else_state = else_scopes
                    .get(level)
                    .and_then(|s| s.get(&name))
                    .map(|b| b.state);
                // Conservative join: a binding is Available afterwards only when both paths
                // leave it Available. If either path moved it, subsequent use is rejected
                // unless it is reassigned first.
                let merged = match (then_state, else_state) {
                    (Some(BindingState::Available), Some(BindingState::Available)) => {
                        BindingState::Available
                    }
                    (None, Some(BindingState::Available)) => BindingState::Available,
                    (Some(BindingState::Available), None) => BindingState::Available,
                    (None, None) => BindingState::Available,
                    _ => BindingState::Moved,
                };
                if let Some(binding) = scope.get_mut(&name) {
                    binding.state = merged;
                }
            }
        }
    }

    fn analyze_expression(&mut self, expression: &Expr) {
        match expression {
            Expr::Identifier(name, span) => {
                if let Some(binding) = self.lookup(name) {
                    if binding.state == BindingState::Moved {
                        self.errors.push(OwnershipError {
                            message: format!("use of moved binding '{name}'"),
                            span: *span,
                        });
                    }
                }
            }
            Expr::Unary(_, inner, _) | Expr::Group(inner, _) | Expr::Await(inner, _) => {
                self.analyze_expression(inner);
            }
            Expr::Binary(left, _, right, _) => {
                self.analyze_expression(left);
                self.analyze_expression(right);
            }
            Expr::Call(function, arguments, _) => {
                self.analyze_expression(function);
                let is_builtin_assert = matches!(function.as_ref(), Expr::Identifier(name, _) if name == "assert");
                for argument in arguments {
                    if is_builtin_assert {
                        self.analyze_expression(argument);
                    } else {
                        self.move_if_non_copy(argument);
                    }
                }
            }
            Expr::Member(inner, _, _) => self.analyze_expression(inner),
            Expr::Integer(_, _) | Expr::Float(_, _) | Expr::Text(_, _) | Expr::Bool(_, _) => {}
        }
    }
}

fn strip_group(mut expression: &Expr) -> &Expr {
    while let Expr::Group(inner, _) = expression {
        expression = inner;
    }
    expression
}

fn type_expr_is_copy(type_expr: &TypeExpr) -> bool {
    matches!(type_expr.name.as_str(), "Int" | "UInt" | "Float" | "Bool" | "Void")
}

fn expr_is_copy(expression: &Expr, analyzer: &OwnershipAnalyzer) -> bool {
    match strip_group(expression) {
        Expr::Integer(_, _) | Expr::Float(_, _) | Expr::Bool(_, _) => true,
        Expr::Identifier(name, _) => analyzer.lookup(name).map(|b| b.is_copy).unwrap_or(false),
        Expr::Unary(_, inner, _) => expr_is_copy(inner, analyzer),
        Expr::Binary(left, _, right, _) => expr_is_copy(left, analyzer) && expr_is_copy(right, analyzer),
        Expr::Call(_, _, _) => true,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lexer::Lexer;
    use crate::parser::Parser;

    fn check(source: &str) -> Vec<OwnershipError> {
        let mut lexer = Lexer::new(source);
        let tokens = lexer.lex();
        let (program, errors) = Parser::new(tokens).parse();
        assert!(errors.is_empty(), "parse failed: {errors:?}");
        analyze(&program)
    }

    #[test]
    fn accepts_available_bindings() {
        assert!(check("let value := 42\nshow value").is_empty());
    }

    #[test]
    fn tracks_block_binding_names() {
        assert!(check("do run() { let temporary := 1 show temporary }").is_empty());
    }

    #[test]
    fn rejects_use_after_move_for_non_copy_text() {
        let errors = check("do take(s: Text) { show s }\nlet greeting := \"hi\"\ntake(greeting)\nshow greeting");
        assert_eq!(errors.len(), 1, "expected one use-after-move error: {errors:?}");
        assert!(errors[0].message.contains("use of moved binding 'greeting'"));
    }

    #[test]
    fn copies_scalars_without_moving_them() {
        assert!(check("do inc(n: Int) -> Int { give n + 1 }\nlet n := 5\nlet m := n\nshow inc(n) + m").is_empty());
    }

    #[test]
    fn inner_scope_bindings_do_not_leak_or_clobber_outer_bindings() {
        assert!(check("let x := \"outer\"\nwhen true { let x := 1\nshow x }\nshow x").is_empty());
        assert!(check("when true { let inner := \"s\" }\nshow inner").is_empty());
    }

    #[test]
    fn branch_moves_are_tracked_conservatively_and_reassignment_restores() {
        assert!(
            check("do take(s: Text) { show s }\nlet s := \"hi\"\nwhen true { take(s) }").is_empty()
        );
        let one_branch =
            check("do take(s: Text) { show s }\nlet s := \"hi\"\nwhen true { take(s) }\nshow s");
        assert_eq!(
            one_branch.len(),
            1,
            "conditional move followed by use must error: {one_branch:?}"
        );
        let both = check("do take(s: Text) { show s }\nlet s := \"hi\"\nwhen true { take(s) } otherwise { take(s) }\nshow s");
        assert_eq!(both.len(), 1, "expected move after both branches: {both:?}");
        assert!(check(
            "do take(s: Text) { show s }\nlet s := \"hi\"\nwhen true { take(s) }\nlet s := \"fresh\"\nshow s"
        )
        .is_empty());
    }
}
