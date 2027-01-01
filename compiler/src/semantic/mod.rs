use crate::ast::*;
use crate::lexer::Span;
use std::collections::{HashMap, HashSet};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SemanticError {
    pub message: String,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum ValueType {
    Int,
    UInt,
    Float,
    Bool,
    Text,
    Unit,
    Unknown,
    Record(String),
    Choice(String),
    List(Box<ValueType>),
    Result(Box<ValueType>, Box<ValueType>),
    Function,
    Never,
}

#[derive(Debug, Clone)]
struct Symbol {
    value_type: ValueType,
    mutable: bool,
}

#[derive(Default)]
pub struct Analyzer {
    errors: Vec<SemanticError>,
    scopes: Vec<HashMap<String, Symbol>>,
    functions: HashMap<String, (Vec<ValueType>, Option<ValueType>)>,
    current_return_type: Option<ValueType>,
}

impl Analyzer {
    pub fn analyze(mut self, program: &Program) -> Vec<SemanticError> {
        self.push_scope();

        let mut declarations = HashSet::new();
        for item in &program.items {
            let (name, span) = match item {
                Item::Let(binding) | Item::Const(binding) | Item::Mut(binding) => {
                    (Some(binding.name.as_str()), Some(binding.span))
                }
                Item::Function(function) => (Some(function.name.as_str()), Some(function.span)),
                Item::Record(record) => (Some(record.name.as_str()), Some(record.span)),
                Item::Choice(choice) => (Some(choice.name.as_str()), Some(choice.span)),
                Item::Use(_) | Item::Statement(_) => (None, None),
            };
            if let (Some(name), Some(span)) = (name, span) {
                if !declarations.insert(name.to_string()) {
                    self.error(format!("duplicate declaration '{name}'"), span);
                }
            }
        }

        for item in &program.items {
            match item {
                Item::Function(function) if declarations.contains(&function.name) => {
                    let parameter_types: Vec<ValueType> = function
                        .parameters
                        .iter()
                        .map(|parameter| {
                            parameter
                                .type_annotation
                                .as_ref()
                                .map(type_expr_to_type)
                                .unwrap_or(ValueType::Unknown)
                        })
                        .collect();
                    let return_type = function.return_type.as_ref().map(type_expr_to_type);
                    self.functions.insert(
                        function.name.clone(),
                        (parameter_types.clone(), return_type),
                    );
                    self.define(
                        function.name.clone(),
                        Symbol {
                            value_type: ValueType::Function,
                            mutable: false,
                        },
                    );
                }
                Item::Record(record) if declarations.contains(&record.name) => {
                    self.define(
                        record.name.clone(),
                        Symbol {
                            value_type: ValueType::Record(record.name.clone()),
                            mutable: false,
                        },
                    );
                }
                Item::Choice(choice) if declarations.contains(&choice.name) => {
                    self.define(
                        choice.name.clone(),
                        Symbol {
                            value_type: ValueType::Choice(choice.name.clone()),
                            mutable: false,
                        },
                    );
                }
                Item::Let(binding) if declarations.contains(&binding.name) => {
                    self.define(
                        binding.name.clone(),
                        Symbol {
                            value_type: binding
                                .type_annotation
                                .as_ref()
                                .map(type_expr_to_type)
                                .unwrap_or(ValueType::Unknown),
                            mutable: false,
                        },
                    );
                }
                Item::Const(binding) if declarations.contains(&binding.name) => {
                    self.define(
                        binding.name.clone(),
                        Symbol {
                            value_type: binding
                                .type_annotation
                                .as_ref()
                                .map(type_expr_to_type)
                                .unwrap_or(ValueType::Unknown),
                            mutable: false,
                        },
                    );
                }
                Item::Mut(binding) if declarations.contains(&binding.name) => {
                    self.define(
                        binding.name.clone(),
                        Symbol {
                            value_type: binding
                                .type_annotation
                                .as_ref()
                                .map(type_expr_to_type)
                                .unwrap_or(ValueType::Unknown),
                            mutable: true,
                        },
                    );
                }
                _ => {}
            }
        }

        for item in &program.items {
            match item {
                Item::Let(binding) => self.declare_binding(binding, false),
                Item::Const(binding) => self.declare_binding(binding, false),
                Item::Mut(binding) => self.declare_binding(binding, true),
                Item::Function(function) => self.declare_function(function),
                Item::Record(record) => self.declare_record(record),
                Item::Choice(choice) => self.declare_choice(choice),
                Item::Use(use_item) => self.check_use(use_item),
                Item::Statement(statement) => {
                    self.check_statement(statement);
                }
            }
        }

        self.errors
    }

    fn push_scope(&mut self) {
        self.scopes.push(HashMap::new());
    }

    fn pop_scope(&mut self) {
        self.scopes.pop();
    }

    fn declare_binding(&mut self, binding: &LetBinding, mutable: bool) {
        let inferred = self.check_expr(&binding.value);
        let declared = binding.type_annotation.as_ref().map(type_expr_to_type);
        if let (Some(declared), inferred) = (declared, inferred.clone()) {
            if !types_compatible(&declared, &inferred) {
                self.error(
                    format!(
                        "type mismatch: binding '{}' expects {}, found {}",
                        binding.name,
                        type_name(&declared),
                        type_name(&inferred)
                    ),
                    binding.span,
                );
            }
        }
        let symbol_type = binding
            .type_annotation
            .as_ref()
            .map(type_expr_to_type)
            .unwrap_or(inferred);
        self.define(
            binding.name.clone(),
            Symbol {
                value_type: symbol_type,
                mutable,
            },
        );
    }

    fn declare_function(&mut self, function: &Function) {
        let parameter_types: Vec<ValueType> = function
            .parameters
            .iter()
            .map(|parameter| {
                parameter
                    .type_annotation
                    .as_ref()
                    .map(type_expr_to_type)
                    .unwrap_or(ValueType::Unknown)
            })
            .collect();
        let return_type = function.return_type.as_ref().map(type_expr_to_type);
        self.functions.insert(
            function.name.clone(),
            (parameter_types.clone(), return_type.clone()),
        );
        self.define(
            function.name.clone(),
            Symbol {
                value_type: ValueType::Function,
                mutable: false,
            },
        );

        self.push_scope();
        for (parameter, parameter_type) in function.parameters.iter().zip(parameter_types) {
            self.define(
                parameter.name.clone(),
                Symbol {
                    value_type: parameter_type,
                    mutable: false,
                },
            );
        }
        let previous_return_type =
            std::mem::replace(&mut self.current_return_type, return_type.clone());
        self.check_block(&function.body);
        self.current_return_type = previous_return_type;
        if let Some(expected) = return_type {
            if expected != ValueType::Unit && !block_guarantees_return(&function.body) {
                self.error(
                    format!(
                        "function '{}' returns {}, but not all control-flow paths return a value with 'give'",
                        function.name,
                        type_name(&expected)
                    ),
                    function.span,
                );
            }
        }
        self.pop_scope();
    }

    fn declare_record(&mut self, record: &Record) {
        self.define(
            record.name.clone(),
            Symbol {
                value_type: ValueType::Record(record.name.clone()),
                mutable: false,
            },
        );
    }

    fn declare_choice(&mut self, choice: &Choice) {
        self.define(
            choice.name.clone(),
            Symbol {
                value_type: ValueType::Choice(choice.name.clone()),
                mutable: false,
            },
        );
    }

    fn check_use(&mut self, use_item: &Use) {
        if use_item.path.is_empty() {
            self.error("module path cannot be empty".to_string(), use_item.span);
        }
    }

    fn check_block(&mut self, block: &Block) {
        self.push_scope();
        for statement in &block.statements {
            self.check_statement(statement);
        }
        self.pop_scope();
    }

    fn check_statement(&mut self, statement: &Stmt) {
        match statement {
            Stmt::Let(binding) => self.declare_binding(binding, false),
            Stmt::Const(binding) => self.declare_binding(binding, false),
            Stmt::Mut(binding) => self.declare_binding(binding, true),
            Stmt::Assignment(name, value, span) => {
                let symbol = self.lookup(name);
                match symbol {
                    None => self.error(format!("undefined variable '{name}'"), *span),
                    Some(symbol) if !symbol.mutable => self.error(
                        format!("cannot assign to immutable binding '{name}'"),
                        *span,
                    ),
                    Some(symbol) => {
                        let value_type = self.check_expr(value);
                        if !types_compatible(&symbol.value_type, &value_type) {
                            self.error(
                                format!(
                                    "type mismatch: cannot assign {} to {}",
                                    type_name(&value_type),
                                    type_name(&symbol.value_type)
                                ),
                                *span,
                            );
                        }
                    }
                }
            }
            Stmt::Expression(expression) => {
                self.check_expr(expression);
            }
            Stmt::Show(expression, _) => {
                self.check_expr(expression);
            }
            Stmt::Give(expression, span) => {
                let value_type = self.check_expr(expression);
                if let Some(expected) = self.current_return_type.clone() {
                    if expected != ValueType::Unit && !types_compatible(&expected, &value_type) {
                        self.error(
                            format!(
                                "type mismatch: 'give' value is {}, but function returns {}",
                                type_name(&value_type),
                                type_name(&expected)
                            ),
                            *span,
                        );
                    }
                }
            }
            Stmt::When(when, _) => {
                let condition = self.check_expr(&when.condition);
                if !matches!(condition, ValueType::Bool | ValueType::Unknown) {
                    self.error(
                        "condition must evaluate to Bool".to_string(),
                        expr_span(&when.condition),
                    );
                }
                self.check_block(&when.then_block);
                if let Some(otherwise) = &when.otherwise {
                    self.check_block(otherwise);
                }
            }
            Stmt::Repeat(repeat) => {
                let count = self.check_expr(&repeat.count);
                if !matches!(count, ValueType::Int | ValueType::Unknown) {
                    self.error(
                        "repeat count must evaluate to Int".to_string(),
                        expr_span(&repeat.count),
                    );
                }
                self.check_block(&repeat.body);
            }
        }
    }

    fn check_expr(&mut self, expression: &Expr) -> ValueType {
        match expression {
            Expr::Integer(_, _) => ValueType::Int,
            Expr::Float(_, _) => ValueType::Float,
            Expr::Text(_, _) => ValueType::Text,
            Expr::Bool(_, _) => ValueType::Bool,
            Expr::Identifier(name, span) => {
                if let Some(symbol) = self.lookup(name) {
                    symbol.value_type
                } else {
                    self.error(format!("undefined variable '{name}'"), *span);
                    ValueType::Unknown
                }
            }
            Expr::Unary(operator, expression, _) => {
                let operand = self.check_expr(expression);
                match operator {
                    UnaryOp::Negate => {
                        if matches!(
                            operand,
                            ValueType::Int | ValueType::Float | ValueType::Unknown
                        ) {
                            operand
                        } else {
                            self.error(
                                "unary '-' requires numeric input".to_string(),
                                expr_span(expression),
                            );
                            ValueType::Unknown
                        }
                    }
                    UnaryOp::Not => {
                        if matches!(operand, ValueType::Bool | ValueType::Unknown) {
                            operand
                        } else {
                            self.error(
                                "unary '!' requires Bool input".to_string(),
                                expr_span(expression),
                            );
                            ValueType::Unknown
                        }
                    }
                }
            }
            Expr::Binary(left, operator, right, span) => {
                let left_type = self.check_expr(left);
                let right_type = self.check_expr(right);
                match operator {
                    BinaryOp::Add
                    | BinaryOp::Subtract
                    | BinaryOp::Multiply
                    | BinaryOp::Divide
                    | BinaryOp::Remainder => {
                        if types_compatible(&left_type, &right_type)
                            && matches!(
                                left_type,
                                ValueType::Int | ValueType::Float | ValueType::Unknown
                            )
                        {
                            left_type
                        } else {
                            self.error(
                                "numeric operator requires compatible numeric operands".to_string(),
                                *span,
                            );
                            ValueType::Unknown
                        }
                    }
                    BinaryOp::Equal | BinaryOp::NotEqual => {
                        if types_compatible(&left_type, &right_type) {
                            ValueType::Bool
                        } else {
                            self.error(
                                "comparison operands have incompatible types".to_string(),
                                *span,
                            );
                            ValueType::Unknown
                        }
                    }
                    BinaryOp::Less
                    | BinaryOp::LessEqual
                    | BinaryOp::Greater
                    | BinaryOp::GreaterEqual => {
                        if types_compatible(&left_type, &right_type)
                            && matches!(
                                left_type,
                                ValueType::Int | ValueType::Float | ValueType::Unknown
                            )
                        {
                            ValueType::Bool
                        } else {
                            self.error(
                                "ordering operator requires compatible numeric operands"
                                    .to_string(),
                                *span,
                            );
                            ValueType::Unknown
                        }
                    }
                }
            }
            Expr::Call(function, arguments, span) => {
                let function_name = if let Expr::Identifier(name, _) = function.as_ref() {
                    Some(name.as_str())
                } else {
                    None
                };
                let argument_types: Vec<ValueType> =
                    arguments.iter().map(|argument| self.check_expr(argument)).collect();
                if let Some(name) = function_name {
                    if let Some((parameters, return_type)) = self.functions.get(name).cloned() {
                        if arguments.len() != parameters.len() {
                            self.error(
                                format!(
                                    "function '{name}' expects {} arguments, found {}",
                                    parameters.len(),
                                    arguments.len()
                                ),
                                *span,
                            );
                        }
                        for (index, (expected, found)) in
                            parameters.iter().zip(argument_types.iter()).enumerate()
                        {
                            if !types_compatible(expected, found) {
                                self.error(
                                    format!(
                                        "type mismatch: argument {} of '{}' expects {}, found {}",
                                        index + 1,
                                        name,
                                        type_name(expected),
                                        type_name(found)
                                    ),
                                    expr_span(&arguments[index]),
                                );
                            }
                        }
                        return return_type.unwrap_or(ValueType::Unit);
                    }
                    if name == "assert" && self.lookup(name).is_none() {
                        if !(1..=2).contains(&arguments.len()) {
                            self.error(
                                format!(
                                    "function 'assert' expects 1 or 2 arguments, found {}",
                                    arguments.len()
                                ),
                                *span,
                            );
                        }
                        for (index, found) in argument_types.iter().enumerate() {
                            let expected = if index == 0 {
                                ValueType::Bool
                            } else {
                                ValueType::Text
                            };
                            if !types_compatible(&expected, found) {
                                self.error(
                                    format!(
                                        "type mismatch: argument {} of 'assert' expects {}, found {}",
                                        index + 1,
                                        type_name(&expected),
                                        type_name(found)
                                    ),
                                    expr_span(&arguments[index]),
                                );
                            }
                        }
                        return ValueType::Unit;
                    }
                    if self.lookup(name).is_none() {
                        self.error(format!("undefined function '{name}'"), *span);
                    }
                } else {
                    self.check_expr(function);
                }
                ValueType::Unknown
            }
            Expr::Group(expression, _) => self.check_expr(expression),
            Expr::Member(_, _, _) => ValueType::Unknown,
            Expr::Await(expression, _) => self.check_expr(expression),
        }
    }

    fn lookup(&mut self, name: &str) -> Option<Symbol> {
        self.lookup_symbol(name)
    }

    fn lookup_symbol(&mut self, name: &str) -> Option<Symbol> {
        for scope in self.scopes.iter().rev() {
            if let Some(symbol) = scope.get(name) {
                return Some(symbol.clone());
            }
        }
        None
    }

    fn define(&mut self, name: String, symbol: Symbol) {
        if let Some(scope) = self.scopes.last_mut() {
            scope.insert(name, symbol);
        }
    }

    fn error(&mut self, message: impl Into<String>, span: Span) {
        self.errors.push(SemanticError {
            message: message.into(),
            span,
        });
    }
}

fn block_guarantees_return(block: &Block) -> bool {
    for statement in &block.statements {
        match statement {
            Stmt::Give(_, _) => return true,
            Stmt::When(when, _) => {
                if let Some(otherwise) = &when.otherwise {
                    if block_guarantees_return(&when.then_block)
                        && block_guarantees_return(otherwise)
                    {
                        return true;
                    }
                }
            }
            _ => {}
        }
    }
    false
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

fn type_expr_to_type(type_expression: &TypeExpr) -> ValueType {
    match type_expression.name.as_str() {
        "Int" => ValueType::Int,
        "UInt" => ValueType::UInt,
        "Float" => ValueType::Float,
        "Bool" => ValueType::Bool,
        "Text" => ValueType::Text,
        "Void" => ValueType::Unit,
        "Never" => ValueType::Never,
        "List" => ValueType::List(Box::new(
            type_expression
                .generics
                .first()
                .map(type_expr_to_type)
                .unwrap_or(ValueType::Unknown),
        )),
        "Result" => ValueType::Result(
            Box::new(
                type_expression
                    .generics
                    .first()
                    .map(type_expr_to_type)
                    .unwrap_or(ValueType::Unknown),
            ),
            Box::new(
                type_expression
                    .generics
                    .get(1)
                    .map(type_expr_to_type)
                    .unwrap_or(ValueType::Unknown),
            ),
        ),
        name => ValueType::Record(name.to_string()),
    }
}

fn types_compatible(left: &ValueType, right: &ValueType) -> bool {
    matches!(left, ValueType::Unknown) || matches!(right, ValueType::Unknown) || left == right
}

fn type_name(value_type: &ValueType) -> &'static str {
    match value_type {
        ValueType::Int => "Int",
        ValueType::UInt => "UInt",
        ValueType::Float => "Float",
        ValueType::Bool => "Bool",
        ValueType::Text => "Text",
        ValueType::Unit => "Void",
        ValueType::Unknown => "Unknown",
        ValueType::Record(_) => "Record",
        ValueType::Choice(_) => "Choice",
        ValueType::List(_) => "List",
        ValueType::Result(_, _) => "Result",
        ValueType::Function => "Function",
        ValueType::Never => "Never",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lexer::Lexer;
    use crate::parser::Parser;

    fn analyze(source: &str) -> Vec<SemanticError> {
        let mut lexer = Lexer::new(source);
        let tokens = lexer.lex();
        assert!(lexer.errors().is_empty());
        let (program, parse_errors) = Parser::new(tokens).parse();
        assert!(parse_errors.is_empty());
        Analyzer::default().analyze(&program)
    }

    #[test]
    fn rejects_undefined_variable_once() {
        let errors = analyze("let answer := missing");
        assert_eq!(errors.len(), 1);
        assert!(errors[0].message.contains("undefined variable"));
    }

    #[test]
    fn rejects_assignment_to_immutable_binding() {
        let errors = analyze("let answer := 42\nanswer = 50");
        assert!(
            errors
                .iter()
                .any(|error| error.message.contains("immutable"))
        );
    }

    #[test]
    fn accepts_mutable_assignment_and_function_arguments() {
        let errors = analyze(
            "mut counter := 0\ncounter = counter + 1\ndo add(a: Int, b: Int) -> Int { give a + b }",
        );
        assert!(errors.is_empty());
    }

    #[test]
    fn rejects_non_boolean_condition_and_wrong_repeat_type() {
        let errors = analyze("when 42 { show 1 }\nrepeat \"ten\" times { show 1 }");
        assert!(
            errors
                .iter()
                .any(|error| error.message.contains("condition"))
        );
        assert!(
            errors
                .iter()
                .any(|error| error.message.contains("repeat count"))
        );
    }

    #[test]
    fn accepts_forward_function_references() {
        let errors = analyze("do first() -> Int { give second() }\ndo second() -> Int { give 42 }");
        assert!(errors.is_empty());
    }

    #[test]
    fn reports_duplicate_declaration_once() {
        let errors = analyze("let x := 1\nlet x := 2");
        let duplicates: Vec<_> = errors
            .iter()
            .filter(|error| error.message.contains("duplicate declaration"))
            .collect();
        assert_eq!(duplicates.len(), 1);
    }

    #[test]
    fn rejects_give_type_mismatch_even_when_called() {
        let errors = analyze("do f() -> Int { give \"hello\" }\nshow f()");
        assert!(
            errors
                .iter()
                .any(|error| error.message.contains("'give' value is Text, but function returns Int")),
            "expected give type error, got {errors:?}"
        );
    }

    #[test]
    fn requires_give_on_every_branch_when_no_fallback_give() {
        let errors = analyze("do f(a: Bool) -> Int { when a { give 1 } }\ndo g(a: Bool) -> Int { when a { give 1 } otherwise { give 2 } }");
        assert_eq!(errors.len(), 1, "expected only f to fail: {errors:?}");
        assert!(errors[0].message.contains("not all control-flow paths"));
    }

    #[test]
    fn rejects_wrong_argument_type_and_checks_builtin_assert() {
        let errors = analyze("do add(a: Int, b: Int) -> Int { give a + b }\nlet x := add(1, \"two\")\nassert(x == 1, \"bad\")");
        assert_eq!(errors.len(), 1, "expected argument type error: {errors:?}");
        assert!(errors[0].message.contains("argument 2 of 'add'"));

        assert!(analyze("assert(true)\nassert(1 < 2, \"one is smaller\")").is_empty());
        assert!(!analyze("assert(42)").is_empty());
        assert!(!analyze("assert(true, 99)").is_empty());
    }
}
